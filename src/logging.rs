//! The app's persistent Log: one JSON object per line, rotated by size, read back
//! by the Logs page. Writes are synchronous because the app logs events, not
//! progress; there is no queue to bound or flush on exit.

use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Mutex, OnceLock,
    },
};

use serde::{Deserialize, Serialize};

/// A log file rotates once it passes this size.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// `bedub.jsonl` plus two rotated files.
const KEEP_FILES: usize = 3;
/// How many entries the Logs page keeps in memory.
pub const RECENT_LIMIT: usize = 5_000;
pub(crate) const FILE_NAME: &str = "bedub.jsonl";

/// How serious an entry is; the Logs page filters on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    /// The spaced label the Logs page shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warn => "Warn",
            Self::Info => "Info",
        }
    }

    /// Position in the Logs page's level toggles.
    pub fn index(self) -> usize {
        match self {
            Self::Error => 0,
            Self::Warn => 1,
            Self::Info => 2,
        }
    }
}

/// The part of Bedub an entry came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    App,
    Project,
    Download,
    Synthesis,
}

impl Source {
    /// The label the Logs page shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::App => "App",
            Self::Project => "Project",
            Self::Download => "Download",
            Self::Synthesis => "Synthesis",
        }
    }
}

/// One recorded event. Ids, never names or Script text, may be attached.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Milliseconds since the Unix epoch.
    pub time: i64,
    pub level: Level,
    pub source: Source,
    /// Redacted of the home folder when written.
    pub message: String,
    /// The Project id, when the event belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// The Model repo id, when the event belongs to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Entry {
    /// Builds an entry stamped with the current time.
    pub fn new(level: Level, source: Source, message: impl Into<String>) -> Self {
        Self {
            time: crate::project::now_millis() as i64,
            level,
            source,
            message: message.into(),
            project: None,
            model: None,
        }
    }

    /// Attaches the Project id the event belongs to.
    pub fn project(mut self, id: impl Into<String>) -> Self {
        self.project = Some(id.into());
        self
    }

    /// Attaches the Model repo id the event belongs to.
    pub fn model(mut self, repo: impl Into<String>) -> Self {
        self.model = Some(repo.into());
        self
    }

    /// Whether this entry contains `query`, already lowercased.
    pub fn matches(&self, query: &str) -> bool {
        self.message.to_lowercase().contains(query)
            || self
                .project
                .as_deref()
                .is_some_and(|project| project.to_lowercase().contains(query))
            || self
                .model
                .as_deref()
                .is_some_and(|model| model.to_lowercase().contains(query))
    }

    /// Writes the entry to the Log and any open Logs page.
    pub fn write(self) {
        write(self);
    }
}

static SINK: OnceLock<Mutex<Option<Sink>>> = OnceLock::new();
static SUBSCRIBERS: OnceLock<Mutex<Vec<SyncSender<Entry>>>> = OnceLock::new();
/// The first reason logging stopped or degraded, shown on the Logs page.
static FAILURE: OnceLock<Mutex<Option<Failure>>> = OnceLock::new();

/// Why logging is degraded or stopped, and which of the two it is.
struct Failure {
    reason: String,
    /// Once entries are no longer saved, a stop outranks an earlier rotation warning.
    stopped: bool,
}

/// The folder holding the Log files.
pub fn dir() -> PathBuf {
    crate::project::app_data_dir().join("logs")
}

/// Why logging stopped or degraded, until a Clear recovers it.
pub fn failure() -> Option<String> {
    failure_slot()
        .lock()
        .ok()?
        .as_ref()
        .map(|failure| failure.reason.clone())
}

fn failure_slot() -> &'static Mutex<Option<Failure>> {
    FAILURE.get_or_init(|| Mutex::new(None))
}

fn record_failure(reason: String) {
    record(reason, false);
}

/// A stop replaces an earlier degraded reason: it says entries are no longer saved.
fn record_stop(reason: String) {
    record(reason, true);
}

