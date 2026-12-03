//! Named configurations, kept as JSON under `$XDG_CONFIG_HOME/gdctl-gui/profiles`.
//!
//! A profile stores a [`Draft`], never a mutter serial: serials are per
//! `GetCurrentState` call and mean nothing across sessions.

use crate::model::draft::Draft;
use crate::model::state::DisplayState;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub draft: Draft,
}

/// Whether a stored profile still fits the monitors plugged in right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    Fits,
    /// A connector went away, or a mode the profile names is gone.
    Stale(Vec<String>),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    pub window: Option<(i32, i32)>,
    pub auto_apply: bool,
    pub page: Option<String>,
}

fn root() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    };
    Some(base.join("gdctl-gui"))
}

pub fn profiles_dir() -> Option<PathBuf> {
    Some(root()?.join("profiles"))
}

fn settings_path() -> Option<PathBuf> {
    Some(root()?.join("settings.json"))
}

pub fn load_settings() -> Settings {
    settings_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &Settings) -> std::io::Result<()> {
    let path = settings_path().ok_or_else(missing_home)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(settings).unwrap())
}

/// Profiles on disk, by name.
pub fn list() -> Vec<(PathBuf, Profile)> {
    let Some(dir) = profiles_dir() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Some(profile) = read(&path) {
            out.push((path, profile));
        }
    }
    out.sort_by_key(|a| a.1.name.to_lowercase());
    out
}

pub fn read(path: &Path) -> Option<Profile> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Write the profile, deriving the file name from it. Returns the path written.
pub fn save(profile: &Profile) -> std::io::Result<PathBuf> {
    let dir = profiles_dir().ok_or_else(missing_home)?;
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", slug(&profile.name)));
    std::fs::write(&path, serde_json::to_string_pretty(profile).unwrap())?;
    Ok(path)
}

pub fn delete(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

/// `profile` vs `state`: every monitor it names must still be there, with the
/// mode it names.
pub fn fit(profile: &Profile, state: &DisplayState) -> Fit {
    let mut problems = Vec::new();
    for group in &profile.draft.groups {
        for monitor in &group.monitors {
            match state.monitor(&monitor.connector) {
                None => problems.push(format!("{} is unplugged", monitor.connector)),
                Some(info) if info.mode(&monitor.mode).is_none() => problems.push(format!(
                    "{} no longer offers {}",
                    monitor.connector, monitor.mode
                )),
                Some(_) => {}
            }
        }
    }
    if problems.is_empty() {
        Fit::Fits
    } else {
        Fit::Stale(problems)
    }
}

/// A name for a profile taken from the monitors it drives.
pub fn suggest_name(state: &DisplayState) -> String {
    let mut names: Vec<String> = state
        .logical_monitors
        .iter()
        .filter_map(|lm| state.monitor(lm.connectors.first()?).map(|m| m.title()))
        .collect();
    names.dedup();
    if names.is_empty() {
        "Layout".to_string()
    } else {
        names.join(" + ")
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        } else if (c.is_whitespace() || c == '+' || c == '/')
            && !out.ends_with('-')
            && !out.is_empty()
        {
            out.push('-');
        }
    }
    if out.is_empty() {
        "layout".to_string()
    } else {
        out
    }
}

fn missing_home() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "no writable configuration directory",
    )
}
