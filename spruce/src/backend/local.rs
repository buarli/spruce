use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::Serialize;

const DEVICE_ID: &str = "6f1a2b3c-4d5e-4f60-8a7b-9c0d1e2f3a4b";
const DEVICE_NAME: &str = "Spruce";
const CDN: &str = "soloist-builds.spotifycdn.com";
const MAX_ARCHIVE: usize = 80 * 1024 * 1024;
const MAX_EXPANDED: usize = 160 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct LocalStatus {
    /// Soloist is running and signed in to Spotify, so the local device is usable.
    pub running: bool,
    /// The local player is starting or waiting for one-time pairing in Spotify.
    pub starting: bool,
    /// Soloist is up, but needs the user to pick "Spruce" in Spotify's device list.
    pub pairing: bool,
    pub device_id: String,
    pub device_name: String,
    pub error: Option<String>,
}

impl Default for LocalStatus {
    fn default() -> Self {
        Self {
            running: false,
            starting: false,
            pairing: false,
            device_id: DEVICE_ID.to_string(),
            device_name: DEVICE_NAME.to_string(),
            error: None,
        }
    }
}

pub struct LocalPlayer {
    config_dir: PathBuf,
    status: Mutex<LocalStatus>,
    child: Mutex<Option<Child>>,
    attempted: AtomicBool,
    stopping: AtomicBool,
    generation: AtomicU64,
}