fn record(reason: String, stopped: bool) {
    let Ok(mut failure) = failure_slot().lock() else {
        return;
    };
    match failure.as_mut() {
        // The first stop is the one worth showing; a later stop cannot say more.
        Some(existing) if existing.stopped => {}
        Some(existing) if stopped => *existing = Failure { reason, stopped },
        Some(_) => {}
        None => *failure = Some(Failure { reason, stopped }),
    }
}

fn clear_failure() {
    let Ok(mut failure) = failure_slot().lock() else {
        return;
    };
    *failure = None;
}

fn stopped_message(error: &io::Error) -> String {
    format!("Logging stopped: {error}")
}

/// Opens the Log for appending; safe to call once at startup.
pub fn init() {
    clear_failure();
    let sink = Sink::open(&dir())
        .map_err(|error| record_stop(stopped_message(&error)))
        .ok();
    let _ = SINK.set(Mutex::new(sink));
    let _ = SUBSCRIBERS.set(Mutex::new(Vec::new()));
}

/// Logs a panic through the same file, then runs the previous hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()))
            .unwrap_or_else(|| "unknown location".to_owned());
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("panic");
        write_on_panic(Entry::new(
            Level::Error,
            Source::App,
            format!("Panic at {location}: {message}"),
        ));
        previous(info);
    }));
}

/// The newest entries across every kept file, oldest first.
pub fn read_recent(dir: &Path, limit: usize) -> Vec<Entry> {
    if limit == 0 {
        return Vec::new();
    }
    let mut entries = VecDeque::with_capacity(limit);
    for number in (1..KEEP_FILES).rev() {
        read_into(
            &dir.join(format!("{FILE_NAME}.{number}")),
            limit,
            &mut entries,
        );
    }
    read_into(&dir.join(FILE_NAME), limit, &mut entries);
    entries.into()
}

/// Deletes every kept file under `dir`, and starts a fresh one when the live Log
/// belongs to that folder or is stopped with `dir` as its folder.
pub fn clear(dir: &Path) -> io::Result<()> {
    let Some(global) = SINK.get() else {
        // Tests never call `init`, so clear only the folder the page asked for.
        return remove_files(dir);
    };
    let mut sink = global.lock().unwrap_or_else(|error| error.into_inner());
    if clear_sink(&mut sink, dir)? {
        clear_failure();
    }
    Ok(())
}

/// Clears `dir`, touching the live sink only when it belongs to that folder.
/// Returns whether the live Log was cleared or reopened, so the caller knows a
/// failure reason no longer applies.
fn clear_sink(sink: &mut Option<Sink>, dir: &Path) -> io::Result<bool> {
    match sink {
        // A sink pointed elsewhere (a test's temp folder) must keep writing.
        Some(open) if open.dir != dir => {
            remove_files(dir)?;
            Ok(false)
        }
        Some(open) => {
            open.clear()?;
            Ok(true)
        }
        None => {
            // Logging is off; clearing the app's own folder is the retry that reopens it.
            let removed = remove_files(dir);
            if dir != self::dir() {
                removed?;
                return Ok(false);
            }
            match Sink::open(dir) {
                Ok(open) => {
                    *sink = Some(open);
                    // The warning is about logging, so it goes even if a delete failed.
                    clear_failure();
                    removed?;
                    Ok(true)
                }
                Err(error) => {
                    record_stop(stopped_message(&error));
                    Err(error)
                }
            }
        }
    }
}

fn remove_files(dir: &Path) -> io::Result<()> {
    remove_if_present(&dir.join(FILE_NAME))?;
    for number in 1..KEEP_FILES {
        remove_if_present(&dir.join(format!("{FILE_NAME}.{number}")))?;
    }
    Ok(())
}

/// The platform program that opens a path with its default application.
#[cfg(target_os = "windows")]
const OPENER: &str = "explorer";
#[cfg(target_os = "macos")]
const OPENER: &str = "open";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const OPENER: &str = "xdg-open";

