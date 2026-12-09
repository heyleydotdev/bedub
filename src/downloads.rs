//! Downloads the Model catalogue to disk and reports what a restart finds there.
//!
//! One worker thread per running Model streams its files into `<file>.part`, resuming
//! with HTTP Range requests. The disk is the source of truth: a finished file is renamed
//! into place only after its size (and, for weights, SHA-256) checks out.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use sha2::{Digest, Sha256};
use ureq::Agent;

use crate::{
    models::{self, Model, ModelFile},
    project,
};

/// How often the app asks the engine for progress.
pub const POLL_INTERVAL: Duration = Duration::from_millis(100);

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
}

impl DownloadState {
    /// Whether the download still needs attention in the card menu or Download queue.
    pub fn is_unfinished(self) -> bool {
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
    /// Set when a start was requested while the previous worker was still stopping.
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
    }

    /// Stops transferring at the next chunk, keeping the part files.
    pub fn pause(&mut self, index: usize) {
        let Some(worker) = self.workers.get(index).and_then(Option::as_ref) else {
            return;
        };
        worker.control.pause();
        if self.snapshots[index].state == DownloadState::Downloading {
            self.snapshots[index].state = DownloadState::Paused;
        }
    }

    /// Continues a paused Model from the bytes already on disk.
    pub fn resume(&mut self, index: usize) {
        if self.snapshots.get(index).map(|download| download.state) != Some(DownloadState::Paused) {
            return;
        }
        match self.workers.get(index).and_then(Option::as_ref) {
            Some(worker) => {
                worker.control.resume();
                self.snapshots[index].state = DownloadState::Downloading;
            }
            None => self.spawn(index),
        }
    }

    /// Continues a failed Model from the bytes already on disk.
    pub fn retry(&mut self, index: usize) {
        if self.snapshots.get(index).map(|download| download.state) == Some(DownloadState::Failed) {
            self.spawn(index);
        }
    }

    /// Stops the transfer and forgets the Model's local copy.
    pub fn cancel(&mut self, index: usize) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        if let Some(worker) = self.workers[index].as_ref() {
            worker.control.cancel();
            self.snapshots[index] = Download::default();
            return;
        }
        if !self.snapshots[index].state.is_unfinished() {
            return;
        }
        self.forget(index, model);
    }

    /// Removes a finished Model's files.
    pub fn delete(&mut self, index: usize) {
        let Some(model) = models::CATALOGUE.get(index) else {
            return;
        };
        if self.snapshots[index].state == DownloadState::Downloaded {
            self.forget(index, model);
        }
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
                    self.forget(index, &models::CATALOGUE[index]);
                } else {
                    apply_finish(&mut self.snapshots[index], index, finish);
                }
                if std::mem::take(&mut self.restarts[index])
                    && self.snapshots[index].state != DownloadState::Downloaded
                {
                    self.spawn(index);
                }
            }
        }
        self.workers.iter().enumerate().any(|(index, worker)| {
            let Some(worker) = worker else {
                return false;
            };
            match self.snapshots[index].state {
                DownloadState::Downloading | DownloadState::NotDownloaded => true,
                // A worker that has not parked yet may still finish or fail; keep looking.
                DownloadState::Paused => {
                    !worker.control.parked()
                        || worker.finish.lock().unwrap_or_else(poisoned).is_some()
                }
                DownloadState::Downloaded | DownloadState::Failed => false,
            }
        })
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

    fn forget(&mut self, index: usize, model: &Model) {
        match forget(&self.root, model) {
            Ok(()) => self.snapshots[index] = Download::default(),
            Err(error) => {
                self.snapshots[index].state = DownloadState::Failed;
                self.snapshots[index].error = Some(error);
            }
        }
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
    Failed(String),
}

/// How a worker stops early.
enum Stop {
    Cancelled,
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
                let outcome = match run(model, &base_url, &root, &control, &progress) {
                    Ok(()) => Finish::Done,
                    Err(Stop::Cancelled) => match forget(&root, model) {
                        Ok(()) => Finish::Cancelled,
                        Err(error) => Finish::Failed(error),
                    },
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
}

/// Pause and cancel, shared between the UI thread and the worker.
#[derive(Default)]
struct Control {
    state: Mutex<ControlState>,
    wake: Condvar,
    /// Whether the worker is parked on a pause rather than still finishing a chunk.
    parked: AtomicBool,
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
        *self.lock() = ControlState::Paused;
    }

    fn resume(&self) {
        *self.lock() = ControlState::Running;
        self.wake.notify_all();
    }

    fn cancel(&self) {
        *self.lock() = ControlState::Cancelled;
        self.wake.notify_all();
    }

    /// Blocks while paused and returns an error once cancelled.
    fn check(&self) -> Result<(), Stop> {
        let mut state = self.lock();
        loop {
            match *state {
                ControlState::Running => {
                    self.parked.store(false, Ordering::Relaxed);
                    return Ok(());
                }
                ControlState::Cancelled => return Err(Stop::Cancelled),
                ControlState::Paused => {
                    self.parked.store(true, Ordering::Relaxed);
                    state = self.wake.wait(state).unwrap_or_else(poisoned);
                }
            }
        }
    }

