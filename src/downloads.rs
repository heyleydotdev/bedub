//! Downloads the Model catalogue to disk and reports what a restart finds there.
//!
//! One worker thread per running Model streams its files into `<file>.part`, resuming
//! with HTTP Range requests. The disk is the source of truth: a finished file is renamed
//! into place only after its size and SHA-256 checks out.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use sha2::{Digest, Sha256};
use ureq::Agent;

use crate::{
    logging::{Entry, Level, Source},
    models::{self, Model, ModelFile},
    project,
};

const HUB_URL: &str = "https://huggingface.co";
const USER_AGENT: &str = concat!("bedub/", env!("CARGO_PKG_VERSION"));
const CHUNK_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const PART_SUFFIX: &str = ".part";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DownloadState {
    #[default]
    NotDownloaded,
    Downloading,
    Paused,
    Downloaded,
    Failed,
    Removing,
}

impl DownloadState {
    /// Whether the download still needs attention in the card menu or Download queue.
    pub fn is_unfinished(self) -> bool {
        matches!(
            self,
            Self::Downloading | Self::Paused | Self::Failed | Self::Removing
        )
    }

    /// Whether Cancel can stop the transfer and remove what it stored.
    pub fn can_cancel(self) -> bool {
        matches!(self, Self::Downloading | Self::Paused | Self::Failed)
    }
}

/// What the UI renders for one Model.
#[derive(Clone, Debug, Default)]
pub struct Download {
    pub state: DownloadState,
    pub bytes: u64,
    /// Why the last attempt failed, shown in the Model card's error dialog.
    pub error: Option<String>,
}

impl Download {
    /// The share of `total` bytes already stored, as a percentage.
    pub fn percent(&self, total: u64) -> f32 {
        if total == 0 {
            0.
        } else {
            (self.bytes as f64 * 100. / total as f64) as f32
        }
    }
}

/// The snapshots of every catalogue Model plus the workers still transferring them.
pub struct Downloads {
    root: PathBuf,
    base_url: String,
    snapshots: Vec<Download>,
    workers: Vec<Option<Worker>>,
    /// Set when a start or resume was requested while the previous worker was still stopping.
    restarts: Vec<bool>,
}

impl Downloads {
    /// Reads what is already on disk; nothing starts by itself.
    pub fn load() -> Self {
        Self::new(project::app_data_dir().join("models"), HUB_URL.to_owned())
    }

    #[cfg(test)]
    pub fn at(root: PathBuf, base_url: &str) -> Self {
        Self::new(root, base_url.to_owned())
    }

    fn new(root: PathBuf, base_url: String) -> Self {
        for entry in cleanup(&root, &models::CATALOGUE) {
            entry.emit();
        }
        let count = models::CATALOGUE.len();
        Self {
            snapshots: models::CATALOGUE
                .iter()
                .map(|model| scan(&root, model))
                .collect(),
            root,
            base_url,
            workers: (0..count).map(|_| None).collect(),
            restarts: vec![false; count],
        }
    }

    /// The catalogue's Models in catalogue order.
    pub fn snapshots(&self) -> &[Download] {
        &self.snapshots
    }

    /// Starts fetching a Model, or defers the start until its stopping worker is gone.
    pub fn start(&mut self, index: usize) {
        if index >= self.snapshots.len() || self.snapshots[index].state == DownloadState::Downloaded
        {
            return;
        }
        if self.workers[index].is_some() {
            self.restarts[index] = true;
        } else {
            self.spawn(index);
        }
        log(Level::Info, index, "Started download");
    }

    /// Stops transferring at the next chunk, keeping the part files.
    pub fn pause(&mut self, index: usize) {
        let Some(worker) = self.workers.get(index).and_then(Option::as_ref) else {
            return;
        };
        worker.control.pause();
        // A pause after a Resume that has not taken effect must not restart the worker.
        self.restarts[index] = false;
        if self.snapshots[index].state == DownloadState::Downloading {
            self.snapshots[index].state = DownloadState::Paused;
        }
        log(Level::Info, index, "Paused download");
    }

    /// Continues a paused Model from the bytes already on disk.
    pub fn resume(&mut self, index: usize) {
        if self.snapshots.get(index).map(|download| download.state) != Some(DownloadState::Paused) {
            return;
        }
        match self.workers.get(index).and_then(Option::as_ref) {
            // The old worker stops for the pause and the next one re-requests the rest.
            Some(_) => {
                self.restarts[index] = true;
                self.snapshots[index].state = DownloadState::Downloading;
            }
            None => self.spawn(index),
        }
        log(Level::Info, index, "Resumed download");
    }

    /// Resumes every paused Model; returns whether anything started.
    pub fn resume_paused(&mut self) -> bool {
        let paused: Vec<usize> = self
            .snapshots
            .iter()
            .enumerate()
            .filter(|(_, download)| download.state == DownloadState::Paused)
            .map(|(index, _)| index)
            .collect();
        for &index in &paused {
            self.resume(index);
        }
        !paused.is_empty()
    }

    /// Continues a failed Model from the bytes already on disk.
    pub fn retry(&mut self, index: usize) {
        if self.snapshots.get(index).map(|download| download.state) == Some(DownloadState::Failed) {
            self.spawn(index);
        }
    }

    /// Stops the transfer and removes the Model's local copy.
    pub fn cancel(&mut self, index: usize) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        let state = self.snapshots[index].state;
        if !state.can_cancel() {
            return;
        }
        self.restarts[index] = false;
        log(Level::Info, index, "Cancelled download");
        if let Some(worker) = self.workers[index].as_ref() {
            // The engine removes the files once the stopping worker reports back.
            worker.control.cancel();
            self.mark_removing(index);
            return;
        }
        self.remove(index, model);
    }

    /// Removes a finished Model's files.
    pub fn delete(&mut self, index: usize) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        if self.snapshots[index].state == DownloadState::Downloaded {
            log(Level::Info, index, "Deleting model files");
            self.remove(index, model);
        }
    }

    /// Deletes the Model's folder on a worker thread so the UI never blocks on it.
    fn remove(&mut self, index: usize, model: &'static Model) {
        self.mark_removing(index);
        self.workers[index] = Some(Worker::spawn_removal(model, self.root.clone()));
    }

    fn mark_removing(&mut self, index: usize) {
        self.snapshots[index] = Download {
            state: DownloadState::Removing,
            bytes: 0,
            error: None,
        };
    }

    /// Applies worker progress and results; returns whether the app must keep polling.
    pub fn poll(&mut self) -> bool {
        for index in 0..self.workers.len() {
            let Some(worker) = self.workers[index].as_ref() else {
                continue;
            };
            let bytes = worker.progress.load(Ordering::Relaxed);
            let finish = worker.finish.lock().unwrap_or_else(poisoned).take();
            let finish = match finish {
                Some(finish) => Some(finish),
                // A panicked worker never reports; surface it instead of polling forever.
                None if worker.handle.is_finished() => Some(
                    worker
                        .finish
                        .lock()
                        .unwrap_or_else(poisoned)
                        .take()
                        .unwrap_or(Finish::Failed(
                            "The download worker stopped unexpectedly.".to_owned(),
                        )),
                ),
                None => None,
            };
            self.snapshots[index].bytes = bytes;
            if let Some(finish) = finish {
                let worker = self.workers[index]
                    .take()
                    .expect("the worker was just seen");
                let _ = worker.handle.join();
                if worker.control.is_cancelled() {
                    // A cancel can arrive after the worker reported done, so remove the copy here.
                    self.remove(index, &models::CATALOGUE[index]);
                } else {
                    apply_finish(&mut self.snapshots[index], index, finish);
                }
                // Only a requested stop restarts; a failure reports itself instead of retrying.
                // Keep a deferred start through a removal, not past a finished or failed worker.
                if self.snapshots[index].state != DownloadState::Removing
                    && std::mem::take(&mut self.restarts[index])
                    && matches!(
                        self.snapshots[index].state,
                        DownloadState::Paused | DownloadState::NotDownloaded
                    )
                {
                    self.spawn(index);
                }
            }
        }
        self.workers.iter().any(Option::is_some)
    }

    fn spawn(&mut self, index: usize) {
        let model = &models::CATALOGUE[index];
        let bytes = stored_bytes(&self.root, model);
        self.snapshots[index] = Download {
            state: DownloadState::Downloading,
            bytes,
            error: None,
        };
        self.workers[index] = Some(Worker::spawn(
            model,
            self.root.clone(),
            self.base_url.clone(),
            bytes,
        ));
    }
}