/// Reveals a Log folder in the platform file manager.
pub fn open_folder(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    Command::new(OPENER).arg(folder).spawn().map(|_| ())
}

/// Opens a file with the platform's default application for it.
pub fn open_file(file: &Path) -> io::Result<()> {
    Command::new(OPENER).arg(file).spawn().map(|_| ())
}

/// A live feed of entries written from now on; dropping the receiver ends it.
pub fn subscribe() -> Receiver<Entry> {
    let (sender, receiver) = mpsc::sync_channel(256);
    if let Some(subscribers) = SUBSCRIBERS.get() {
        if let Ok(mut subscribers) = subscribers.lock() {
            subscribers.push(sender);
        }
    }
    receiver
}

fn write(mut entry: Entry) {
    entry.message = redact(&entry.message);
    if let Some(sink) = SINK.get() {
        let mut sink = sink.lock().unwrap_or_else(|error| error.into_inner());
        let failure = match sink.as_mut() {
            Some(sink) => sink.write(&entry).err(),
            None => None,
        };
        // A failed write (full disk, removed folder) disables logging instead of
        // retrying and spamming every call site; Clear retries the open.
        if let Some(error) = failure {
            *sink = None;
            record_stop(stopped_message(&error));
        }
    }
    broadcast(&entry);
}

/// The panic path: takes no lock it could wait on, since a panic may hold one.
fn write_on_panic(mut entry: Entry) {
    entry.message = redact(&entry.message);
    if let Some(sink) = SINK.get() {
        if let Ok(mut sink) = sink.try_lock() {
            if let Some(sink) = sink.as_mut() {
                // A failed panic write must not replace the panic being reported.
                let _ = sink.write_line(&entry);
            }
        }
    }
    if let Some(subscribers) = SUBSCRIBERS.get() {
        if let Ok(mut subscribers) = subscribers.try_lock() {
            broadcast_to(&mut subscribers, &entry);
        }
    }
}

fn broadcast(entry: &Entry) {
    let Some(subscribers) = SUBSCRIBERS.get() else {
        return;
    };
    let Ok(mut subscribers) = subscribers.lock() else {
        return;
    };
    broadcast_to(&mut subscribers, entry);
}

fn broadcast_to(subscribers: &mut Vec<SyncSender<Entry>>, entry: &Entry) {
    subscribers.retain(|subscriber| match subscriber.try_send(entry.clone()) {
        // shortcut: a full 256-entry buffer drops the entry from this page only; it is
        // still on disk and the page shows the newest 5,000. Raise or count the drops if
        // a burst above ~1,000 entries/s ever appears.
        Ok(()) | Err(TrySendError::Full(_)) => true,
        Err(TrySendError::Disconnected(_)) => false,
    });
}

/// Replaces the user's home folder with `~` in anything that may carry a path.
fn redact(message: &str) -> String {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok();
    match home {
        Some(home) if !home.is_empty() => redact_with(message, &home),
        _ => message.to_owned(),
    }
}

fn redact_with(message: &str, home: &str) -> String {
    let forward = home.replace('\\', "/");
    message.replace(home, "~").replace(&forward, "~")
}

fn read_into(path: &Path, limit: usize, entries: &mut VecDeque<Entry>) {
    let Ok(file) = File::open(path) else {
        return;
    };
    for line in BufReader::new(file).lines() {
        let Ok(line) = line else {
            break;
        };
        let Ok(entry) = serde_json::from_str::<Entry>(&line) else {
            // A crash can leave one partial line; skip it and keep the rest.
            continue;
        };
        if entries.len() == limit {
            entries.pop_front();
        }
        entries.push_back(entry);
    }
}

struct Sink {
    dir: PathBuf,
    file: Option<File>,
    bytes: u64,
    limit: u64,
}