impl LocalPlayer {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            status: Mutex::new(LocalStatus::default()),
            child: Mutex::new(None),
            attempted: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }

    pub fn status(&self) -> LocalStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Starts the embedded Spotify Soloist player in the background.
    pub fn start(self: &Arc<Self>) {
        if self.attempted.swap(true, Ordering::AcqRel) {
            return;
        }
        self.stopping.store(false, Ordering::Release);
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        {
            let Ok(mut status) = self.status.lock() else { return };
            status.running = false;
            status.starting = true;
            status.pairing = false;
            status.error = None;
        }
        let local = self.clone();
        std::thread::spawn(move || local.start_inner(generation));
    }

    /// Restarts the local player, e.g. after saving a new Soloist key.
    pub fn restart(self: &Arc<Self>) {
        self.stopping.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.kill_child();
        self.attempted.store(false, Ordering::Release);
        {
            let Ok(mut status) = self.status.lock() else { return };
            status.running = false;
            status.starting = false;
            status.pairing = false;
            status.error = None;
        }
        self.start();
    }

    fn kill_child(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    /// Stops the Soloist process without removing the saved pairing.
    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.kill_child();
        self.attempted.store(false, Ordering::Release);
        let device_id = self.status.lock().map(|s| s.device_id.clone()).unwrap_or_else(|_| DEVICE_ID.to_string());
        if let Ok(mut status) = self.status.lock() {
            *status = LocalStatus { device_id, ..Default::default() };
        }
    }

    /// Stops the player and removes credentials for the local Soloist pairing and key.
    pub fn sign_out(&self) {
        self.stop();
        let _ = fs::remove_dir_all(self.config_dir.join("soloist"));
        let _ = fs::remove_file(self.config_dir.join("soloist-key"));
    }

    fn fail(&self, generation: u64, error: String) {
        if self.generation.load(Ordering::Acquire) != generation {
            return;
        }
        if let Ok(mut status) = self.status.lock() {
            status.running = false;
            status.starting = false;
            status.pairing = false;
            status.error = Some(error);
        }
        self.attempted.store(false, Ordering::Release);
    }

    fn set_login_state(&self, state: Option<bool>) {
        let Ok(mut status) = self.status.lock() else { return };
        match state {
            Some(true) => {
                status.running = true;
                status.starting = false;
                status.pairing = false;
                status.error = None;
                log::info!("Spotify Soloist local playback is ready on this computer");
            }
            Some(false) => {
                status.running = false;
                status.starting = true;
                status.pairing = true;
                status.error = None;
                log::info!("Spotify Soloist is waiting for one-time pairing from Spotify Connect");
            }
            None => {
                status.running = false;
                status.starting = true;
                status.pairing = false;
            }
        }
    }

    fn read_key(&self) -> Result<String, String> {
        let raw = fs::read_to_string(self.config_dir.join("soloist-key"))
            .or_else(|_| std::env::var("SPRUCE_SOLOIST_KEY"))
            .map_err(|_| "Spotify Soloist key not set. Open Themes → Local playback and paste your key from developer.spotify.com/dashboard/soloist.".to_string())?;
        normalize_key(&raw)
    }

    fn ensure_binary(&self) -> Result<PathBuf, String> {
        let exe = if cfg!(windows) { "soloist.exe" } else { "soloist" };
        let install_dir = dirs::data_local_dir()
            .unwrap_or_else(|| self.config_dir.clone())
            .join("spruce")
            .join("soloist");
        let target = install_dir.join(exe);
        if target.is_file() {
            return Ok(target);
        }
        fs::create_dir_all(&install_dir).map_err(|error| format!("Could not create Soloist folder: {error}"))?;
        if let Some(source) = find_spotifast_binary() {
            if copy_executable(&source, &target).is_ok() {
                log::info!("Using existing Spotify Soloist binary");
                return Ok(target);
            }
        }
        log::info!("Downloading Spotify Soloist…");
        download_soloist(&install_dir, exe)?;
        if target.is_file() {
            Ok(target)
        } else {
            Err("Downloaded Soloist archive did not contain the player.".to_string())
        }
    }

    fn start_inner(self: Arc<Self>, generation: u64) {
        if self.generation.load(Ordering::Acquire) != generation {
            return;
        }
        let key = match self.read_key() {
            Ok(key) => key,
            Err(error) => {
                self.fail(generation, error);
                return;
            }
        };
        let binary = match self.ensure_binary() {
            Ok(binary) => binary,
            Err(error) => {
                if self.generation.load(Ordering::Acquire) == generation {
                    self.fail(generation, error);
                }
                return;
            }
        };
        if self.generation.load(Ordering::Acquire) != generation {
            return;
        }

        let data_dir = self.config_dir.join("soloist");
        let cache_dir = data_dir.join("cache");
        if let Err(error) = prepare_dirs(&data_dir, &cache_dir) {
            self.fail(generation, error);
            return;
        }
        let device_id = fs::read_to_string(data_dir.join(".device_id"))
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEVICE_ID.to_string());
        if let Ok(mut status) = self.status.lock() {
            status.device_id = device_id;
        }

        kill_stale_soloist(&data_dir);
        let log_path = data_dir.join("soloist-output.log");
        let log = match open_private_log(&log_path) {
            Ok(file) => file,
            Err(error) => {
                self.fail(generation, format!("Could not open local player log: {error}"));
                return;
            }
        };
        let stderr = match log.try_clone() {
            Ok(file) => file,
            Err(error) => {
                self.fail(generation, format!("Could not prepare local player log: {error}"));
                return;
            }
        };
        let _ = fs::remove_file(data_dir.join("ws.addr"));
        let _ = fs::remove_file(data_dir.join("ws.port"));

        let mut command = Command::new(&binary);
        command
            .arg("--device-name").arg(DEVICE_NAME)
            .arg("--api-key").arg(&key)
            .arg("--ws").arg("127.0.0.1:0")
            .arg("--cache-size").arg("256")
            .arg("--verbose")
            .arg("--data-dir").arg(&data_dir)
            .arg("--cache-dir").arg(&cache_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                self.fail(generation, format!("Could not start local player: {error}"));
                return;
            }
        };
        if self.generation.load(Ordering::Acquire) != generation {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        if let Ok(mut guard) = self.child.lock() {
            *guard = Some(child);
        }
        log::info!("Started Spotify Soloist local player as {DEVICE_NAME}");
        self.monitor(generation, log_path);
    }

    fn monitor(self: Arc<Self>, generation: u64, log_path: PathBuf) {
        let mut last_state: Option<bool> = None;
        let mut log_offset = 0u64;
        loop {
            std::thread::sleep(Duration::from_millis(350));
            if self.stopping.load(Ordering::Acquire) || self.generation.load(Ordering::Acquire) != generation {
                return;
            }
            let exit = {
                let mut guard = match self.child.lock() {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
                match guard.as_mut() {
                    None => return,
                    Some(child) => match child.try_wait() {
                        Ok(None) => None,
                        Ok(Some(status)) => Some(format!(
                            "exit code {}",
                            status.code().map(|code| code.to_string()).unwrap_or_else(|| "unknown".to_string())
                        )),
                        Err(error) => Some(error.to_string()),
                    },
                }
            };
            if let Some(detail) = exit {
                if let Ok(mut guard) = self.child.lock() {
                    let _ = guard.take();
                }
                if !self.stopping.load(Ordering::Acquire) && self.generation.load(Ordering::Acquire) == generation {
                    self.fail(
                        generation,
                        format!("Local player stopped unexpectedly ({detail}). Check ~/.config/spruce/soloist/soloist-output.log."),
                    );
                }
                return;
            }
            if let Some(chunk) = read_log_since(&log_path, &mut log_offset, 64 * 1024) {
                if let Some(state) = detect_login_state(&chunk) {
                    if last_state != Some(state) {
                        last_state = Some(state);
                        self.set_login_state(Some(state));
                    }
                }
            }
        }
    }
}