    fn parked(&self) -> bool {
        self.parked.load(Ordering::Relaxed)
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
        }
        Finish::Cancelled => *snapshot = Download::default(),
        Finish::Failed(error) => {
            snapshot.state = DownloadState::Failed;
            snapshot.error = Some(error);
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
            _ => file_len(&part_path(&dir.join(file.name)))
                .unwrap_or(0)
                .min(file.bytes),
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
            progress.store(done, Ordering::Relaxed);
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
        control.check()?;

        done += file.bytes;
        progress.store(done, Ordering::Relaxed);
    }
    control.check()?;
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
    let response = request.call().map_err(http_error)?;
    let status = response.status();
    if status != 200 && status != 206 {
        return Err(Stop::Failed(format!("The server returned HTTP {status}.")));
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
        let read = reader
            .read(&mut chunk)
            .map_err(|error| Stop::Failed(format!("The download stopped: {error}")))?;
        if read == 0 {
            break;
        }
        // Check after reading so a pause holds the chunk in memory instead of losing it.
        control.check()?;
        out.write_all(&chunk[..read])
            .map_err(|error| Stop::Failed(format!("Could not write to disk: {error}")))?;
        have += read as u64;
        if have > file.bytes {
            return Err(Stop::Failed(
                "The server sent more data than the Model file should hold.".to_owned(),
            ));
        }
        progress.store(done + have, Ordering::Relaxed);
    }
    out.sync_all()
        .map_err(|error| Stop::Failed(format!("Could not finish writing to disk: {error}")))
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
        let actual = sha256(part).map_err(Stop::Failed)?;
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

fn http_error(error: ureq::Error) -> Stop {
    Stop::Failed(match error {
        ureq::Error::Status(code, _) => format!("The server returned HTTP {code}."),
        ureq::Error::Transport(error) => format!("The connection failed: {error}"),
    })
}

fn forget(root: &Path, model: &Model) -> Result<(), String> {
    match fs::remove_dir_all(model_dir(root, model)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Could not delete the downloaded files: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        net::TcpListener,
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
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let files: HashMap<&'static str, Vec<u8>> = files.into_iter().collect();
        let handle = thread::spawn(move || {
            let mut ranges = Vec::new();
            for _ in 0..requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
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
                    .unwrap_or("");
                let range = request.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("range")
                        .then(|| value.trim().to_owned())
                });
                ranges.push(range.clone().unwrap_or_default());

                let body = files.get(name).cloned().unwrap_or_default();
                let start = range
                    .as_deref()
                    .and_then(|range| range.strip_prefix("bytes="))
                    .and_then(|range| range.split('-').next())
                    .and_then(|start| start.parse::<usize>().ok())
                    .unwrap_or(0)
                    .min(body.len());
                let rest = &body[start..];
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        rest.len(),
                        start,
                        body.len() - 1,
                        body.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        rest.len()
                    )
                };
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(rest).unwrap();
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
            Err(Stop::Failed(error)) => Finish::Failed(error),
        }
    }

    /// A Model folder whose every file is already at its expected size.
    fn store_complete_model(root: &Path, model: &Model) -> PathBuf {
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
    fn a_fresh_download_writes_every_file_and_verifies_the_weights() {
        let weights = b"the weight bytes".to_vec();
        let config = b"{\"config\":true}".to_vec();
        let model = test_model(vec![
            ModelFile {
                name: "voice.pth",
                bytes: weights.len() as u64,
                sha256: Some(checksum(&weights)),
            },
            ModelFile {
                name: "voice_config.json",
                bytes: config.len() as u64,
                sha256: None,
            },
        ]);
        let (base_url, server) = serve(
            vec![
                ("voice.pth", weights.clone()),
                ("voice_config.json", config.clone()),
            ],
            2,
        );
        let root = temp_root("fresh");

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        let dir = root.join("test/repo");
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert_eq!(fs::read(dir.join("voice_config.json")).unwrap(), config);
        assert!(!dir.join("voice.pth.part").exists());
        assert_eq!(server.join().unwrap(), ["", ""]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_partial_file_resumes_with_a_range_request() {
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

        let outcome = finish(&model, &base_url, &root);

        assert!(matches!(outcome, Finish::Done));
        assert_eq!(fs::read(dir.join("voice.pth")).unwrap(), weights);
        assert!(!dir.join("voice.pth.part").exists());
        assert_eq!(server.join().unwrap(), [format!("bytes={have}-")]);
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

        let complete = temp_root("scan-complete");
        let dir = complete.join("test/repo");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("voice.pth"), b"abcd").unwrap();
        let downloaded = scan(&complete, &model);
        assert_eq!(downloaded.state, DownloadState::Downloaded);
        assert_eq!(downloaded.bytes, 4);

        let _ = fs::remove_dir_all(missing);
        let _ = fs::remove_dir_all(partial);
        let _ = fs::remove_dir_all(complete);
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

        assert!(!downloads.poll());

        assert_eq!(downloads[0].state, DownloadState::NotDownloaded);
        assert!(!dir.exists(), "Cancel removes the copy it raced with");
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