impl Sink {
    fn open(dir: &Path) -> io::Result<Self> {
        Self::open_with_limit(dir, MAX_BYTES)
    }

    fn open_with_limit(dir: &Path, limit: u64) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = append_file(dir)?;
        let bytes = file.metadata()?.len();
        Ok(Self {
            dir: dir.to_owned(),
            file: Some(file),
            bytes,
            limit,
        })
    }

    /// Appends one line. The panic path calls this directly so it skips rotation,
    /// which can take the blocking failure lock a panic may have interrupted.
    fn write_line(&mut self, entry: &Entry) -> io::Result<()> {
        let mut line = serde_json::to_vec(entry).map_err(io::Error::other)?;
        line.push(b'\n');
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| io::Error::other("the log file is closed"))?;
        file.write_all(&line)?;
        file.flush()?;
        self.bytes += line.len() as u64;
        Ok(())
    }

    fn write(&mut self, entry: &Entry) -> io::Result<()> {
        self.write_line(entry)?;
        if self.bytes >= self.limit {
            // Rotation is maintenance: the current file still takes writes, so logging
            // continues and the next write retries. A rotation that leaves no file open
            // has stopped logging, so report it as a write failure instead.
            if let Err(error) = self.rotate() {
                if self.file.is_none() {
                    return Err(error);
                }
                record_failure(format!("Log rotation failed: {error}"));
            }
        }
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        let base = self.dir.join(FILE_NAME);
        let _ = fs::remove_file(self.dir.join(format!("{FILE_NAME}.{}", KEEP_FILES - 1)));
        let rotated = (|| {
            for number in (1..KEEP_FILES - 1).rev() {
                let from = self.dir.join(format!("{FILE_NAME}.{number}"));
                let to = self.dir.join(format!("{FILE_NAME}.{}", number + 1));
                rename_if_present(&from, &to)?;
            }
            rename_if_present(&base, &self.dir.join(format!("{FILE_NAME}.1")))
        })();
        match rotated {
            Ok(()) => {
                self.file = Some(File::create(&base)?);
                self.bytes = 0;
                Ok(())
            }
            Err(error) => {
                // The current file must keep taking writes after a failed rename.
                self.file = Some(append_file(&self.dir)?);
                Err(error)
            }
        }
    }

    fn clear(&mut self) -> io::Result<()> {
        self.file = None;
        let removed = remove_files(&self.dir);
        // Reopen even after a failed delete, so logging keeps working.
        self.file = Some(File::create(self.dir.join(FILE_NAME))?);
        self.bytes = 0;
        removed
    }
}

fn append_file(dir: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(FILE_NAME))
}

