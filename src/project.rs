use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::script::{self, ScriptLine};

/// A dubbing project. Identity is `id`; `name` is only a label.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    /// The ordered lines of speech. Empty for projects saved before Scripts existed.
    #[serde(default, deserialize_with = "script::deserialize_lines")]
    pub script: Vec<ScriptLine>,
}

/// The Project Browser's order; stored in settings.json as `"modified"` or `"name"`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Modified,
    Name,
}

/// The Projects to show, in order: case-insensitive substring match on the name, then sorted.
pub fn visible_projects<'a>(projects: &'a [Project], query: &str, sort: Sort) -> Vec<&'a Project> {
    let query = query.to_lowercase();
    let mut visible: Vec<&Project> = projects
        .iter()
        .filter(|p| p.name.to_lowercase().contains(&query))
        .collect();
    match sort {
        Sort::Modified => visible.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.id.cmp(&b.id))
        }),
        Sort::Name => visible.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        }),
    }
    visible
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The next default Project name: one past the highest `Untitled N` in use.
pub fn untitled_name(projects: &[Project]) -> String {
    let highest = projects
        .iter()
        .filter_map(|p| {
            p.name
                .trim()
                .to_lowercase()
                .strip_prefix("untitled ")?
                .trim()
                .parse::<u32>()
                .ok()
        })
        .max()
        .unwrap_or(0);
    format!("Untitled {}", highest + 1)
}

/// The per-user folder Bedub keeps its data under.
pub fn app_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("com.heyleydotdev.bedub")
}

/// One folder per project, each holding `project.json`. Projects live in the default
/// app-data root unless the user picked another location at creation; those locations are
/// remembered in a small index so the Browser lists everything together.
pub struct Store {
    root: PathBuf,
    locations_file: PathBuf,
}

impl Store {
    pub fn new() -> Self {
        let base = app_data_dir();
        Self {
            root: base.join("projects"),
            locations_file: base.join("locations.json"),
        }
    }

    #[cfg(test)]
    pub fn at(root: PathBuf) -> Self {
        Self {
            locations_file: root.join("locations.json"),
            root,
        }
    }

    /// The folder the New Project dialog offers by default.
    pub fn default_location(&self) -> &Path {
        &self.root
    }

    pub fn list(&self) -> Vec<Project> {
        let mut seen = HashSet::new();
        let mut projects = Vec::new();
        for location in self.known_locations() {
            let Ok(entries) = fs::read_dir(&location) else {
                continue;
            };
            for folder in entries.flatten().map(|entry| entry.path()) {
                let key = fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
                if seen.insert(key) {
                    if let Some(project) = read(&folder.join("project.json")) {
                        projects.push(project);
                    }
                }
            }
        }
        projects
    }

