use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const BUILTIN_THEMES: [(&str, &str); 2] = [
    ("Default", include_str!("../../assets/themes/Default.css")),
    (
        "System24 Spotify",
        include_str!("../../assets/themes/System24 Spotify.css"),
    ),
];

pub const BUILTIN_SNIPPETS: [(&str, &str); 2] = [
    ("square-corners", include_str!("../../assets/snippets/square-corners.css")),
    ("compact-density", include_str!("../../assets/snippets/compact-density.css")),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CssFile {
    pub name: String,
    pub css: String,
}

pub fn seed_defaults(root: &Path) {
    let seed_dir = |dir: PathBuf, builtins: &[(&str, &str)]| {
        let _ = fs::create_dir_all(&dir);
        for (name, css) in builtins {
            let path = dir.join(format!("{name}.css"));
            if !path.exists() {
                let _ = fs::write(path, css);
            }
        }
    };
    seed_dir(root.join("themes"), &BUILTIN_THEMES);
    seed_dir(root.join("snippets"), &BUILTIN_SNIPPETS);
}

pub fn css_dir(root: &Path, kind: &str) -> Result<PathBuf, String> {
    match kind {
        "themes" => Ok(root.join("themes")),
        "snippets" => Ok(root.join("snippets")),
        _ => Err("Unknown CSS folder.".to_string()),
    }
}

pub fn list(root: &Path, kind: &str) -> Result<Vec<CssFile>, String> {
    let dir = css_dir(root, kind)?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let entries = fs::read_dir(&dir).map_err(|error| error.to_string())?;
    let mut files: Vec<CssFile> = entries
        .flatten()
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let path = entry.path();
            let is_css = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("css"));
            if !is_css {
                return None;
            }
            let stem = path.file_stem().and_then(|stem| stem.to_str())?;
            if stem.starts_with('.') {
                return None;
            }
            Some(CssFile {
                name: stem.to_string(),
                css: fs::read_to_string(&path).ok()?,
            })
        })
        .collect();
    files.sort_by_cached_key(|file| file.name.to_lowercase());
    Ok(files)
}

pub fn open_folder(root: &Path, kind: &str) -> Result<(), String> {
    let dir = css_dir(root, kind)?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    open::that(&dir).map_err(|error| format!("Could not open folder: {error}"))
}