impl Drop for LocalPlayer {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn normalize_key(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Spotify Soloist key is empty.".to_string());
    }
    let extracted = if trimmed.starts_with('{') {
        serde_json::from_str::<serde_json::Value>(trimmed)
            .ok()
            .and_then(|value| value.pointer("/grant/Soloist/value").and_then(|key| key.as_str()).map(ToOwned::to_owned))
            .ok_or_else(|| "That does not look like a Spotify Soloist key.".to_string())?
    } else {
        trimmed.to_string()
    };
    let key = extracted.trim().to_string();
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("Spotify Soloist key is invalid.".to_string());
    }
    Ok(key)
}

fn prepare_dirs(data_dir: &Path, cache_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(cache_dir).map_err(|error| format!("Could not create local player folder: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(data_dir, fs::Permissions::from_mode(0o700));
        let _ = fs::set_permissions(cache_dir, fs::Permissions::from_mode(0o700));
    }
    let device_path = data_dir.join(".device_id");
    let existing = fs::read_to_string(&device_path)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    if existing.is_none() {
        fs::write(&device_path, DEVICE_ID).map_err(|error| format!("Could not prepare local player folder: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&device_path, fs::Permissions::from_mode(0o600));
        }
    }
    Ok(())
}

fn open_private_log(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

fn kill_stale_soloist(data_dir: &Path) {
    #[cfg(target_os = "linux")]
    {
        let pid_path = data_dir.join("soloist.pid");
        let Some(pid) = fs::read_to_string(&pid_path).ok().and_then(|text| text.trim().parse::<u32>().ok()) else { return };
        let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else { return };
        let cmdline = String::from_utf8_lossy(&cmdline);
        let dir = data_dir.to_string_lossy();
        if cmdline.contains("soloist") && cmdline.contains(dir.as_ref()) {
            // Use the signal syscall directly instead of resolving an external `kill` via PATH.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = data_dir;
    }
}

/// Reads only newly appended log bytes, bounded to the tail of the file.
fn read_log_since(path: &Path, offset: &mut u64, max_bytes: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if length < *offset {
        *offset = 0;
    }
    let start = (*offset).max(length.saturating_sub(max_bytes));
    if start >= length {
        *offset = length;
        return None;
    }
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).ok()?;
    *offset = length;
    if buffer.is_empty() {
        None
    } else {
        Some(String::from_utf8_lossy(&buffer).into_owned())
    }
}

fn detect_login_state(text: &str) -> Option<bool> {
    let mut state = None;
    for line in text.lines() {
        if line.contains("logged in as")
            || line.contains("LOGGING_IN -> LOGGED_IN")
            || line.contains("LOGIN -> LOGGED_IN")
        {
            state = Some(true);
        } else if line.contains("waiting for login")
            || line.contains("-> LOGGED_OUT")
            || line.contains("-> LOGGING_OUT")
            || line.contains("Failed to restore current session")
            || line.contains("No session to restore")
        {
            state = Some(false);
        }
    }
    state
}

fn artifact_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("soloist_release_x86_64.tar.gz"),
        ("linux", "aarch64") => Some("soloist_release_arm64.tar.gz"),
        ("linux", "arm") => Some("soloist_release_arm32.tar.gz"),
        ("macos", "aarch64") => Some("soloist_release_osx_arm64.tar.gz"),
        _ => None,
    }
}

fn find_spotifast_binary() -> Option<PathBuf> {
    let state_dir = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".local").join("state")))?;
    let builds = state_dir.join("spotifast").join("soloist").join("builds");
    let entries = fs::read_dir(&builds).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let candidate = entry.path().join("soloist");
        if let Ok(metadata) = fs::metadata(&candidate) {
            if metadata.is_file() {
                let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
                let replace = match &best {
                    Some((time, _)) => modified > *time,
                    None => true,
                };
                if replace {
                    best = Some((modified, candidate));
                }
            }
        }
    }
    best.map(|(_, path)| path)
}