fn rename_if_present(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bedub-log-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entry(message: &str) -> Entry {
        Entry::new(Level::Info, Source::App, message)
    }

    #[test]
    fn writes_and_reads_entries_in_order() {
        let dir = temp_dir("order");
        let mut sink = Sink::open(&dir).unwrap();
        for message in ["first", "second", "third"] {
            sink.write(&entry(message)).unwrap();
        }

        let entries = read_recent(&dir, 10);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.message.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "third"]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_keeps_the_newest_entries() {
        let dir = temp_dir("rotate");
        let mut sink = Sink::open_with_limit(&dir, 120).unwrap();
        for number in 0..20 {
            sink.write(&entry(&format!("entry-{number:02}"))).unwrap();
        }

        assert!(dir.join(format!("{FILE_NAME}.1")).exists());
        let entries = read_recent(&dir, 100);
        assert_eq!(entries.last().unwrap().message, "entry-19");
        assert!(entries.len() < 20);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_recent_keeps_the_newest_limit() {
        let dir = temp_dir("limit");
        let mut sink = Sink::open(&dir).unwrap();
        for number in 0..5 {
            sink.write(&entry(&format!("entry-{number}"))).unwrap();
        }

        let entries = read_recent(&dir, 2);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.message.as_str())
                .collect::<Vec<_>>(),
            ["entry-3", "entry-4"]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_recent_skips_a_partial_line() {
        let dir = temp_dir("partial");
        fs::write(
            dir.join(FILE_NAME),
            "not json\n{\"time\":1,\"level\":\"info\",\"source\":\"app\",\"message\":\"ok\"}\n",
        )
        .unwrap();

        let entries = read_recent(&dir, 10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "ok");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_removes_every_file() {
        let dir = temp_dir("clear");
        let mut sink = Sink::open_with_limit(&dir, 120).unwrap();
        for number in 0..10 {
            sink.write(&entry(&format!("entry-{number}"))).unwrap();
        }

        sink.clear().unwrap();
        assert!(read_recent(&dir, 10).is_empty());
        assert!(!dir.join(format!("{FILE_NAME}.1")).exists());
        // Clear leaves a fresh, writable Log behind.
        sink.write(&entry("after clear")).unwrap();
        assert_eq!(read_recent(&dir, 10).last().unwrap().message, "after clear");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_failure_keeps_writing() {
        let dir = temp_dir("rotate-failure");
        // A directory where the first rotation step renames, so the rename fails.
        fs::write(dir.join(format!("{FILE_NAME}.1")), "old\n").unwrap();
        fs::create_dir_all(dir.join(format!("{FILE_NAME}.2"))).unwrap();

        let mut sink = Sink::open_with_limit(&dir, 120).unwrap();
        for number in 0..20 {
            sink.write(&entry(&format!("entry-{number:02}"))).unwrap();
        }

        let entries = read_recent(&dir, 100);
        assert_eq!(entries.last().unwrap().message, "entry-19");
        assert!(
            failure().is_some_and(|failure| failure.starts_with("Log rotation failed:")),
            "the failed rotation is remembered"
        );
        clear_failure();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_leaves_a_sink_in_another_folder_writing() {
        let live = temp_dir("clear-live");
        let page = temp_dir("clear-page");
        let mut sink = Some(Sink::open(&live).unwrap());
        sink.as_mut()
            .unwrap()
            .write(&entry("before clear"))
            .unwrap();
        fs::write(page.join(FILE_NAME), "page\n").unwrap();

        assert!(!clear_sink(&mut sink, &page).unwrap());

        let mut live_sink = sink.unwrap();
        live_sink.write(&entry("after clear")).unwrap();
        let messages = read_recent(&live, 10)
            .into_iter()
            .map(|entry| entry.message)
            .collect::<Vec<_>>();
        assert_eq!(messages, ["before clear", "after clear"]);
        assert!(!page.join(FILE_NAME).exists());
        let _ = fs::remove_dir_all(&live);
        let _ = fs::remove_dir_all(&page);
    }

    #[test]
    fn clear_only_touches_the_given_dir_before_init() {
        let dir = temp_dir("clear-given");
        let other = temp_dir("clear-other");
        fs::write(dir.join(FILE_NAME), "given\n").unwrap();
        fs::write(other.join(FILE_NAME), "other\n").unwrap();

        clear(&dir).unwrap();

        assert!(!dir.join(FILE_NAME).exists());
        assert!(other.join(FILE_NAME).exists());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn home_directory_is_redacted() {
        assert_eq!(
            redact_with(
                "could not write C:\\Users\\max\\Bedub\\logs",
                "C:\\Users\\max"
            ),
            "could not write ~\\Bedub\\logs"
        );
        assert_eq!(
            redact_with("could not open C:/Users/max/Bedub", "C:\\Users\\max"),
            "could not open ~/Bedub"
        );
    }

    #[test]
    fn search_matches_message_project_and_model() {
        let entry = entry("Download failed")
            .project("1700000000000")
            .model("dialoglk/SinhalaVITS-TTS-M1");
        assert!(entry.matches("download"));
        assert!(entry.matches("1700000"));
        assert!(entry.matches("sinhalavits"));
        assert!(!entry.matches("missing"));
    }
}