impl std::ops::Index<usize> for Downloads {
    type Output = Download;

    fn index(&self, index: usize) -> &Download {
        &self.snapshots[index]
    }
}

/// What a finished worker reports back.
enum Finish {
    Done,
    Cancelled,
    Paused,
    Failed(String),
    Removed(Result<(), String>),
}

/// How a worker stops early.
enum Stop {
    Cancelled,
    Paused,
    Failed(String),
}

struct Worker {
    control: Arc<Control>,
    progress: Arc<AtomicU64>,
    finish: Arc<Mutex<Option<Finish>>>,
    handle: JoinHandle<()>,
}

impl Worker {
    fn spawn(model: &'static Model, root: PathBuf, base_url: String, done: u64) -> Self {
        let control = Arc::new(Control::default());
        let progress = Arc::new(AtomicU64::new(done));
        let finish = Arc::new(Mutex::new(None));
        let handle = {
            let control = Arc::clone(&control);
            let progress = Arc::clone(&progress);
            let finish = Arc::clone(&finish);
            thread::spawn(move || {
                let span =
                    tracing::info_span!("download", source = "download", model = %model.repo);
                let _guard = span.enter();
                let outcome = match run(model, &base_url, &root, &control, &progress) {
                    Ok(()) => Finish::Done,
                    // The engine removes a cancelled Model's folder after this thread stops.
                    Err(Stop::Cancelled) => Finish::Cancelled,
                    Err(Stop::Paused) => Finish::Paused,
                    Err(Stop::Failed(error)) => Finish::Failed(error),
                };
                *finish.lock().unwrap_or_else(poisoned) = Some(outcome);
            })
        };
        Self {
            control,
            progress,
            finish,
            handle,
        }
    }

    /// Deletes a Model's folder without touching the network.
    fn spawn_removal(model: &'static Model, root: PathBuf) -> Self {
        let finish = Arc::new(Mutex::new(None));
        let handle = {
            let finish = Arc::clone(&finish);
            thread::spawn(move || {
                let span = tracing::info_span!("remove", source = "download", model = %model.repo);
                let _guard = span.enter();
                *finish.lock().unwrap_or_else(poisoned) =
                    Some(Finish::Removed(forget(&root, model)));
            })
        };
        Self {
            control: Arc::new(Control::default()),
            progress: Arc::new(AtomicU64::new(0)),
            finish,
            handle,
        }
    }
}

/// Pause and cancel, shared between the UI thread and the worker.
#[derive(Default)]
struct Control {
    state: Mutex<ControlState>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ControlState {
    #[default]
    Running,
    Paused,
    Cancelled,
}

impl Control {
    fn pause(&self) {
        let mut state = self.lock();
        // Cancel wins: a late Pause must not let the cancelled worker keep its part files.
        if *state == ControlState::Running {
            *state = ControlState::Paused;
        }
    }

    fn cancel(&self) {
        *self.lock() = ControlState::Cancelled;
    }

    /// Returns once the worker may continue, or how it must stop.
    fn check(&self) -> Result<(), Stop> {
        match *self.lock() {
            ControlState::Running => Ok(()),
            ControlState::Paused => Err(Stop::Paused),
            ControlState::Cancelled => Err(Stop::Cancelled),
        }
    }

    fn is_cancelled(&self) -> bool {
        *self.lock() == ControlState::Cancelled
    }

    fn lock(&self) -> MutexGuard<'_, ControlState> {
        self.state.lock().unwrap_or_else(poisoned)
    }
}

fn poisoned<T>(error: std::sync::PoisonError<T>) -> T {
    error.into_inner()
}

fn apply_finish(snapshot: &mut Download, index: usize, finish: Finish) {
    match finish {
        Finish::Done => {
            *snapshot = Download {
                state: DownloadState::Downloaded,
                bytes: models::CATALOGUE[index].bytes(),
                error: None,
            };
            log(Level::Info, index, "Download finished");
        }
        Finish::Cancelled => *snapshot = Download::default(),
        Finish::Paused => {
            snapshot.state = DownloadState::Paused;
            snapshot.error = None;
        }
        Finish::Failed(error) => {
            log(Level::Error, index, &format!("Download failed: {error}"));
            snapshot.state = DownloadState::Failed;
            snapshot.error = Some(error);
        }
        Finish::Removed(Ok(())) => {
            *snapshot = Download::default();
            log(Level::Info, index, "Model files removed");
        }
        Finish::Removed(Err(error)) => {
            log(
                Level::Error,
                index,
                &format!("Could not remove model files: {error}"),
            );
            snapshot.state = DownloadState::Failed;
            snapshot.error = Some(error);
        }
    }
}

fn log(level: Level, index: usize, message: &str) {
    let Some(model) = models::CATALOGUE.get(index) else {
        return;
    };
    match level {
        Level::Error => {
            tracing::error!(source = "download", model = %model.repo, "{}", message)
        }
        Level::Warn => {
            tracing::warn!(source = "download", model = %model.repo, "{}", message)
        }
        Level::Info => {
            tracing::info!(source = "download", model = %model.repo, "{}", message)
        }
    }
}

/// What the files on disk say about a Model.
fn scan(root: &Path, model: &Model) -> Download {
    let dir = model_dir(root, model);
    let complete = model
        .files
        .iter()
        .all(|file| file_len(&dir.join(file.name)) == Some(file.bytes));
    let bytes = stored_bytes(root, model);

    if complete {
        Download {
            state: DownloadState::Downloaded,
            bytes,
            error: None,
        }
    } else if bytes > 0 {
        Download {
            state: DownloadState::Paused,
            bytes,
            error: None,
        }
    } else {
        Download::default()
    }
}

/// The bytes a full download has already stored: finished files plus partial ones.
fn stored_bytes(root: &Path, model: &Model) -> u64 {
    let dir = model_dir(root, model);
    model
        .files
        .iter()
        .map(|file| match file_len(&dir.join(file.name)) {
            Some(bytes) if bytes == file.bytes => file.bytes,
            // An oversized part is discarded on the next attempt, so it stores nothing.
            _ => file_len(&part_path(&dir.join(file.name)))
                .filter(|&have| have <= file.bytes)
                .unwrap_or(0),
        })
        .sum()
}

fn model_dir(root: &Path, model: &Model) -> PathBuf {
    root.join(model.repo)
}

fn part_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(PART_SUFFIX);
    PathBuf::from(name)
}