fn copy_executable(source: &Path, destination: &Path) -> std::io::Result<()> {
    let temp = destination.with_extension(format!("tmp{}", std::process::id()));
    fs::copy(source, &temp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o700))?;
    }
    match fs::rename(&temp, destination) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

fn download_soloist(install_dir: &Path, exe: &str) -> Result<(), String> {
    let artifact = artifact_name().ok_or_else(|| {
        "Spotify Soloist is not available for this platform. Place the Soloist binary in ~/.local/share/spruce/soloist/soloist."
            .to_string()
    })?;
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| format!("Could not prepare Soloist download: {error}"))?;
    let response = client
        .get(format!("https://{CDN}/{artifact}"))
        .send()
        .map_err(|error| format!("Could not download Spotify Soloist: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Spotify Soloist download failed ({}).", status.as_u16()));
    }
    if response.content_length().is_some_and(|length| length > MAX_ARCHIVE as u64) {
        return Err("Spotify Soloist download is too large.".to_string());
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_ARCHIVE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not download Spotify Soloist: {error}"))?;
    if bytes.len() > MAX_ARCHIVE {
        return Err("Spotify Soloist download is too large.".to_string());
    }
    extract_soloist(&bytes, install_dir, exe)
}

fn extract_soloist(bytes: &[u8], install_dir: &Path, exe: &str) -> Result<(), String> {
    let stage = install_dir.join(format!(".staging-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage).map_err(|error| format!("Could not prepare Soloist download: {error}"))?;
    let result = (|| -> Result<(), String> {
        let mut archive = GzDecoder::new(bytes);
        let mut expanded: usize = 0;
        let mut found = false;
        loop {
            let mut header = [0u8; 512];
            match archive.read_exact(&mut header) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(error) => return Err(format!("Could not read Soloist archive: {error}")),
            }
            if header.iter().all(|&byte| byte == 0) {
                break;
            }
            let name_bytes = &header[0..100];
            let end = name_bytes.iter().position(|&byte| byte == 0).unwrap_or(name_bytes.len());
            let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
            let size_field = String::from_utf8_lossy(&header[124..136]).into_owned();
            let size_text = size_field.trim_matches(|character: char| character == '\0' || character == ' ');
            let size = usize::from_str_radix(size_text, 8)
                .map_err(|_| "Invalid Soloist archive entry.".to_string())?;
            expanded = expanded.saturating_add(size);
            if expanded > MAX_EXPANDED {
                return Err("Soloist archive is too large after extraction.".to_string());
            }
            let typeflag = header[156];
            let padding = (512 - (size % 512)) % 512;
            if typeflag == 0 || typeflag == b'0' {
                let mut data = vec![0u8; size];
                archive.read_exact(&mut data).map_err(|error| format!("Could not read Soloist archive: {error}"))?;
                if padding > 0 {
                    let mut limited = archive.by_ref().take(padding as u64);
                    let copied = std::io::copy(&mut limited, &mut std::io::sink())
                        .map_err(|error| format!("Could not read Soloist archive: {error}"))?;
                    if copied != padding as u64 {
                        return Err("Soloist archive is truncated.".to_string());
                    }
                }
                let safe = !name.is_empty()
                    && name != "."
                    && name != ".."
                    && !name.contains('/')
                    && !name.contains('\\');
                if safe {
                    let target = stage.join(&name);
                    fs::write(&target, &data).map_err(|error| format!("Could not extract Soloist: {error}"))?;
                    if name == exe {
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            fs::set_permissions(&target, fs::Permissions::from_mode(0o700))
                                .map_err(|error| format!("Could not prepare Soloist: {error}"))?;
                        }
                        found = true;
                    }
                }
            } else {
                let skip = (size + padding) as u64;
                if skip > 0 {
                    let mut limited = archive.by_ref().take(skip);
                    let copied = std::io::copy(&mut limited, &mut std::io::sink())
                        .map_err(|error| format!("Could not read Soloist archive: {error}"))?;
                    if copied != skip {
                        return Err("Soloist archive is truncated.".to_string());
                    }
                }
            }
        }
        if !found {
            return Err("Soloist executable missing from archive.".to_string());
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&stage);
        return Err(error);
    }
    let entries = fs::read_dir(&stage).map_err(|error| format!("Could not install Soloist: {error}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let destination = install_dir.join(&name);
        if destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        if let Err(error) = fs::rename(&path, &destination) {
            let _ = fs::remove_dir_all(&stage);
            return Err(format!("Could not install Soloist: {error}"));
        }
    }
    let _ = fs::remove_dir_all(&stage);
    Ok(())
}
