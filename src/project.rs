use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Deserializer, Serialize};

/// A dubbing project. Identity is `id`; `name` is only a label.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    /// The ordered lines of speech. Empty for projects saved before Scripts existed.
    #[serde(default, deserialize_with = "script_or_empty")]
    pub script: Vec<String>,
}

/// A Script of any other shape (hand-edited, or from a future build) reads as empty.
/// shortcut: a malformed Script is replaced on the next save, no raw value is kept, upgrade
/// when a build ever writes a Script shape this code does not understand.
fn script_or_empty<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Modified,
    Name,
}

/// The Projects to show, in order: case-insensitive substring match on the name, then sorted.
pub fn visible_projects<'a>(
    projects: &'a [Project],
    query: &str,
    sort: Sort,
) -> Vec<&'a Project> {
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

/// One folder per project under the app-data dir, each holding `project.json`.
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new() -> Self {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            root: base.join("Bedub").join("projects"),
        }
    }

    #[cfg(test)]
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.root.join(id).join("project.json")
    }

    pub fn list(&self) -> Vec<Project> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        entries
            .filter_map(|entry| fs::read_to_string(entry.ok()?.path().join("project.json")).ok())
            .filter_map(|json| serde_json::from_str(&json).ok())
            .collect()
    }

    pub fn create(&self, name: &str) -> Result<Project, String> {
        let now = now_millis();
        let project = Project {
            id: now.to_string(),
            name: name.to_owned(),
            created_at: now,
            updated_at: now,
            script: Vec::new(),
        };
        self.save(&project)?;
        Ok(project)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let mut project = self.get(id)?;
        project.name = name.to_owned();
        project.updated_at = now_millis();
        self.save(&project)
    }

    /// Marks the project as opened now.
    pub fn touch(&self, id: &str) -> Result<Project, String> {
        let mut project = self.get(id)?;
        project.updated_at = now_millis();
        self.save(&project)?;
        Ok(project)
    }

    /// Replaces the project's Script and marks it modified.
    pub fn save_script(&self, id: &str, script: &[String]) -> Result<Project, String> {
        let mut project = self.get(id)?;
        project.script = script.to_vec();
        project.updated_at = now_millis();
        self.save(&project)?;
        Ok(project)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        fs::remove_dir_all(self.root.join(id)).map_err(|e| e.to_string())
    }

    fn get(&self, id: &str) -> Result<Project, String> {
        read(&self.file(id)).ok_or_else(|| format!("project {id} not found"))
    }

    fn save(&self, project: &Project) -> Result<(), String> {
        let path = self.file(&project.id);
        fs::create_dir_all(path.parent().expect("project path has a parent"))
            .map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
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

    fn temp_store(label: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!("bedub-{label}-{}", now_millis()));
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

        assert_eq!(ids(&visible_projects(&projects, "draft", Sort::Name)), ["1", "2"]);
    }

    #[test]
    fn projects_modified_in_the_same_millisecond_keep_a_stable_order() {
        let projects = vec![project("2", "Draft", 20), project("1", "Draft", 20)];

        assert_eq!(ids(&visible_projects(&projects, "", Sort::Modified)), ["1", "2"]);
    }

    #[test]
    fn create_rename_touch_delete_roundtrip() {
        let (store, dir) = temp_store("store");

        assert!(store.list().is_empty());

        let project = store.create("Episode 1").unwrap();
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
        let project = store.create("Episode 1").unwrap();
        let lines = ["First line".to_owned(), "Second line".to_owned()];

        let saved = store.save_script(&project.id, &lines).unwrap();

        assert!(saved.updated_at >= project.updated_at);
        assert_eq!(
            Store::at(dir.clone()).list()[0].script,
            ["First line", "Second line"]
        );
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
}
