//! File locations under the app config directory.

use std::path::{Path, PathBuf};

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

pub fn zone_sizes_path(dir: &Path) -> PathBuf {
    dir.join("zone_sizes.json")
}

pub fn device_prefs_path(dir: &Path) -> PathBuf {
    dir.join("device_prefs.json")
}

pub fn favorites_path(dir: &Path) -> PathBuf {
    dir.join("favorites.json")
}

pub fn profiles_dir(dir: &Path) -> PathBuf {
    dir.join("profiles")
}

pub fn logs_dir(dir: &Path) -> PathBuf {
    dir.join("logs")
}

/// File-name safe form of a profile name.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = true;
    for c in name.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "profile".into()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Movie Night!"), "movie-night");
        assert_eq!(slug("  A  / b "), "a-b");
        assert_eq!(slug("???"), "profile");
        assert_eq!(slug("Wei\u{df}"), "wei\u{df}");
    }
}