    /// Writes a new Project into `location`, creating the app's default folder if needed.
    pub fn create(&self, name: &str, location: &Path) -> Result<Project, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Name cannot be empty.".to_owned());
        }
        self.create_at(name, location, now_millis())
    }

    fn create_at(&self, name: &str, location: &Path, now: u64) -> Result<Project, String> {
        if !location.is_absolute() {
            return Err("Location must be an absolute path.".to_owned());
        }
        // the default folder belongs to the app, so first run creates it
        if same_path(location, &self.root) {
            fs::create_dir_all(location).map_err(|e| e.to_string())?;
        }
        if !location.is_dir() {
            return Err("Location is not an existing folder.".to_owned());
        }
        self.register(location)?;
        let mut id = now;
        // ids come from the clock, so two creations in one millisecond must not share a folder
        while self.folder(&id.to_string()).is_ok() || location.join(id.to_string()).exists() {
            id += 1;
        }
        let project = Project {
            id: id.to_string(),
            name: name.to_owned(),
            created_at: now,
            updated_at: now,
            script: Vec::new(),
        };
        self.save(&project, &location.join(&project.id))?;
        Ok(project)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let folder = self.folder(id)?;
        let mut project = self.get(id)?;
        project.name = name.to_owned();
        project.updated_at = now_millis();
        self.save(&project, &folder)
    }

    /// Marks the project as opened now.
    pub fn touch(&self, id: &str) -> Result<Project, String> {
        let folder = self.folder(id)?;
        let mut project = self.get(id)?;
        project.updated_at = now_millis();
        self.save(&project, &folder)?;
        Ok(project)
    }

    /// Replaces the project's Script and marks it modified.
    pub fn save_script(&self, id: &str, script: &[ScriptLine]) -> Result<Project, String> {
        let folder = self.folder(id)?;
        let mut project = self.get(id)?;
        project.script = script.to_vec();
        project.updated_at = now_millis();
        self.save(&project, &folder)?;
        Ok(project)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        fs::remove_dir_all(self.folder(id)?).map_err(|e| e.to_string())
    }

    /// The Project-relative label a line's rendered WAV shows, numbered from 1.
    pub(crate) fn line_audio_label(index: usize) -> String {
        format!("audio/{:04}.wav", index + 1)
    }

    /// The path a line's rendered WAV occupies, numbered from 1.
    pub(crate) fn line_audio_path(&self, id: &str, index: usize) -> Result<PathBuf, String> {
        Ok(self.folder(id)?.join(Self::line_audio_label(index)))
    }

    /// Reads a line's rendered WAV, or `None` when it was never written.
    pub(crate) fn read_line_audio(&self, id: &str, index: usize) -> Option<Vec<u8>> {
        fs::read(self.line_audio_path(id, index).ok()?).ok()
    }

    /// Removes one line's rendered WAV; a missing file is already not rendered.
    pub(crate) fn remove_line_audio(&self, id: &str, index: usize) -> Result<(), String> {
        let path = self.line_audio_path(id, index)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not remove the line's audio: {error}")),
        }
    }

    /// Removes every rendered WAV in the Project, for a whole-Script replacement.
    pub(crate) fn clear_line_audio(&self, id: &str) -> Result<(), String> {
        let audio = self.folder(id)?.join("audio");
        match fs::remove_dir_all(&audio) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not remove the rendered audio: {error}")),
        }
    }

    /// Drops the WAV of the deleted Script line at `removed_index` and renumbers
    /// every later line's WAV down one slot so each remaining line keeps its audio.
    pub(crate) fn shift_line_audio_after_delete(
        &self,
        id: &str,
        removed_index: usize,
        old_len: usize,
    ) -> Result<(), String> {
        if old_len == 0 || removed_index >= old_len {
            return Ok(());
        }
        let folder = self.folder(id)?;
        let audio = folder.join("audio");
        if !audio.is_dir() {
            return Ok(());
        }
        let path = |index: usize| folder.join(Self::line_audio_label(index));
        match fs::remove_file(path(removed_index)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not remove the line's audio: {error}")),
        }
        for old_index in (removed_index + 1)..old_len {
            let source = path(old_index);
            let target = path(old_index - 1);
            match fs::rename(&source, &target) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!("Could not renumber the line's audio: {error}"));
                }
            }
        }
        Ok(())
    }

    /// Writes one line's audio as `<folder>/audio/<line>.wav`, numbering from 1.
    ///
    /// The write goes through a sibling temp file and rename, so a failed write or
    /// re-render leaves any previous WAV intact.
    pub fn write_line_audio(&self, id: &str, index: usize, bytes: &[u8]) -> Result<(), String> {
        let folder = self.folder(id)?;
        let audio = folder.join("audio");
        fs::create_dir_all(&audio)
            .map_err(|error| format!("Could not create the audio folder: {error}"))?;
        let label = Self::line_audio_label(index);
        let target = folder.join(&label);
        let temp = folder.join(format!("{label}.tmp"));
        let written = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, &target));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written.map_err(|error| format!("Could not write the line's audio: {error}"))
    }

    /// The folder holding the project with `id`, searched across every known location.
    pub(crate) fn folder(&self, id: &str) -> Result<PathBuf, String> {
        self.known_locations()
            .map(|location| location.join(id))
            .find(|folder| folder.join("project.json").is_file())
            .ok_or_else(|| format!("project {id} not found"))
    }

    fn get(&self, id: &str) -> Result<Project, String> {
        read(&self.folder(id)?.join("project.json"))
            .ok_or_else(|| format!("project {id} not found"))
    }

    /// Remembers non-default locations so `list` finds their projects after a restart.
    fn register(&self, location: &Path) -> Result<(), String> {
        if same_path(location, &self.root) {
            return Ok(());
        }
        let mut locations = self.locations();
        if locations.iter().any(|known| same_path(known, location)) {
            return Ok(());
        }
        locations.push(location.to_path_buf());
        let json = serde_json::to_string_pretty(&locations).map_err(|e| e.to_string())?;
        if let Some(parent) = self.locations_file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&self.locations_file, json).map_err(|e| e.to_string())
    }

    /// The default root plus every location the user has chosen.
    fn known_locations(&self) -> impl Iterator<Item = PathBuf> {
        std::iter::once(self.root.clone()).chain(self.locations())
    }

    fn locations(&self) -> Vec<PathBuf> {
        fs::read_to_string(&self.locations_file)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    fn save(&self, project: &Project, folder: &Path) -> Result<(), String> {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
        fs::write(folder.join("project.json"), json).map_err(|e| e.to_string())
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn read(path: &Path) -> Option<Project> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str, name: &str, updated_at: u64) -> Project {
        Project {
            id: id.to_owned(),
            name: name.to_owned(),
            created_at: 0,
            updated_at,
            script: Vec::new(),
        }
    }

    #[test]
    fn app_data_dir_uses_the_reverse_dns_folder() {
        assert!(app_data_dir().ends_with("com.heyleydotdev.bedub"));
    }

    fn temp_store(label: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("bedub-{label}-{}", now_millis()));
        fs::create_dir_all(&dir).unwrap();
        (Store::at(dir.clone()), dir)
    }

    fn names<'a>(projects: &'a [&'a Project]) -> Vec<&'a str> {
        projects.iter().map(|p| p.name.as_str()).collect()
    }

    fn ids<'a>(projects: &'a [&'a Project]) -> Vec<&'a str> {
        projects.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn empty_query_shows_every_project_ordered_by_the_chosen_sort() {
        let projects = vec![project("1", "Beta", 30), project("2", "Alpha", 10)];

        assert_eq!(
            names(&visible_projects(&projects, "", Sort::Modified)),
            ["Beta", "Alpha"]
        );
        assert_eq!(
            names(&visible_projects(&projects, "", Sort::Name)),
            ["Alpha", "Beta"]
        );
    }

    #[test]
    fn query_matches_any_part_of_a_name_case_insensitively() {
        let projects = vec![
            project("1", "Episode 1", 10),
            project("2", "Pilot", 20),
            project("3", "episode two", 30),
        ];

        assert_eq!(
            names(&visible_projects(&projects, "SODE", Sort::Name)),
            ["Episode 1", "episode two"]
        );
    }

    #[test]
    fn query_with_no_matches_returns_no_projects() {
        let projects = vec![project("1", "Episode 1", 10)];

        assert!(visible_projects(&projects, "zzz", Sort::Modified).is_empty());
    }

    #[test]
    fn modified_sort_is_newest_first() {
        let projects = vec![
            project("1", "Old", 10),
            project("2", "New", 30),
            project("3", "Middle", 20),
        ];

        assert_eq!(
            names(&visible_projects(&projects, "", Sort::Modified)),
            ["New", "Middle", "Old"]
        );
    }

    #[test]
    fn name_sort_is_case_insensitive_az() {
        let projects = vec![
            project("1", "banana", 10),
            project("2", "Apple", 20),
            project("3", "cherry", 30),
        ];

        assert_eq!(
            names(&visible_projects(&projects, "", Sort::Name)),
            ["Apple", "banana", "cherry"]
        );
    }

    #[test]
    fn projects_sharing_a_name_stay_visible_in_a_deterministic_order() {
        let projects = vec![project("2", "Draft", 20), project("1", "Draft", 10)];

        assert_eq!(
            ids(&visible_projects(&projects, "draft", Sort::Name)),
            ["1", "2"]
        );
    }

    #[test]
    fn projects_modified_in_the_same_millisecond_keep_a_stable_order() {
        let projects = vec![project("2", "Draft", 20), project("1", "Draft", 20)];

        assert_eq!(
            ids(&visible_projects(&projects, "", Sort::Modified)),
            ["1", "2"]
        );
    }

    #[test]
    fn create_rename_touch_delete_roundtrip() {
        let (store, dir) = temp_store("store");

        assert!(store.list().is_empty());

        let project = store.create("Episode 1", &dir).unwrap();
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.list()[0].name, "Episode 1");

        store.rename(&project.id, "Episode One").unwrap();
        assert_eq!(store.list()[0].name, "Episode One");

        let touched = store.touch(&project.id).unwrap();
        assert!(touched.updated_at >= project.updated_at);

        store.delete(&project.id).unwrap();
        assert!(store.list().is_empty());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn script_survives_a_reload_in_a_fresh_store() {
        let (store, dir) = temp_store("script");
        let project = store.create("Episode 1", &dir).unwrap();
        let lines = [
            ScriptLine {
                text: "First line".to_owned(),
                start_ms: Some(0),
                end_ms: Some(2_000),
                voice: Some("Sanjaya".to_owned()),
            },
            ScriptLine {
                text: "Second line".to_owned(),
                start_ms: Some(2_000),
                end_ms: Some(4_500),
                voice: None,
            },
        ];

        let saved = store.save_script(&project.id, &lines).unwrap();

        assert!(saved.updated_at >= project.updated_at);
        assert_eq!(Store::at(dir.clone()).list()[0].script, lines);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn line_audio_is_numbered_from_one_in_the_project_audio_folder() {
        let (store, dir) = temp_store("line-audio");
        let project = store.create("Episode 1", &dir).unwrap();

        store.write_line_audio(&project.id, 0, b"first").unwrap();
        store.write_line_audio(&project.id, 11, b"twelfth").unwrap();
        store.write_line_audio(&project.id, 0, b"again").unwrap();

        let audio = dir.join(&project.id).join("audio");
        assert_eq!(fs::read(audio.join("0001.wav")).unwrap(), b"again");
        assert_eq!(fs::read(audio.join("0012.wav")).unwrap(), b"twelfth");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn removing_a_line_audio_file_treats_a_missing_file_as_done() {
        let (store, dir) = temp_store("remove-line-audio");
        let project = store.create("Episode 1", &dir).unwrap();
        let root = dir.join(&project.id);

        store.remove_line_audio(&project.id, 0).unwrap();
        store.write_line_audio(&project.id, 0, b"first").unwrap();
        store.remove_line_audio(&project.id, 0).unwrap();

        assert!(!root.join("audio").join("0001.wav").exists());
        assert!(store.read_line_audio(&project.id, 0).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn clearing_line_audio_removes_every_rendered_wav() {
        let (store, dir) = temp_store("clear-line-audio");
        let project = store.create("Episode 1", &dir).unwrap();
        store.write_line_audio(&project.id, 0, b"one").unwrap();
        store.write_line_audio(&project.id, 1, b"two").unwrap();

        store.clear_line_audio(&project.id).unwrap();
        store.clear_line_audio(&project.id).unwrap();

        assert!(!dir.join(&project.id).join("audio").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn deleting_a_line_removes_its_audio_and_shifts_later_files_down() {
        let (store, dir) = temp_store("shift-line-audio");
        let project = store.create("Episode 1", &dir).unwrap();
        store.write_line_audio(&project.id, 0, b"one").unwrap();
        store.write_line_audio(&project.id, 1, b"two").unwrap();
        store.write_line_audio(&project.id, 3, b"four").unwrap();

        store
            .shift_line_audio_after_delete(&project.id, 1, 4)
            .unwrap();

        let audio = dir.join(&project.id).join("audio");
        assert_eq!(fs::read(audio.join("0001.wav")).unwrap(), b"one");
        assert!(
            !audio.join("0002.wav").exists(),
            "the hole left by the removed file is not filled by a stale file"
        );
        assert_eq!(fs::read(audio.join("0003.wav")).unwrap(), b"four");
        assert!(
            !audio.join("0004.wav").exists(),
            "the last line moved down one slot"
        );
        assert_eq!(store.read_line_audio(&project.id, 2).unwrap(), b"four");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_line_audio_write_keeps_the_previous_wav() {
        let (store, dir) = temp_store("failed-line-audio-write");
        let project = store.create("Episode 1", &dir).unwrap();
        store.write_line_audio(&project.id, 0, b"old").unwrap();
        let audio = dir.join(&project.id).join("audio");
        fs::create_dir(audio.join("0001.wav.tmp")).unwrap();

        let cause = store.write_line_audio(&project.id, 0, b"new").unwrap_err();

        assert!(
            cause.contains("Could not write"),
            "the cause names the write: {cause}"
        );
        assert_eq!(fs::read(audio.join("0001.wav")).unwrap(), b"old");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn line_audio_reports_a_missing_project() {
        let (store, dir) = temp_store("missing-line-audio");

        let cause = store.write_line_audio("gone", 0, b"wav").unwrap_err();

        assert!(
            cause.contains("not found"),
            "the cause names the problem: {cause}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_text_script_from_an_older_build_loads_as_untimed_lines() {
        let (_, dir) = temp_store("legacy-script");
        let folder = dir.join("44");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("project.json"),
            r#"{"id":"44","name":"Old","created_at":1,"updated_at":1,"script":["First","Second"]}"#,
        )
        .unwrap();

        let script = Store::at(dir.clone()).list()[0].script.clone();

        assert_eq!(script.len(), 2);
        assert_eq!(script[0].text, "First");
        assert_eq!(script[0].start_ms, None);
        assert_eq!(script[1].text, "Second");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_malformed_line_is_skipped_without_losing_its_neighbours() {
        let (_, dir) = temp_store("mixed-script");
        let folder = dir.join("45");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("project.json"),
            r#"{"id":"45","name":"Mixed","created_at":1,"updated_at":1,"script":["Kept",7,{"text":"Timed","start_ms":1000,"end_ms":3000,"voice":"Sanjaya"}]}"#,
        )
        .unwrap();

        let script = Store::at(dir.clone()).list()[0].script.clone();

        assert_eq!(script.len(), 2);
        assert_eq!(script[0].text, "Kept");
        assert_eq!(script[1].text, "Timed");
        assert_eq!(script[1].end_ms, Some(3_000));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_project_file_written_before_scripts_loads_with_an_empty_script() {
        let (_, dir) = temp_store("no-script");
        let folder = dir.join("42");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("project.json"),
            r#"{"id":"42","name":"Old","created_at":1,"updated_at":1}"#,
        )
        .unwrap();

        let projects = Store::at(dir.clone()).list();

        assert_eq!(projects.len(), 1);
        assert!(projects[0].script.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_malformed_script_loads_as_empty_instead_of_losing_the_project() {
        let (_, dir) = temp_store("bad-script");
        let folder = dir.join("43");
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("project.json"),
            r#"{"id":"43","name":"Odd","created_at":1,"updated_at":1,"script":7}"#,
        )
        .unwrap();

        let projects = Store::at(dir.clone()).list();

        assert_eq!(projects.len(), 1);
        assert!(projects[0].script.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn untitled_name_is_one_past_the_highest_number_in_use() {
        assert_eq!(untitled_name(&[]), "Untitled 1");

        let projects = vec![
            project("1", "Untitled 1", 0),
            project("2", "untitled 7", 0),
            project("3", "Untitled Copy", 0),
            project("4", "Untitled", 0),
        ];
        assert_eq!(untitled_name(&projects), "Untitled 8");
        assert_eq!(untitled_name(&projects[..1]), "Untitled 2");
    }

    #[test]
    fn a_project_created_in_a_chosen_location_is_listed_after_a_restart() {
        let (store, dir) = temp_store("location");
        let chosen = dir.join("chosen");
        fs::create_dir_all(&chosen).unwrap();

        let first = store.create("Episode 1", &chosen).unwrap();
        let second = store.create("Episode 2", &chosen).unwrap();
        assert!(chosen.join(&first.id).join("project.json").is_file());

        let reopened = Store::at(dir.clone());
        assert_eq!(reopened.list().len(), 2);

        reopened.rename(&first.id, "Episode One").unwrap();
        reopened.touch(&first.id).unwrap();
        assert!(chosen.join(&first.id).join("project.json").is_file());
        assert!(reopened.list().iter().any(|p| p.name == "Episode One"));

        reopened.delete(&first.id).unwrap();
        assert!(!chosen.join(&first.id).exists());
        assert_eq!(reopened.list().len(), 1);
        assert_eq!(reopened.list()[0].name, "Episode 2");
        assert_eq!(second.id, reopened.list()[0].id);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_refuses_a_location_that_is_not_an_existing_folder() {
        let (store, dir) = temp_store("bad-location");

        let missing = dir.join("missing");
        assert!(store.create("Episode 1", &missing).is_err());
        assert!(store.list().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_refuses_a_blank_name() {
        let (store, dir) = temp_store("blank-name");

        assert_eq!(
            store.create("   ", &dir).unwrap_err(),
            "Name cannot be empty."
        );
        assert!(store.list().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_makes_the_default_folder_on_first_run() {
        let dir = std::env::temp_dir().join(format!("bedub-first-run-{}", now_millis()));
        let store = Store::at(dir.clone());

        let project = store.create("Episode 1", &dir).unwrap();

        assert!(dir.join(&project.id).join("project.json").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_reports_a_failure_to_write_the_location_index() {
        let (store, dir) = temp_store("index-write");
        let chosen = dir.join("chosen");
        fs::create_dir_all(&chosen).unwrap();
        // a folder where the index file belongs makes remembering the location fail
        fs::create_dir_all(dir.join("locations.json")).unwrap();

        assert!(store.create("Episode 1", &chosen).is_err());
        assert!(store.list().is_empty());
        assert_eq!(fs::read_dir(&chosen).unwrap().count(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn create_refuses_a_relative_location() {
        let (store, dir) = temp_store("relative-location");

        assert_eq!(
            store
                .create("Episode 1", Path::new("relative"))
                .unwrap_err(),
            "Location must be an absolute path."
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_same_location_is_only_registered_once() {
        let (store, dir) = temp_store("dedupe-location");
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();

        store.create("One", &other).unwrap();
        store.create("Two", &other.join(".")).unwrap();

        assert_eq!(store.locations().len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn projects_from_the_default_and_chosen_locations_list_together() {
        let (store, dir) = temp_store("many-locations");
        let chosen = dir.join("chosen");
        fs::create_dir_all(&chosen).unwrap();

        store.create("Default", &dir).unwrap();
        store.create("Chosen", &chosen).unwrap();
        store.create("Chosen Again", &chosen.join(".")).unwrap();

        let reopened = Store::at(dir.clone());
        let projects = reopened.list();
        assert_eq!(projects.len(), 3);
        assert_eq!(
            names(&visible_projects(&projects, "", Sort::Name)),
            ["Chosen", "Chosen Again", "Default"]
        );
        assert_eq!(
            names(&visible_projects(&projects, "chose", Sort::Name)),
            ["Chosen", "Chosen Again"]
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_location_indexed_twice_with_different_spellings_lists_each_project_once() {
        let (store, dir) = temp_store("duplicate-index");
        let chosen = dir.join("chosen");
        fs::create_dir_all(&chosen).unwrap();
        store.create("Episode", &chosen).unwrap();

        let spellings = serde_json::to_string(&vec![chosen.clone(), chosen.join(".")]).unwrap();
        fs::write(dir.join("locations.json"), spellings).unwrap();

        assert_eq!(Store::at(dir.clone()).list().len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn two_projects_created_in_the_same_millisecond_get_distinct_ids() {
        let (store, dir) = temp_store("same-millisecond");

        let first = store.create_at("One", &dir, 1000).unwrap();
        let second = store.create_at("Two", &dir, 1000).unwrap();

        assert_ne!(first.id, second.id);
        assert_eq!(store.list().len(), 2);
        let _ = fs::remove_dir_all(dir);
    }
}