/// Deletes what `catalogue` no longer names, including the former upstream trees,
/// and returns one entry per affected Model plus one per failed removal.
fn cleanup(root: &Path, catalogue: &[Model]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut affected = vec![false; catalogue.len()];
    for (index, model) in catalogue.iter().enumerate() {
        affected[index] = sweep(&model_dir(root, model), model, &mut entries);
    }
    for owner in owner_prefixes(catalogue) {
        let tree = root.join(owner);
        if !tree.exists() {
            continue;
        }
        for (index, model) in catalogue.iter().enumerate() {
            affected[index] |= root.join(model.upstream).exists();
        }
        if is_dir(&tree) {
            sweep_all(&tree, &mut entries);
        } else {
            remove_file(&tree, &mut entries);
        }
    }
    prune_dir(root, true, &mut entries);
    for (affected, model) in affected.into_iter().zip(catalogue) {
        if affected {
            entries.push(
                Entry::new(
                    Level::Info,
                    Source::Download,
                    "Removed files the catalogue no longer names",
                )
                .model(model.repo),
            );
        }
    }
    entries
}

/// The owner segment of each Model's upstream repository, deduplicated.
fn owner_prefixes(catalogue: &[Model]) -> Vec<&'static str> {
    let mut owners = Vec::new();
    for model in catalogue {
        if let Some((owner, _)) = model.upstream.rsplit_once('/') {
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }
    owners
}

/// Removes everything in a Model's folder except the files the catalogue names and
/// their parts; returns whether it removed anything.
fn sweep(dir: &Path, model: &Model, entries: &mut Vec<Entry>) -> bool {
    let Ok(readable) = fs::read_dir(dir) else {
        return false;
    };
    let mut removed = false;
    for entry in readable.flatten() {
        if catalogue_names(model, &entry.file_name()) {
            continue;
        }
        let path = entry.path();
        removed |= if is_dir(&path) {
            sweep_all(&path, entries)
        } else {
            remove_file(&path, entries)
        };
    }
    removed
}

/// Removes every file below `dir` one at a time, leaving empty folders to pruning.
fn sweep_all(dir: &Path, entries: &mut Vec<Entry>) -> bool {
    let Ok(readable) = fs::read_dir(dir) else {
        return false;
    };
    let mut removed = false;
    for entry in readable.flatten() {
        let path = entry.path();
        removed |= if is_dir(&path) {
            sweep_all(&path, entries)
        } else {
            remove_file(&path, entries)
        };
    }
    removed
}

/// Whether a real folder (not a symlink) sits at `path`, so cleanup never follows one out of the root.
fn is_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// Whether `name` is a file the catalogue downloads, or the partial of one.
fn catalogue_names(model: &Model, name: &OsStr) -> bool {
    model.files.iter().any(|file| {
        name == OsStr::new(file.name) || name == OsStr::new(&format!("{}{PART_SUFFIX}", file.name))
    })
}

/// Removes one file or symlink; a missing path is not a failure.
fn remove_file(path: &Path, entries: &mut Vec<Entry>) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            entries.push(removal_error(path, error));
            false
        }
    }
}

fn removal_error(path: &Path, error: io::Error) -> Entry {
    Entry::new(
        Level::Error,
        Source::Download,
        format!("Could not remove {}: {error}", path.display()),
    )
}

/// Prunes empty folders below `dir`, bottom-up; `is_root` keeps the downloads root itself.
fn prune_dir(dir: &Path, is_root: bool, entries: &mut Vec<Entry>) {
    let Ok(readable) = fs::read_dir(dir) else {
        return;
    };
    let children: Vec<_> = readable.flatten().map(|entry| entry.path()).collect();
    for child in children {
        if is_dir(&child) {
            prune_dir(&child, false, entries);
        }
    }
    if is_root {
        return;
    }
    if fs::read_dir(dir).is_ok_and(|mut rest| rest.next().is_none()) {
        if let Err(error) = fs::remove_dir(dir) {
            entries.push(removal_error(dir, error));
        }
    }
}

fn file_len(path: &Path) -> Option<u64> {
    let metadata = fs::metadata(path).ok()?;
    metadata.is_file().then_some(metadata.len())
}

/// Downloads every file of `model` that is not already complete.
fn run(
    model: &Model,
    base_url: &str,
    root: &Path,
    control: &Control,
    progress: &AtomicU64,
) -> Result<(), Stop> {
    let dir = model_dir(root, model);
    fs::create_dir_all(&dir).map_err(|error| {
        Stop::Failed(format!(
            "Could not create the folder {}: {error}",
            dir.display()
        ))
    })?;
    let agent = ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(READ_TIMEOUT)
        .build();
    let mut done = 0;

    for file in model.files {
        control.check()?;
        let path = dir.join(file.name);
        if file_len(&path) == Some(file.bytes) {
            done += file.bytes;
            progress.fetch_max(done, Ordering::Relaxed);
            continue;
        }
        if path.exists() {
            fs::remove_file(&path).map_err(|error| {
                Stop::Failed(format!("Could not replace {}: {error}", path.display()))
            })?;
        }

        let part = part_path(&path);
        let mut have = file_len(&part).unwrap_or(0);
        if have > file.bytes {
            let _ = fs::remove_file(&part);
            have = 0;
        }
        if have < file.bytes {
            fetch(
                &agent, base_url, model, file, &part, have, done, control, progress,
            )?;
        }
        finish_file(file, &part, &path)?;

        done += file.bytes;
        progress.fetch_max(done, Ordering::Relaxed);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn fetch(
    agent: &Agent,
    base_url: &str,
    model: &Model,
    file: &ModelFile,
    part: &Path,
    mut have: u64,
    done: u64,
    control: &Control,
    progress: &AtomicU64,
) -> Result<(), Stop> {
    let url = format!(
        "{base_url}/{}/resolve/{}/{}",
        model.repo, model.revision, file.name
    );
    let mut request = agent.get(&url);
    if have > 0 {
        request = request.set("Range", &format!("bytes={have}-"));
    }
    let response = request
        .call()
        .map_err(|error| http_error(file.name, &url, error))?;
    let status = response.status();
    if status != 200 && status != 206 {
        return Err(http_status(status, &url));
    }

    let append = status == 206 && have > 0;
    if !append {
        have = 0;
    }
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(!append)
        .append(append)
        .open(part)
        .map_err(|error| Stop::Failed(format!("Could not write {}: {error}", part.display())))?;

    let mut reader = response.into_reader();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(read) => read,
            Err(error) => {
                // A pause cannot interrupt a blocking read, so it must win over the timeout.
                control.check()?;
                return Err(Stop::Failed(format!(
                    "The connection failed while downloading {}: {error}",
                    file.name
                )));
            }
        };
        if read == 0 {
            break;
        }
        // A pause stops the worker; the next attempt re-requests the rest with Range.
        control.check()?;
        out.write_all(&chunk[..read]).map_err(|error| {
            Stop::Failed(format!("Could not write {} to disk: {error}", file.name))
        })?;
        have += read as u64;
        if have > file.bytes {
            return Err(Stop::Failed(format!(
                "The server sent more data than {} should hold.",
                file.name
            )));
        }
        progress.fetch_max(done + have, Ordering::Relaxed);
    }
    out.sync_all().map_err(|error| {
        Stop::Failed(format!(
            "Could not finish writing {} to disk: {error}",
            file.name
        ))
    })
}

