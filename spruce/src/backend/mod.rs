pub mod core;
pub mod css;
pub mod error;
pub mod local;
pub mod models;
pub mod mpris;

pub use core::{Backend, LIKED_CONTEXT};
pub use error::{BackendError, BackendResult};
pub use css::CssFile;
pub use local::LocalStatus;
pub use models::*;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};


static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `contents` to `path` atomically, creating the temporary file with the
/// final permissions before any data is written so private files are never
/// briefly world-readable.
pub fn write_atomic(path: &Path, contents: &str, private: bool) -> BackendResult<()> {
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| BackendError::storage(error.to_string()))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| BackendError::invalid_input("Invalid file path."))?;

    let mut temp = None;
    for _ in 0..16 {
        let candidate = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(if private { 0o600 } else { 0o644 });
        }
        match options.open(&candidate) {
            Ok(file) => {
                temp = Some((candidate, file));
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(BackendError::storage(error.to_string())),
        }
    }
    let (temp_path, mut file) = temp
        .ok_or_else(|| BackendError::storage("Could not create temporary file."))?;

    let result = (|| -> BackendResult<()> {
        file.write_all(contents.as_bytes())
            .map_err(|error| BackendError::storage(error.to_string()))?;
        file.flush()
            .map_err(|error| BackendError::storage(error.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if private { 0o600 } else { 0o644 };
            fs::set_permissions(&temp_path, fs::Permissions::from_mode(mode))
                .map_err(|error| BackendError::storage(error.to_string()))?;
        }
        drop(file);
        fs::rename(&temp_path, path)
            .map_err(|error| BackendError::storage(error.to_string()))
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}
