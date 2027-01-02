//! App-wide settings, stored beside the Project index under the app-data folder.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::project::{self, Sort};

/// The Time field drag speed stops, as units moved per pixel of horizontal drag.
pub const DRAG_SPEEDS: [f32; 5] = [0.25, 0.5, 1.0, 2.0, 4.0];
/// The stop index of the default `1×` drag speed.
pub const DEFAULT_DRAG_SPEED_STOP: usize = 2;
/// The default Time field drag speed, one segment unit per pixel.
pub const DEFAULT_DRAG_SPEED: f32 = DRAG_SPEEDS[DEFAULT_DRAG_SPEED_STOP];

/// The speed stop index for a stored multiplier, snapping invalid values to an allowed stop.
pub fn drag_speed_stop(speed: f32) -> usize {
    if speed.is_nan() {
        return DEFAULT_DRAG_SPEED_STOP;
    }
    if speed <= 0.0 {
        return 0;
    }
    if speed == f32::INFINITY {
        return DRAG_SPEEDS.len() - 1;
    }
    let mut best = 0;
    let mut best_distance = f32::INFINITY;
    for (index, stop) in DRAG_SPEEDS.iter().enumerate() {
        let distance = (speed - stop).abs();
        if distance < best_distance {
            best = index;
            best_distance = distance;
        }
    }
    best
}

/// The speed multiplier for a slider stop index.
pub fn drag_speed_at(index: usize) -> f32 {
    DRAG_SPEEDS[index.min(DRAG_SPEEDS.len() - 1)]
}

/// Snaps a loaded or chosen speed to a stop so dragging cannot stall or reverse.
pub fn normalize_drag_speed(speed: f32) -> f32 {
    drag_speed_at(drag_speed_stop(speed))
}

/// How the title bar chevrons, shortcuts and mouse buttons move through screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationMode {
    /// Walk every visited screen, one step at a time.
    #[default]
    History,
    /// Back returns to the Project Browser; Forward returns to the screen left before it.
    ProjectBrowser,
}

/// What importing a subtitle does when the Project's Script already has lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleImport {
    /// Ask whether to replace this Project's Script or start a new Project.
    #[default]
    Ask,
    /// Replace the current Project's Script and delete its rendered audio.
    Replace,
    /// Save the current Project and create a new Project for the subtitle.
    NewProject,
}

/// The settings the Settings page edits. Missing keys read as defaults, so an
/// older file keeps working after a new setting appears.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The Project Browser's order on launch; its own sort control is session-only.
    pub sort: Sort,
    /// Write the Script when a line is committed; explicit saves always run.
    pub auto_save: bool,
    /// Resume partial Model downloads found when the app starts.
    pub resume_downloads: bool,
    /// Transliterate Latin typed into the Sinhala text fields; off types Latin as-is.
    pub sinhala_input: bool,
    /// Units moved per pixel when dragging a Start/End time segment.
    pub time_field_drag_speed: f32,
    /// What Back and Forward do.
    pub navigation_mode: NavigationMode,
    /// What Import subtitle does to an existing Script.
    pub subtitle_import: SubtitleImport,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sort: Sort::Modified,
            auto_save: true,
            resume_downloads: false,
            sinhala_input: true,
            time_field_drag_speed: DEFAULT_DRAG_SPEED,
            navigation_mode: NavigationMode::default(),
            subtitle_import: SubtitleImport::default(),
        }
    }
}

/// Where the settings file lives; tests get a throwaway path so they never read
/// the developer's real settings.
pub fn path() -> PathBuf {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "bedub-test-settings-{}-{}.json",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }
    #[cfg(not(test))]
    {
        project::app_data_dir().join("settings.json")
    }
}

/// Reads the file, or the defaults when it is missing or unreadable.
pub fn load(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
        Err(error) => return warn_and_default(format!("Could not read settings: {error}")),
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(mut settings) => {
            settings.time_field_drag_speed = normalize_drag_speed(settings.time_field_drag_speed);
            settings
        }
        Err(error) => warn_and_default(format!("Could not read settings: {error}")),
    }
}

/// Writes the whole file, creating its folder; an error leaves the caller's value in memory.
pub fn save(settings: &Settings, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(path, json).map_err(|error| error.to_string())
}

fn warn_and_default(message: String) -> Settings {
    tracing::warn!(source = "app", "{}", message);
    Settings::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "bedub-settings-unit-{label}-{}",
            project::now_millis()
        ))
    }

    #[test]
    fn defaults_when_the_file_is_missing() {
        assert_eq!(load(&temp("missing")), Settings::default());
    }

    #[test]
    fn an_older_file_without_the_input_mode_still_transliterates() {
        let path = temp("older-file");
        fs::write(&path, r#"{"auto_save":false}"#).unwrap();
        assert!(load(&path).sinhala_input);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn round_trips_every_field() {
        let path = temp("round-trip");
        let settings = Settings {
            sort: Sort::Name,
            auto_save: false,
            resume_downloads: true,
            sinhala_input: false,
            time_field_drag_speed: 2.0,
            navigation_mode: NavigationMode::ProjectBrowser,
            subtitle_import: SubtitleImport::NewProject,
        };
        save(&settings, &path).unwrap();
        assert_eq!(load(&path), settings);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_corrupt_file_falls_back_to_defaults() {
        let path = temp("corrupt");
        fs::write(&path, "{not json").unwrap();
        assert_eq!(load(&path), Settings::default());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_failed_write_reports_an_error() {
        let parent = temp("write-blocked");
        fs::write(&parent, "not a folder").unwrap();
        assert!(save(&Settings::default(), &parent.join("settings.json")).is_err());
        let _ = fs::remove_file(parent);
    }

    #[test]
    fn missing_keys_keep_their_defaults() {
        let path = temp("partial");
        fs::write(&path, r#"{"auto_save":false}"#).unwrap();
        let settings = load(&path);
        assert!(!settings.auto_save);
        assert_eq!(settings.sort, Sort::Modified);
        assert!(!settings.resume_downloads);
        assert_eq!(settings.time_field_drag_speed, 1.0);
        assert_eq!(settings.navigation_mode, NavigationMode::History);
        assert_eq!(settings.subtitle_import, SubtitleImport::Ask);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn an_invalid_drag_speed_snaps_to_the_nearest_stop() {
        let path = temp("drag-speed");
        for (stored, expected) in [
            ("0.0", 0.25),
            ("0.3", 0.25),
            ("0.4", 0.5),
            ("3.0", 2.0),
            ("10.0", 4.0),
        ] {
            fs::write(&path, format!(r#"{{"time_field_drag_speed":{stored}}}"#)).unwrap();
            assert_eq!(
                load(&path).time_field_drag_speed,
                expected,
                "stored {stored}"
            );
        }
        let _ = fs::remove_file(path);
    }

    #[test]
    fn non_finite_drag_speeds_snap_to_an_allowed_stop() {
        assert_eq!(normalize_drag_speed(-2.0), 0.25);
        assert_eq!(normalize_drag_speed(f32::NEG_INFINITY), 0.25);
        assert_eq!(normalize_drag_speed(f32::NAN), 1.0);
        assert_eq!(normalize_drag_speed(f32::INFINITY), 4.0);
    }
}