/// Checks the completed part and moves it into place.
fn finish_file(file: &ModelFile, part: &Path, path: &Path) -> Result<(), Stop> {
    if file_len(part) != Some(file.bytes) {
        return Err(Stop::Failed(format!(
            "Downloading {} stopped before it was complete.",
            file.name
        )));
    }
    if let Some(expected) = file.sha256 {
        let actual = sha256(part)
            .map_err(|error| Stop::Failed(format!("Could not verify {}: {error}", file.name)))?;
        if actual != expected {
            return Err(match fs::remove_file(part) {
                Ok(()) => Stop::Failed(format!(
                    "{} did not match its checksum, so it was discarded.",
                    file.name
                )),
                Err(error) => Stop::Failed(format!(
                    "{} did not match its checksum and could not be discarded: {error}",
                    file.name
                )),
            });
        }
    }
    fs::rename(part, path)
        .map_err(|error| Stop::Failed(format!("Could not finish {}: {error}", file.name)))
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK_BYTES];
    loop {
        let read = file.read(&mut chunk).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn http_status(code: u16, url: &str) -> Stop {
    Stop::Failed(format!("The server returned HTTP {code} for {url}."))
}

fn http_error(file: &str, url: &str, error: ureq::Error) -> Stop {
    match error {
        ureq::Error::Status(code, _) => http_status(code, url),
        ureq::Error::Transport(error) => Stop::Failed(format!(
            "The connection failed while downloading {file}: {error}"
        )),
    }
}

fn forget(root: &Path, model: &Model) -> Result<(), String> {
    match fs::remove_dir_all(model_dir(root, model)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not delete the downloaded files: {error}")),
    }
}

/// A Model folder whose every file is already at its expected size; tests use it
/// to make a Model read as Downloaded without the network.
#[cfg(test)]
pub(crate) fn store_complete_model(root: &Path, model: &Model) -> PathBuf {
    let dir = root.join(model.repo);
    fs::create_dir_all(&dir).unwrap();
    for file in model.files {
        File::create(dir.join(file.name))
            .unwrap()
            .set_len(file.bytes)
            .unwrap();
    }
    dir
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        net::{TcpListener, TcpStream},
        sync::mpsc,
    };

    fn temp_root(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("bedub-downloads-{label}-{}", project::now_millis()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn checksum(bytes: &[u8]) -> &'static str {
        Box::leak(format!("{:x}", Sha256::digest(bytes)).into_boxed_str())
    }

    fn test_model(files: Vec<ModelFile>) -> Model {
        Model {
            voice: models::Voice {
                name: "Test",
                female: false,
            },
            color: "#60a5fa",
            upstream: "former/upstream",
            repo: "test/repo",
            revision: "v1",
            files: Box::leak(files.into_boxed_slice()),
        }
    }

    /// Serves named files over HTTP, honouring Range, and records each request's Range.
    fn serve(
        files: Vec<(&'static str, Vec<u8>)>,
        requests: usize,
    ) -> (String, JoinHandle<Vec<String>>) {
        serve_with(files, requests, true)
    }

    /// Serves named files over HTTP but answers every request with the whole file.
    fn serve_ignoring_range(
        files: Vec<(&'static str, Vec<u8>)>,
        requests: usize,
    ) -> (String, JoinHandle<Vec<String>>) {
        serve_with(files, requests, false)
    }

    /// Answers the first request with a bare HTTP error status.
    fn serve_status(code: u16) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = read_request(&stream);
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 {code} Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .unwrap();
        });
        (base, handle)
    }

    /// Reads one HTTP request and returns the requested file name and its Range.
    fn read_request(stream: &TcpStream) -> (String, Option<String>) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut request = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                break;
            }
            request.push_str(&line);
        }
        let name = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|path| path.rsplit('/').next())
            .unwrap_or("")
            .to_owned();
        let range = request.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("range")
                .then(|| value.trim().to_owned())
        });
        (name, range)
    }

    /// The byte offset a Range request asks to continue from.
    fn range_start(range: &Option<String>) -> usize {
        range
            .as_deref()
            .and_then(|range| range.strip_prefix("bytes="))
            .and_then(|range| range.split('-').next())
            .and_then(|start| start.parse::<usize>().ok())
            .unwrap_or(0)
    }

    /// The status line and headers for a body served from `start`.
    fn response_head(len: usize, start: usize) -> String {
        if start > 0 {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{len}\r\nConnection: close\r\n\r\n",
                len - start,
                len - 1
            )
        } else {
            format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n")
        }
    }

    fn respond(stream: &mut TcpStream, body: &[u8], start: usize) {
        stream
            .write_all(response_head(body.len(), start).as_bytes())
            .unwrap();
        stream.write_all(&body[start..]).unwrap();
    }

    fn serve_with(
        files: Vec<(&'static str, Vec<u8>)>,
        requests: usize,
        honour_range: bool,
    ) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let files: HashMap<&'static str, Vec<u8>> = files.into_iter().collect();
        let handle = thread::spawn(move || {
            let mut ranges = Vec::new();
            for _ in 0..requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let (name, range) = read_request(&stream);
                ranges.push(range.clone().unwrap_or_default());

                let body = files.get(name.as_str()).cloned().unwrap_or_default();
                let start = if honour_range {
                    range_start(&range).min(body.len())
                } else {
                    0
                };
                respond(&mut stream, &body, start);
            }
            ranges
        });
        (base, handle)
    }

    fn finish(model: &Model, base_url: &str, root: &Path) -> Finish {
        let control = Control::default();
        let progress = AtomicU64::new(0);
        match run(model, base_url, root, &control, &progress) {
            Ok(()) => Finish::Done,
            Err(Stop::Cancelled) => Finish::Cancelled,
            Err(Stop::Paused) => Finish::Paused,
            Err(Stop::Failed(error)) => Finish::Failed(error),
        }
    }

    /// A worker whose thread stays alive until the test reports how it ended.
    fn running_worker(control: Arc<Control>) -> (Worker, mpsc::Sender<Finish>) {
        let (report, wait) = mpsc::channel();
        let finish = Arc::new(Mutex::new(None));
        let handle = {
            let finish = Arc::clone(&finish);
            thread::spawn(move || {
                if let Ok(outcome) = wait.recv() {
                    *finish.lock().unwrap_or_else(poisoned) = Some(outcome);
                }
            })
        };
        (
            Worker {
                control,
                progress: Arc::new(AtomicU64::new(0)),
                finish,
                handle,
            },
            report,
        )
    }

    /// Polls until every worker has stopped.
    fn drain(downloads: &mut Downloads) {
        for _ in 0..5_000 {
            if !downloads.poll() {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("the downloads did not settle");
    }

    /// A downloading Model whose part file is already written and whose worker still runs.
    fn downloading_with_part(
        label: &str,
    ) -> (PathBuf, Downloads, Arc<Control>, mpsc::Sender<Finish>) {
        let root = temp_root(label);
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(part_path(&dir.join(model.files[0].name)), b"ab").unwrap();
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        let control = Arc::new(Control::default());
        let (worker, report) = running_worker(Arc::clone(&control));
        downloads.snapshots[0] = Download {
            state: DownloadState::Downloading,
            bytes: 2,
            error: None,
        };
        downloads.workers[0] = Some(worker);
        (root, downloads, control, report)
    }

    /// A worker whose thread has already stopped, reporting `finish` if it ever did.
    fn finished_worker(control: Arc<Control>, finish: Option<Finish>) -> Worker {
        let handle = thread::spawn(|| {});
        while !handle.is_finished() {
            thread::yield_now();
        }
        Worker {
            control,
            progress: Arc::new(AtomicU64::new(0)),
            finish: Arc::new(Mutex::new(finish)),
            handle,
        }
    }

    #[test]
    fn a_fresh_download_writes_the_onnx_graph_and_config() {
        let graph = b"the graph bytes".to_vec();
        let config = b"{\"config\":true}".to_vec();
        let model = test_model(vec![
            ModelFile {
                name: "voice.onnx",
                bytes: graph.len() as u64,
                sha256: Some(checksum(&graph)),
            },
            ModelFile {
                name: "voice_config.json",
                bytes: config.len() as u64,
                sha256: Some(checksum(&config)),
            },
        ]);
        let (base_url, server) = serve(
            vec![
                ("voice.onnx", graph.clone()),
                ("voice_config.json", config.clone()),
            ],
            2,
        );
        let root = temp_root("fresh");

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        let dir = root.join("test/repo");
        assert_eq!(fs::read(dir.join("voice.onnx")).unwrap(), graph);
        assert_eq!(fs::read(dir.join("voice_config.json")).unwrap(), config);
        assert!(!dir.join("voice.onnx.part").exists());
        assert_eq!(server.join().unwrap(), ["", ""]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_partial_model_scans_as_paused_and_resumes_with_a_range_request() {
        let weights = b"the weight bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: weights.len() as u64,
            sha256: Some(checksum(&weights)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", weights.clone())], 1);
        let root = temp_root("resume");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        let have = 4;
        fs::write(dir.join("voice.pth.part"), &weights[..have]).unwrap();

        let paused = scan(&root, &model);
        assert_eq!(paused.state, DownloadState::Paused);
        assert_eq!(
            paused.bytes, have as u64,
            "the restart sees the bytes already on disk"
        );

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert!(!dir.join("voice.pth.part").exists());
        assert_eq!(server.join().unwrap(), [format!("bytes={have}-")]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn pause_stops_the_worker_and_resume_ranges_from_the_part() {
        let body = b"0123456789abcdef".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: body.len() as u64,
            sha256: Some(checksum(&body)),
        }]);
        let root = temp_root("pause-resume");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (release, wait) = mpsc::channel::<()>();
        let served = body.clone();
        let server = thread::spawn(move || {
            let mut ranges = Vec::new();

            // Send half the body, then stand still until the test pauses.
            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            ranges.push(range.unwrap_or_default());
            stream
                .write_all(response_head(served.len(), 0).as_bytes())
                .unwrap();
            stream.write_all(&served[..8]).unwrap();
            wait.recv().unwrap();
            stream.write_all(&served[8..]).unwrap();

            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            let start = range_start(&range);
            ranges.push(range.unwrap_or_default());
            respond(&mut stream, &served, start);
            ranges
        });

        let control = Arc::new(Control::default());
        let progress = Arc::new(AtomicU64::new(0));
        let outcome = thread::scope(|scope| {
            let worker = {
                let control = Arc::clone(&control);
                let progress = Arc::clone(&progress);
                let model = &model;
                let base_url = &base_url;
                let root = &root;
                scope.spawn(move || run(model, base_url, root, &control, &progress))
            };
            let part = dir.join("voice.pth.part");
            let mut have = 0;
            for _ in 0..5_000 {
                have = file_len(&part).unwrap_or(0);
                if have == 8 {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(have, 8, "the worker wrote the first chunk before pausing");
            control.pause();
            release.send(()).unwrap();
            worker.join().unwrap()
        });

        assert!(matches!(outcome, Err(Stop::Paused)));
        assert_eq!(
            file_len(&dir.join("voice.pth.part")),
            Some(8),
            "Pause keeps the bytes already written"
        );

        let progress = AtomicU64::new(0);
        let outcome = run(&model, &base_url, &root, &Control::default(), &progress);

        assert!(matches!(outcome, Ok(())));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), body);
        assert_eq!(server.join().unwrap(), ["", "bytes=8-"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_server_that_ignores_range_restarts_the_file_from_zero() {
        let weights = b"the weight bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: weights.len() as u64,
            sha256: Some(checksum(&weights)),
        }]);
        let (base_url, server) = serve_ignoring_range(vec![("voice.pth", weights.clone())], 1);
        let root = temp_root("ignored-range");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth.part"), &weights[..4]).unwrap();

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert_eq!(server.join().unwrap(), ["bytes=4-"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_partial_longer_than_expected_is_discarded_and_downloaded_again() {
        let weights = b"the weight bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: weights.len() as u64,
            sha256: Some(checksum(&weights)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", weights.clone())], 1);
        let root = temp_root("oversized");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        let mut oversized = weights.clone();
        oversized.extend_from_slice(b"extra");
        fs::write(dir.join("voice.pth.part"), oversized).unwrap();

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert_eq!(server.join().unwrap(), [""]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_dropped_connection_fails_and_retry_resumes_from_the_part() {
        let body = b"0123456789abcdef".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: body.len() as u64,
            sha256: Some(checksum(&body)),
        }]);
        let root = temp_root("dropped-retry");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let served = body.clone();
        let server = thread::spawn(move || {
            let mut ranges = Vec::new();

            // Promise the whole body but deliver half, then drop the connection.
            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            ranges.push(range.unwrap_or_default());
            stream
                .write_all(response_head(served.len(), 0).as_bytes())
                .unwrap();
            stream.write_all(&served[..8]).unwrap();
            drop(stream);

            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            let start = range_start(&range);
            ranges.push(range.unwrap_or_default());
            respond(&mut stream, &served, start);
            ranges
        });

        let failed = finish(&model, &base_url, &root);

        assert!(
            matches!(failed, Finish::Failed(_)),
            "a dropped connection fails the Model"
        );
        assert_eq!(file_len(&dir.join("voice.pth.part")), Some(8));

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), body);
        assert_eq!(server.join().unwrap(), ["", "bytes=8-"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_worker_that_stops_for_a_pause_keeps_the_model_paused() {
        let root = temp_root("paused-worker");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        let part = part_path(&dir.join(model.files[0].name));
        fs::write(&part, b"ab").unwrap();
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        downloads.snapshots[0].state = DownloadState::Downloading;
        downloads.workers[0] = Some(finished_worker(
            Arc::new(Control::default()),
            Some(Finish::Paused),
        ));

        assert!(!downloads.poll());

        assert_eq!(downloads[0].state, DownloadState::Paused);
        assert!(part.exists(), "Pause keeps the part file");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn weights_that_fail_their_checksum_are_discarded() {
        let expected = b"the real weights".to_vec();
        let served = b"corrupted bytes!".to_vec();
        assert_eq!(expected.len(), served.len());
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: expected.len() as u64,
            sha256: Some(checksum(&expected)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", served)], 1);
        let root = temp_root("checksum");

        let outcome = finish(&model, &base_url, &root);

        let Finish::Failed(error) = outcome else {
            panic!("a checksum mismatch fails the download");
        };
        assert!(error.contains("checksum"), "{error}");
        assert!(!root.join("test/repo/voice.pth").exists());
        assert!(!root.join("test/repo/voice.pth.part").exists());
        let _ = server.join();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_short_config_or_graph_fails_instead_of_finishing() {
        for name in ["voice_config.json", "voice.onnx"] {
            let model = test_model(vec![ModelFile {
                name,
                bytes: 10,
                sha256: None,
            }]);
            let (base_url, server) = serve(vec![(name, b"four".to_vec())], 1);
            let root = temp_root(name);

            let outcome = finish(&model, &base_url, &root);

            let Finish::Failed(error) = outcome else {
                panic!("a short {name} fails the download");
            };
            assert!(error.contains(name), "{error}");
            assert!(
                !root.join("test/repo").join(name).exists(),
                "a short {name} is never renamed into place"
            );
            server.join().unwrap();
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn a_stale_final_file_of_the_wrong_size_is_downloaded_again() {
        let weights = b"the weight bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: weights.len() as u64,
            sha256: Some(checksum(&weights)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", weights.clone())], 1);
        let root = temp_root("stale-final");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth"), b"stale").unwrap();

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert_eq!(server.join().unwrap(), [""]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_non_2xx_response_fails_and_names_the_status_and_url() {
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: 4,
            sha256: None,
        }]);
        let (base_url, server) = serve_status(404);
        let root = temp_root("http-status");

        let outcome = finish(&model, &base_url, &root);

        let Finish::Failed(error) = outcome else {
            panic!("a non-2xx response fails the download");
        };
        assert!(error.contains("404"), "{error}");
        assert!(error.contains("voice.pth"), "{error}");
        assert!(!root.join("test/repo/voice.pth").exists());
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_response_larger_than_the_expected_file_fails() {
        let expected = b"four".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: expected.len() as u64,
            sha256: Some(checksum(&expected)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", b"far too many bytes".to_vec())], 1);
        let root = temp_root("oversized-response");

        let outcome = finish(&model, &base_url, &root);

        let Finish::Failed(error) = outcome else {
            panic!("an oversized response fails the download");
        };
        assert!(error.contains("more data"), "{error}");
        assert!(error.contains("voice.pth"), "{error}");
        assert!(!root.join("test/repo/voice.pth").exists());
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_disk_write_failure_fails_and_names_the_file() {
        let weights = b"the weight bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: weights.len() as u64,
            sha256: Some(checksum(&weights)),
        }]);
        let (base_url, server) = serve(vec![("voice.pth", weights)], 1);
        let root = temp_root("disk-write");
        let dir = root.join("test/repo");
        // A folder where the part file belongs makes the write fail.
        fs::create_dir_all(dir.join("voice.pth.part")).unwrap();

        let outcome = finish(&model, &base_url, &root);

        let Finish::Failed(error) = outcome else {
            panic!("a disk write failure fails the download");
        };
        assert!(error.contains("Could not write"), "{error}");
        assert!(error.contains("voice.pth.part"), "{error}");
        assert!(!dir.join("voice.pth").exists());
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failure_that_arrives_while_paused_surfaces_as_failed() {
        let root = temp_root("paused-failure");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (requested, request_seen) = mpsc::channel::<()>();
        let (release, released) = mpsc::channel::<()>();
        let server = thread::spawn(move || {
            // Hold the response so the failure lands after Pause has taken effect.
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&stream);
            requested.send(()).unwrap();
            released.recv().unwrap();
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        });

        let mut downloads = Downloads::at(root.clone(), &base_url);
        downloads.start(0);
        request_seen.recv().unwrap();
        downloads.pause(0);
        assert_eq!(downloads[0].state, DownloadState::Paused);
        release.send(()).unwrap();

        for _ in 0..5_000 {
            if !downloads.poll() {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(downloads[0].state, DownloadState::Failed);
        assert!(downloads[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("404"));
        // The card cannot silently return to Paused once the transfer is dead.
        downloads.resume(0);
        assert_eq!(downloads[0].state, DownloadState::Failed);

        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scan_reads_complete_paused_and_missing_models_from_disk() {
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: 4,
            sha256: None,
        }]);

        let missing = temp_root("scan-missing");
        assert_eq!(scan(&missing, &model).state, DownloadState::NotDownloaded);

        let partial = temp_root("scan-partial");
        let dir = partial.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth.part"), b"ab").unwrap();
        let paused = scan(&partial, &model);
        assert_eq!(paused.state, DownloadState::Paused);
        assert_eq!(paused.bytes, 2);

        let oversized = temp_root("scan-oversized");
        let dir = oversized.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth.part"), b"abcdef").unwrap();
        assert_eq!(
            scan(&oversized, &model).state,
            DownloadState::NotDownloaded,
            "an oversized part is discarded, so it stores nothing"
        );

        let complete = temp_root("scan-complete");
        let dir = complete.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth"), b"abcd").unwrap();
        let downloaded = scan(&complete, &model);
        assert_eq!(downloaded.state, DownloadState::Downloaded);
        assert_eq!(downloaded.bytes, 4);

        let _ = fs::remove_dir_all(missing);
        let _ = fs::remove_dir_all(partial);
        let _ = fs::remove_dir_all(oversized);
        let _ = fs::remove_dir_all(complete);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_removed_is_reported_with_its_path() {
        use std::os::windows::fs::OpenOptionsExt;

        let root = temp_root("cleanup-failure");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("obsolete.pth");
        fs::write(&path, b"old").unwrap();
        // Rust's delete ignores the readonly attribute on Windows, so hold a handle
        // without delete sharing to make the removal fail the way a lock would.
        let held = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();

        let entries = cleanup(&root, &models::CATALOGUE);

        assert!(path.exists(), "a failed removal leaves the file in place");
        let error = entries
            .iter()
            .find(|entry| entry.level == Level::Error && entry.source == Source::Download)
            .expect("the failed removal is reported");
        assert!(error.message.contains("obsolete.pth"), "{}", error.message);

        drop(held);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_finished_graph_and_partial_config_resume_after_a_scan() {
        let graph = b"the full graph bytes".to_vec();
        let config = b"the config bytes".to_vec();
        let model = test_model(vec![
            ModelFile {
                name: "Voice_1.onnx",
                bytes: graph.len() as u64,
                sha256: Some(checksum(&graph)),
            },
            ModelFile {
                name: "Voice_config.json",
                bytes: config.len() as u64,
                sha256: Some(checksum(&config)),
            },
        ]);
        let (base_url, server) = serve(vec![("Voice_config.json", config.clone())], 1);
        let root = temp_root("resume-partial-config");
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Voice_1.onnx"), &graph).unwrap();
        fs::write(part_path(&dir.join("Voice_config.json")), &config[..4]).unwrap();

        let paused = scan(&root, &model);

        assert_eq!(paused.state, DownloadState::Paused);
        assert_eq!(
            paused.bytes,
            (graph.len() + 4) as u64,
            "the finished graph and the config's part are stored"
        );

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done), "both files finish");
        assert_eq!(
            fs::read(dir.join("Voice_1.onnx")).unwrap(),
            graph,
            "the complete graph is left alone"
        );
        assert_eq!(fs::read(dir.join("Voice_config.json")).unwrap(), config);
        assert_eq!(
            server.join().unwrap(),
            ["bytes=4-"],
            "resume asks for the rest of the config"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cleanup_removes_obsolete_files_and_the_former_upstream_tree() {
        let root = temp_root("cleanup-obsolete");
        let first = &models::CATALOGUE[0];
        let second = &models::CATALOGUE[1];
        let dir = root.join(first.repo);
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("romanizer.py"), b"print()").unwrap();
        fs::write(dir.join("obsolete.pth"), b"old").unwrap();
        fs::write(dir.join("orphan.pth.part"), b"stale").unwrap();
        let old = root.join(second.upstream);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("Roshan_270000.pth"), b"weights").unwrap();
        fs::write(old.join("romanizer.py"), b"print()").unwrap();

        let entries = cleanup(&root, &models::CATALOGUE);

        assert!(!dir.join("assets").exists(), "an unnamed folder is removed");
        assert!(!dir.join("romanizer.py").exists());
        assert!(!dir.join("obsolete.pth").exists());
        assert!(!dir.join("orphan.pth.part").exists());
        assert!(!root.join("dialoglk").exists(), "the former tree is gone");
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.level, entry.source, entry.model.as_deref()))
                .collect::<Vec<_>>(),
            [
                (Level::Info, Source::Download, Some(first.repo)),
                (Level::Info, Source::Download, Some(second.repo)),
            ],
            "one Download entry per affected Model"
        );
        assert!(entries.iter().all(|entry| !entry.message.is_empty()));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_startup_scan_cleans_the_downloads_root() {
        let root = temp_root("startup-cleanup");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("romanizer.py"), b"print()").unwrap();
        let old = root.join(model.upstream);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("Sanjaya_170000.pth"), b"weights").unwrap();

        let _downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");

        assert!(!dir.join("romanizer.py").exists());
        assert!(!root.join("dialoglk").exists());
        assert!(
            !root.join("heyleydotdev").exists(),
            "empty folders are pruned"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_valid_part_survives_the_cleanup_and_still_resumes() {
        let graph = b"the graph bytes".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.onnx",
            bytes: graph.len() as u64,
            sha256: Some(checksum(&graph)),
        }]);
        let (base_url, server) = serve(vec![("voice.onnx", graph.clone())], 1);
        let root = temp_root("cleanup-valid-part");
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        let part = part_path(&dir.join(model.files[0].name));
        fs::write(&part, &graph[..4]).unwrap();

        cleanup(&root, std::slice::from_ref(&model));

        assert!(part.exists(), "a named part is an in-progress download");
        let paused = scan(&root, &model);
        assert_eq!(paused.state, DownloadState::Paused);
        assert_eq!(paused.bytes, 4);

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.onnx")).unwrap(), graph);
        assert_eq!(server.join().unwrap(), ["bytes=4-"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_complete_copy_under_the_old_upstream_folder_scans_as_not_downloaded() {
        let root = temp_root("old-upstream");
        let model = &models::CATALOGUE[0];
        let old = root.join(model.upstream);
        fs::create_dir_all(&old).unwrap();
        for (name, bytes) in [
            ("Sanjaya_170000.pth", 997_726_134),
            ("Sanjaya_config.json", 8_118),
            ("romanizer.py", 2_877),
        ] {
            File::create(old.join(name))
                .unwrap()
                .set_len(bytes)
                .unwrap();
        }

        assert_eq!(
            scan(&root, model).state,
            DownloadState::NotDownloaded,
            "the catalogue no longer looks under the upstream repository"
        );
        assert_eq!(
            fs::read_dir(&old).unwrap().count(),
            3,
            "the scan ignores old upstream copies; cleanup removes them"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_complete_folder_loads_downloaded_and_delete_reclaims_it() {
        let root = temp_root("engine");
        let model = &models::CATALOGUE[0];
        let dir = store_complete_model(&root, model);

        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        assert_eq!(downloads[0].state, DownloadState::Downloaded);
        assert_eq!(downloads[0].bytes, model.bytes());

        downloads.delete(0);
        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "Delete shows the removal while it runs"
        );
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Delete reclaims the Model's folder");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_cancel_after_the_worker_finishes_still_removes_the_files() {
        let root = temp_root("cancel-after-done");
        let model = &models::CATALOGUE[0];
        let dir = store_complete_model(&root, model);
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        let control = Arc::new(Control::default());
        control.cancel();
        downloads.snapshots[0].state = DownloadState::Downloading;
        downloads.workers[0] = Some(finished_worker(control, Some(Finish::Done)));

        assert!(downloads.poll(), "the removal starts once the worker stops");
        assert_eq!(downloads[0].state, DownloadState::Removing);
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Cancel removes the copy it raced with");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancelling_a_downloading_model_removes_every_file_and_returns_to_not_downloaded() {
        let (root, mut downloads, control, report) = downloading_with_part("cancel-downloading");
        let dir = root.join(models::CATALOGUE[0].repo);

        downloads.cancel(0);

        assert!(control.is_cancelled(), "Cancel tells the transfer to stop");
        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "the card shows the cleanup while the worker stops"
        );

        report.send(Finish::Cancelled).unwrap();
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Cancel removes every file the Model stored");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancelling_a_paused_model_removes_every_file_and_returns_to_not_downloaded() {
        let root = temp_root("cancel-paused");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(part_path(&dir.join(model.files[0].name)), b"ab").unwrap();
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        assert_eq!(downloads[0].state, DownloadState::Paused);

        downloads.cancel(0);

        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "the removal runs off the UI thread"
        );
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Cancel removes every file the Model stored");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancelling_a_failed_model_removes_every_file_and_returns_to_not_downloaded() {
        let root = temp_root("cancel-failed");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(part_path(&dir.join(model.files[0].name)), b"ab").unwrap();
        let (base_url, server) = serve_status(404);
        let mut downloads = Downloads::at(root.clone(), &base_url);

        downloads.start(0);
        drain(&mut downloads);
        assert_eq!(downloads[0].state, DownloadState::Failed);

        downloads.cancel(0);

        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "the removal runs off the UI thread"
        );
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Cancel removes every file the Model stored");
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn removing_one_model_leaves_another_model_untouched() {
        let root = temp_root("removal-isolated");
        let first = &models::CATALOGUE[0];
        let second = &models::CATALOGUE[1];
        let first_dir = store_complete_model(&root, first);
        let second_dir = store_complete_model(&root, second);
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        assert_eq!(downloads[0].state, DownloadState::Downloaded);
        assert_eq!(downloads[1].state, DownloadState::Downloaded);

        downloads.delete(0);
        drain(&mut downloads);

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!first_dir.exists());
        assert_eq!(
            downloads[1].state,
            DownloadState::Downloaded,
            "the other Model keeps its state"
        );
        assert_eq!(downloads[1].bytes, second.bytes());
        assert!(second_dir.exists(), "the other Model keeps its files");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_start_requested_during_removal_waits_then_starts_from_zero() {
        let root = temp_root("start-during-removal");
        let model = &models::CATALOGUE[0];
        let dir = root.join(model.repo);
        fs::create_dir_all(&dir).unwrap();
        fs::write(part_path(&dir.join(model.files[0].name)), b"ab").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (ranges, restarted) = mpsc::channel::<String>();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            ranges.send(range.unwrap_or_default()).unwrap();
        });

        let mut downloads = Downloads::at(root.clone(), &base_url);
        assert_eq!(downloads[0].state, DownloadState::Paused);

        downloads.cancel(0);
        downloads.start(0);
        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "the start waits while the files are removed"
        );

        let mut range = None;
        for _ in 0..5_000 {
            downloads.poll();
            if downloads[0].state == DownloadState::Downloading {
                assert_eq!(downloads[0].bytes, 0, "the fresh transfer starts from zero");
            }
            if let Ok(served) = restarted.try_recv() {
                range = Some(served);
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(
            range.as_deref(),
            Some(""),
            "the deferred start requests the whole file once removal completes"
        );
        downloads.cancel(0);
        drain(&mut downloads);
        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_download_started_during_cancel_cleanup_waits_for_the_worker_to_stop() {
        let (root, mut downloads, _control, report) = downloading_with_part("cancel-then-start");

        downloads.cancel(0);
        downloads.start(0);

        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "the new download waits while the cancelled worker stops"
        );
        assert!(downloads.poll(), "the stopping worker is still running");
        assert_eq!(
            downloads[0].state,
            DownloadState::Removing,
            "no second transfer starts before the first has stopped"
        );

        report.send(Finish::Cancelled).unwrap();
        for _ in 0..5_000 {
            downloads.poll();
            if downloads[0].state == DownloadState::Downloading {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(
            downloads[0].state,
            DownloadState::Downloading,
            "the deferred download starts once the cancelled worker has stopped"
        );
        downloads.cancel(0);
        drain(&mut downloads);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_cancelled_attempt_leaves_no_bytes_for_the_next_one() {
        let body = b"0123456789abcdef".to_vec();
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: body.len() as u64,
            sha256: Some(checksum(&body)),
        }]);
        let root = temp_root("cancel-restart");
        let dir = root.join("test/repo");
        fs::create_dir_all(&dir).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (release, wait) = mpsc::channel::<()>();
        let served = body.clone();
        let server = thread::spawn(move || {
            let mut ranges = Vec::new();

            // Deliver half the file, then stand still until the test cancels.
            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            ranges.push(range.unwrap_or_default());
            stream
                .write_all(response_head(served.len(), 0).as_bytes())
                .unwrap();
            stream.write_all(&served[..8]).unwrap();
            wait.recv().unwrap();
            stream.write_all(&served[8..]).unwrap();
            drop(stream);

            let (mut stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            let start = range_start(&range);
            ranges.push(range.unwrap_or_default());
            respond(&mut stream, &served, start);
            ranges
        });

        let control = Arc::new(Control::default());
        let progress = Arc::new(AtomicU64::new(0));
        let cancelled = thread::scope(|scope| {
            let worker = {
                let control = Arc::clone(&control);
                let progress = Arc::clone(&progress);
                let model = &model;
                let base_url = &base_url;
                let root = &root;
                scope.spawn(move || run(model, base_url, root, &control, &progress))
            };
            let part = dir.join("voice.pth.part");
            let mut have = 0;
            for _ in 0..5_000 {
                have = file_len(&part).unwrap_or(0);
                if have == 8 {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(have, 8, "the first attempt wrote some bytes");
            control.cancel();
            release.send(()).unwrap();
            worker.join().unwrap()
        });
        assert!(matches!(cancelled, Err(Stop::Cancelled)));

        // The engine deletes a cancelled Model's folder before any restart.
        forget(&root, &model).unwrap();
        assert!(!dir.exists(), "the cancelled attempt left nothing behind");

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), body);
        assert_eq!(
            server.join().unwrap(),
            ["", ""],
            "the next attempt requests the whole file instead of resuming stale bytes"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn restarting_after_a_cancel_requests_the_whole_file_again() {
        let root = temp_root("cancel-engine-restart");
        let model = &models::CATALOGUE[0];
        let part = part_path(&root.join(model.repo).join(model.files[0].name));
        let weights = model.files[0].bytes;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let (release, wait) = mpsc::channel::<()>();
        let (ranges, restarted) = mpsc::channel::<String>();
        let server = thread::spawn(move || {
            // Deliver a few bytes of the weights, then stand still until the test cancels.
            let (mut stream, _) = listener.accept().unwrap();
            let _ = read_request(&stream);
            stream
                .write_all(response_head(weights as usize, 0).as_bytes())
                .unwrap();
            stream.write_all(&[7; 8]).unwrap();
            wait.recv().unwrap();
            // Another chunk lets the worker notice the cancel and remove its files.
            stream.write_all(&[9; 8]).unwrap();
            drop(stream);

            let (stream, _) = listener.accept().unwrap();
            let (_, range) = read_request(&stream);
            ranges.send(range.unwrap_or_default()).unwrap();
        });

        let mut downloads = Downloads::at(root.clone(), &base_url);
        downloads.start(0);
        for _ in 0..5_000 {
            if file_len(&part).unwrap_or(0) == 8 {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            file_len(&part),
            Some(8),
            "the first attempt wrote some bytes"
        );

        downloads.cancel(0);
        downloads.start(0);
        release.send(()).unwrap();

        let mut range = None;
        for _ in 0..5_000 {
            downloads.poll();
            if let Ok(served) = restarted.try_recv() {
                range = Some(served);
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        assert_eq!(
            range.as_deref(),
            Some(""),
            "the restarted attempt downloads from zero instead of the cancelled part"
        );
        downloads.cancel(0);
        drain(&mut downloads);
        server.join().unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_pause_after_cancel_does_not_resurrect_the_transfer() {
        let (root, mut downloads, _control, report) = downloading_with_part("pause-after-cancel");
        let dir = root.join(models::CATALOGUE[0].repo);

        downloads.cancel(0);
        downloads.pause(0);
        report.send(Finish::Paused).unwrap();
        drain(&mut downloads);

        assert_eq!(
            downloads[0].state,
            DownloadState::NotDownloaded,
            "Cancel stays in force after a late Pause"
        );
        assert!(!dir.exists(), "the cancelled files stay removed");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_delete_that_cannot_remove_the_files_reports_the_failure() {
        let root = temp_root("delete-failure");
        let model = &models::CATALOGUE[0];
        let dir = store_complete_model(&root, model);
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        assert_eq!(downloads[0].state, DownloadState::Downloaded);
        // A plain file where the Model folder belongs makes removal fail.
        fs::remove_dir_all(&dir).unwrap();
        fs::write(&dir, b"not a folder").unwrap();

        downloads.delete(0);
        assert_eq!(downloads[0].state, DownloadState::Removing);
        drain(&mut downloads);

        assert_eq!(
            downloads[0].state,
            DownloadState::Failed,
            "a failed delete is reported instead of showing Not downloaded"
        );
        assert!(downloads[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("Could not delete"));
        let _ = fs::remove_file(&dir);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_failed_cancel_cleanup_is_reported_instead_of_restarting() {
        let (root, mut downloads, _control, report) =
            downloading_with_part("cancel-cleanup-failure");
        let dir = root.join(models::CATALOGUE[0].repo);

        downloads.cancel(0);
        downloads.start(0);
        // A plain file where the Model folder belongs makes the cleanup fail.
        fs::remove_dir_all(&dir).unwrap();
        fs::write(&dir, b"not a folder").unwrap();
        report.send(Finish::Cancelled).unwrap();
        drain(&mut downloads);

        assert_eq!(
            downloads[0].state,
            DownloadState::Failed,
            "the cleanup failure is reported instead of starting a transfer"
        );
        assert!(downloads[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("Could not delete"));
        let _ = fs::remove_file(&dir);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_worker_that_stops_without_reporting_fails_the_model() {
        let root = temp_root("worker-stopped");
        let mut downloads = Downloads::at(root.clone(), "http://127.0.0.1:9");
        downloads.snapshots[0].state = DownloadState::Downloading;
        downloads.workers[0] = Some(finished_worker(Arc::new(Control::default()), None));

        assert!(!downloads.poll());

        assert_eq!(downloads[0].state, DownloadState::Failed);
        assert!(downloads[0]
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("stopped unexpectedly"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_cancelled_control_stops_before_any_request() {
        let model = test_model(vec![ModelFile {
            name: "voice.pth",
            bytes: 4,
            sha256: None,
        }]);
        let root = temp_root("cancelled");
        let control = Control::default();
        control.cancel();
        let progress = AtomicU64::new(0);

        let outcome = run(&model, "http://127.0.0.1:9", &root, &control, &progress);

        assert!(matches!(outcome, Err(Stop::Cancelled)));
        let _ = fs::remove_dir_all(root);
    }
}
