//! Runs Synthesis on one background worker thread, one job at a time.
//!
//! The worker owns the queue, the resident session and the `Runner` seam. The UI
//! thread only submits, cancels and polls. The runner probes its device when the worker
//! starts, so an unusable device is recorded once in the Log instead of failing startup.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle},
};

use crate::{
    models::{self, Model},
    project,
};

/// The sentence the Test voice dialog starts with; it exercises vowel signs, a comma
/// and a question mark.
pub const SHARED_SENTENCE: &str = "ආයුබෝවන්, ඔබට කොහොමද?";

/// The Synthesis worker drives this; `onnx.rs` is the real implementation and tests
/// supply fakes.
pub trait Runner: Send {
    /// Loads `model`'s files from `dir`, replacing any resident session.
    ///
    /// Implementations install a [`CancelToken`] interrupt around any blocking native
    /// call so Cancel can stop the load.
    fn load(
        &mut self,
        model: &'static Model,
        dir: &Path,
        cancel: &CancelToken,
    ) -> Result<(), String>;
    /// Synthesises `text` with the resident session; returns WAV bytes.
    ///
    /// Implementations install a [`CancelToken`] interrupt around the native run and
    /// must treat a cancelled run as an error; the worker turns it into `Cancelled`.
    fn synthesize(&mut self, text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String>;
    /// Releases the resident session.
    fn unload(&mut self);
    /// Why this machine cannot run Models, if it cannot; `None` means ready.
    fn unavailable_reason(&self) -> Option<String> {
        None
    }
}

/// A handle the UI uses to stop a job the worker currently owns.
///
/// The token also carries the native interrupt the runner installs, so cancelling is
/// not just a flag the worker checks between stages: an in-flight load or inference
/// is terminated where the runtime supports it.
type Interrupt = Box<dyn Fn() + Send + 'static>;

#[derive(Clone)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    interrupt: Arc<Mutex<Option<Interrupt>>>,
}

impl CancelToken {
    fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            interrupt: Arc::new(Mutex::new(None)),
        }
    }

    /// Whether Cancel was pressed.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Installs the call that interrupts the current blocking native operation.
    ///
    /// Each stage replaces the previous interrupt; the worker creates one token per
    /// job, so no stale interrupt survives into the next job.
    pub fn install_interrupt(&self, interrupt: impl Fn() + Send + 'static) {
        *self
            .interrupt
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(Box::new(interrupt));
    }

    /// A token that is not cancelled and carries no interrupt.
    #[cfg(test)]
    pub fn idle() -> Self {
        Self::new()
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let interrupt = self
            .interrupt
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(interrupt) = interrupt {
            interrupt();
        }
    }
}

/// Whether one Model's Synthesis is idle, waiting, or running.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum JobState {
    /// Nothing queued or running for this Model.
    #[default]
    Idle,
    /// Waiting behind an earlier job.
    Queued,
    /// The worker is booting the Model's session.
    Loading,
    /// The worker is synthesising it now.
    Running,
    /// Cancel was pressed; the worker is stopping the load or run.
    Cancelling,
}

/// What the UI renders for one Model's Synthesis.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// The Model's current job state.
    pub state: JobState,
    /// The last failure's short cause, until the Model is submitted again.
    pub error: Option<String>,
}

/// How a finished job ended.
#[derive(Clone, Debug)]
pub enum Outcome {
    /// The WAV bytes on success.
    Audio(Vec<u8>),
    /// The short cause on failure.
    Failed(String),
    /// Cancel stopped the job; no audio was produced.
    Cancelled,
}

/// A finished job; `model` indexes the Model catalogue.
#[derive(Clone, Debug)]
pub struct Finished {
    /// The id [`Synthesis::submit`] gave the job, so its caller can claim it.
    pub id: u64,
    /// The catalogue index of the Model that ran.
    pub model: usize,
    /// What the job produced.
    pub outcome: Outcome,
}

/// The queue, snapshots and worker behind the UI's Synthesis handle.
pub struct Synthesis {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
}

struct State {
    jobs: VecDeque<Job>,
    /// The id the next submitted job gets; ids start at 1, so 0 never names a job.
    next_id: u64,
    snapshots: Vec<Snapshot>,
    finished: VecDeque<Finished>,
    /// Models whose session must be unloaded before the next job.
    releases: Vec<usize>,
    running: Option<Running>,
    /// Why the runner reported it cannot run Models, set once at worker startup.
    unavailable: Option<String>,
    /// Whether the worker finished its startup probe.
    probed: bool,
    shutdown: bool,
}

struct Running {
    id: u64,
    model: usize,
    /// Loading until the session is ready, then Running; Cancelling while the stop
    /// is in flight is derived from the token.
    stage: JobState,
    cancel: CancelToken,
}

struct Job {
    id: u64,
    model: usize,
    text: String,
}

impl Synthesis {
    /// Spawns the worker; the runner stays on that thread for its whole life.
    fn spawn(root: PathBuf, mut runner: Box<dyn Runner>) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                jobs: VecDeque::new(),
                next_id: 1,
                snapshots: vec![Snapshot::default(); models::CATALOGUE.len()],
                finished: VecDeque::new(),
                releases: Vec::new(),
                running: None,
                unavailable: None,
                probed: false,
                shutdown: false,
            }),
            ready: Condvar::new(),
        });
        let dispatch = tracing::dispatcher::get_default(|dispatch| dispatch.clone());
        let handle = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    work(&shared, runner.as_mut(), &root)
                })
            })
        };
        Self {
            shared,
            handle: Some(handle),
        }
    }

    /// The app's engine: Models under app data and the real ONNX runner.
    pub fn load() -> Self {
        Self::spawn(
            project::app_data_dir().join("models"),
            Box::new(crate::onnx::OrtRunner::new()),
        )
    }

    /// The engine for tests: `root` holds Models and `runner` stands in for DirectML.
    #[cfg(test)]
    pub fn with_runner(root: PathBuf, runner: Box<dyn Runner>) -> Self {
        crate::logging::ensure_test_subscriber();
        Self::spawn(root, runner)
    }

    /// Queues `text` for `model`; the job runs when every earlier job has finished.
    ///
    /// Returns the job's id for [`Finished`], or 0 when `model` is not in the catalogue.
    pub fn submit(&self, model: usize, text: impl Into<String>) -> u64 {
        let Some(snapshot) = self.model_index(model) else {
            return 0;
        };
        let mut state = lock(&self.shared);
        state.snapshots[snapshot].error = None;
        let id = state.next_id;
        state.next_id += 1;
        state.jobs.push_back(Job {
            id,
            model: snapshot,
            text: text.into(),
        });
        state.settle(snapshot);
        self.shared.ready.notify_one();
        id
    }

    /// Stops every queued job whose id is in `ids`, and cancels the running one when it
    /// is among them. Used by a batch that owns a subset of the queue.
    pub fn cancel_ids(&self, ids: &[u64]) {
        let cancel = {
            let mut state = lock(&self.shared);
            state.jobs.retain(|job| !ids.contains(&job.id));
            state
                .running
                .as_ref()
                .filter(|running| ids.contains(&running.id))
                .map(|running| running.cancel.clone())
        };
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
        let mut state = lock(&self.shared);
        for model in 0..state.snapshots.len() {
            state.settle(model);
        }
    }

    /// Drops `model`'s queued jobs and unloads its session once the worker is free, for
    /// example after its files go. A running job still finishes.
    pub fn release(&self, model: usize) {
        let Some(snapshot) = self.model_index(model) else {
            return;
        };
        let mut state = lock(&self.shared);
        state.jobs.retain(|job| job.model != snapshot);
        state.releases.push(snapshot);
        state.settle(snapshot);
        self.shared.ready.notify_one();
    }

    /// Why this machine cannot run Models, if the startup probe found a reason; waits for
    /// the worker's one-time probe.
    #[allow(dead_code)] // The startup probe tests read it.
    pub fn unavailable_reason(&self) -> Option<String> {
        let mut state = lock(&self.shared);
        while !state.probed {
            state = self
                .shared
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        }
        state.unavailable.clone()
    }

    /// One snapshot per catalogue Model, in catalogue order.
    pub fn snapshots(&self) -> Vec<Snapshot> {
        lock(&self.shared).snapshots.clone()
    }

    /// The stage of one submitted job, for tracking a line's progress in a batch.
    pub fn job_state(&self, job: u64) -> JobState {
        let state = lock(&self.shared);
        if let Some(running) = &state.running {
            if running.id == job {
                return if running.cancel.is_cancelled() {
                    JobState::Cancelling
                } else {
                    running.stage
                };
            }
        }
        if state.jobs.iter().any(|queued| queued.id == job) {
            JobState::Queued
        } else {
            JobState::Idle
        }
    }

    /// The oldest finished job, if any.
    pub fn take_finished(&self) -> Option<Finished> {
        lock(&self.shared).finished.pop_front()
    }

    fn model_index(&self, model: usize) -> Option<usize> {
        (model < models::CATALOGUE.len()).then_some(model)
    }
}

impl Drop for Synthesis {
    fn drop(&mut self) {
        // shortcut: Exit cancels a running job and still waits for the native call to
        // stop and the resident session to unload; revisit if exit ever stalls.
        let cancel = {
            let mut state = lock(&self.shared);
            state.shutdown = true;
            let cancel = state.running.as_ref().map(|running| running.cancel.clone());
            self.shared.ready.notify_all();
            cancel
        };
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl State {
    /// Derives a Model's state from what is queued and running.
    fn settle(&mut self, model: usize) {
        self.snapshots[model].state = match self.running.as_ref() {
            Some(running) if running.model == model => {
                if running.cancel.is_cancelled() {
                    JobState::Cancelling
                } else {
                    running.stage
                }
            }
            _ if self.jobs.iter().any(|job| job.model == model) => JobState::Queued,
            _ => JobState::Idle,
        };
    }
}

/// Writes a Test voice WAV under `<root>/<voice>/<timestamp>.wav` and returns the path.
pub fn write_test_voice(root: &Path, voice: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = root.join(voice);
    fs::create_dir_all(&dir)
        .map_err(|error| format!("Could not create the Test voice folder: {error}"))?;
    let mut timestamp = project::now_millis();
    loop {
        let path = dir.join(format!("{timestamp}.wav"));
        if path.exists() {
            timestamp += 1;
            continue;
        }
        return fs::write(&path, bytes)
            .map(|()| path)
            .map_err(|error| format!("Could not write the Test voice file: {error}"));
    }
}

fn work(shared: &Shared, runner: &mut dyn Runner, root: &Path) {
    let worker_span = tracing::info_span!("synthesis", source = "synthesis");
    let _worker_guard = worker_span.enter();
    let unavailable = runner.unavailable_reason();
    if let Some(reason) = &unavailable {
        tracing::error!("{}", reason);
    }
    {
        let mut state = lock(shared);
        state.unavailable = unavailable;
        state.probed = true;
        shared.ready.notify_all();
    }
    let mut resident = None;
    loop {
        let mut state = lock(shared);
        let job = loop {
            if state.shutdown {
                break None;
            }
            if !state.releases.is_empty() {
                let model = state.releases.pop().expect("just seen");
                if resident == Some(model) {
                    // Unload outside the lock so the UI keeps responding.
                    drop(state);
                    runner.unload();
                    resident = None;
                    state = lock(shared);
                }
                continue;
            }
            if let Some(job) = state.jobs.pop_front() {
                let stage = if resident == Some(job.model) {
                    JobState::Running
                } else {
                    JobState::Loading
                };
                let cancel = CancelToken::new();
                state.running = Some(Running {
                    id: job.id,
                    model: job.model,
                    stage,
                    cancel: cancel.clone(),
                });
                state.settle(job.model);
                break Some((job, cancel));
            }
            state = shared
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        };
        drop(state);

        let Some((job, cancel)) = job else {
            // Shutting down: release the session before the thread ends.
            if resident.take().is_some() {
                runner.unload();
            }
            return;
        };

        let outcome = {
            let job_span = tracing::info_span!(
                "job",
                model = %models::CATALOGUE[job.model].repo,
                job = job.id
            );
            let _job_guard = job_span.enter();
            let outcome = match run_job(runner, &mut resident, root, &job, &cancel, shared) {
                _ if cancel.is_cancelled() => Outcome::Cancelled,
                Ok(bytes) => Outcome::Audio(bytes),
                Err(cause) => Outcome::Failed(cause),
            };
            if let Outcome::Failed(cause) = &outcome {
                tracing::error!("{}", cause);
            }
            outcome
        };

        let mut state = lock(shared);
        state.running = None;
        state.snapshots[job.model].error = match &outcome {
            Outcome::Failed(cause) => Some(cause.clone()),
            _ => None,
        };
        state.settle(job.model);
        state.finished.push_back(Finished {
            id: job.id,
            model: job.model,
            outcome,
        });
    }
}

/// Reuses the resident session when it is the same Model, otherwise swaps it out.
fn run_job(
    runner: &mut dyn Runner,
    resident: &mut Option<usize>,
    root: &Path,
    job: &Job,
    cancel: &CancelToken,
    shared: &Shared,
) -> Result<Vec<u8>, String> {
    if cancel.is_cancelled() {
        return Err("Cancelled".to_owned());
    }
    if *resident != Some(job.model) {
        if resident.take().is_some() {
            runner.unload();
        }
        let model = &models::CATALOGUE[job.model];
        runner.load(model, &root.join(model.repo), cancel)?;
        // Cancelled during the load: the runner has no usable session to keep.
        if cancel.is_cancelled() {
            return Err("Cancelled".to_owned());
        }
        *resident = Some(job.model);
        let mut state = lock(shared);
        if let Some(running) = state.running.as_mut() {
            running.stage = JobState::Running;
        }
        state.settle(job.model);
    }
    runner.synthesize(&job.text, cancel)
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared
        .state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::{Entry, Level, Source};
    use std::{
        sync::{Arc, Condvar, Mutex},
        thread,
        time::Duration,
    };
    use tracing_subscriber::layer::SubscriberExt as _;

    fn capture_layer(entries: Arc<Mutex<Vec<Entry>>>) -> impl tracing::Subscriber + Send + Sync {
        tracing_subscriber::registry().with(crate::logging::LogLayer::new(move |entry| {
            entries.lock().unwrap().push(entry)
        }))
    }

    const TIMEOUT_STEPS: usize = 5_000;

    /// Holds the fake's `synthesize` until the test lets it continue.
    #[derive(Default)]
    struct Gate {
        inner: Mutex<GateInner>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct GateInner {
        paused: bool,
        entered: usize,
    }

    impl Gate {
        fn pause(&self) {
            self.inner.lock().unwrap().paused = true;
        }

        fn enter(&self) {
            let mut inner = self.inner.lock().unwrap();
            inner.entered += 1;
            self.changed.notify_all();
            while inner.paused {
                inner = self.changed.wait(inner).unwrap();
            }
        }

        fn wait_entered(&self) {
            let mut inner = self.inner.lock().unwrap();
            while inner.entered == 0 {
                inner = self.changed.wait(inner).unwrap();
            }
            inner.entered -= 1;
        }

        fn resume(&self) {
            self.inner.lock().unwrap().paused = false;
            self.changed.notify_all();
        }
    }

    #[derive(Default)]
    struct Recorded {
        events: Vec<String>,
        dirs: Vec<PathBuf>,
    }

    struct Fake {
        recorded: Arc<Mutex<Recorded>>,
        gate: Arc<Gate>,
        load_gate: Arc<Gate>,
        load_cause: Option<&'static str>,
        synth_cause: Option<&'static str>,
        unavailable: Option<&'static str>,
    }

    impl Runner for Fake {
        fn load(
            &mut self,
            model: &'static Model,
            dir: &Path,
            cancel: &CancelToken,
        ) -> Result<(), String> {
            let mut recorded = self.recorded.lock().unwrap();
            recorded.events.push(format!("load {}", model.repo));
            recorded.dirs.push(dir.to_owned());
            drop(recorded);
            self.load_gate.enter();
            if cancel.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            self.load_cause
                .map_or(Ok(()), |cause| Err(cause.to_owned()))
        }

        fn synthesize(&mut self, text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push(format!("synthesize {text}"));
            self.gate.enter();
            if cancel.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            self.synth_cause
                .map_or(Ok(text.as_bytes().to_vec()), |cause| Err(cause.to_owned()))
        }

        fn unload(&mut self) {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push("unload".to_owned());
        }

        fn unavailable_reason(&self) -> Option<String> {
            self.unavailable.map(str::to_owned)
        }
    }

    /// A runner whose synthesize installs the Cancel interrupt that opens its gate,
    /// so dropping the engine can prove it cancels before joining.
    struct Interruptible {
        recorded: Arc<Mutex<Recorded>>,
        gate: Arc<Gate>,
    }

    impl Runner for Interruptible {
        fn load(
            &mut self,
            model: &'static Model,
            _dir: &Path,
            _cancel: &CancelToken,
        ) -> Result<(), String> {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push(format!("load {}", model.repo));
            Ok(())
        }

        fn synthesize(&mut self, text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String> {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push(format!("synthesize {text}"));
            let gate = Arc::clone(&self.gate);
            cancel.install_interrupt(move || gate.resume());
            self.gate.enter();
            if cancel.is_cancelled() {
                Err("cancelled".to_owned())
            } else {
                Ok(text.as_bytes().to_vec())
            }
        }

        fn unload(&mut self) {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push("unload".to_owned());
        }
    }

    fn fake_synthesis(label: &str) -> (Synthesis, Arc<Mutex<Recorded>>, Arc<Gate>, Arc<Gate>) {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let gate = Arc::new(Gate::default());
        let load_gate = Arc::new(Gate::default());
        let runner = Box::new(Fake {
            recorded: Arc::clone(&recorded),
            gate: Arc::clone(&gate),
            load_gate: Arc::clone(&load_gate),
            load_cause: None,
            synth_cause: None,
            unavailable: None,
        });
        let synthesis = Synthesis::with_runner(PathBuf::from(label), runner);
        (synthesis, recorded, gate, load_gate)
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..TIMEOUT_STEPS {
            if done() {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("timed out waiting for {what}");
    }

    fn results(synthesis: &Synthesis, count: usize) -> Vec<Finished> {
        let mut finished = Vec::new();
        wait_until("Synthesis results", || {
            while let Some(finished_job) = synthesis.take_finished() {
                finished.push(finished_job);
            }
            finished.len() >= count
        });
        finished
    }

    fn events(recorded: &Arc<Mutex<Recorded>>) -> Vec<String> {
        recorded.lock().unwrap().events.clone()
    }

    #[test]
    fn job_state_names_the_running_and_queued_jobs() {
        let (synthesis, _recorded, gate, _load_gate) = fake_synthesis("job-state");
        gate.pause();
        let running = synthesis.submit(0, "running");
        gate.wait_entered();
        let queued = synthesis.submit(0, "queued");

        assert_eq!(synthesis.job_state(running), JobState::Running);
        assert_eq!(synthesis.job_state(queued), JobState::Queued);
        assert_eq!(synthesis.job_state(999), JobState::Idle);

        synthesis.cancel_ids(&[running, queued]);
        gate.resume();
        results(&synthesis, 1);
    }

    #[test]
    fn jobs_run_in_submission_order_on_one_thread() {
        let (synthesis, recorded, _gate, _load_gate) = fake_synthesis("order");
        synthesis.submit(0, "one");
        synthesis.submit(0, "two");
        synthesis.submit(1, "three");

        let finished = results(&synthesis, 3);

        let results: Vec<_> = finished
            .iter()
            .map(|finished| match &finished.outcome {
                Outcome::Audio(bytes) => (finished.model, bytes.clone()),
                other => panic!("expected audio, got {other:?}"),
            })
            .collect();
        assert_eq!(
            results,
            vec![
                (0, b"one".to_vec()),
                (0, b"two".to_vec()),
                (1, b"three".to_vec()),
            ]
        );
        assert_eq!(
            events(&recorded),
            [
                "load heyleydotdev/bedub-sinhala-sanjaya",
                "synthesize one",
                "synthesize two",
                "unload",
                "load heyleydotdev/bedub-sinhala-roshan",
                "synthesize three",
            ]
        );
    }

    #[test]
    fn cancelling_a_queued_job_before_it_starts_never_reaches_the_runner() {
        let (synthesis, recorded, gate, _load_gate) = fake_synthesis("cancel-queued");
        gate.pause();
        synthesis.submit(0, "running");
        gate.wait_entered();
        let queued = synthesis.submit(1, "queued");
        synthesis.cancel_ids(&[queued]);
        gate.resume();

        let finished = results(&synthesis, 1);

        assert_eq!(finished.len(), 1, "only the running job reports");
        assert_eq!(finished[0].model, 0);
        assert_eq!(synthesis.snapshots()[1].state, JobState::Idle);
        assert!(synthesis.take_finished().is_none());
        assert!(
            !events(&recorded)
                .iter()
                .any(|event| event.contains("SinhalaVITS-TTS-M2")),
            "the cancelled Model is never loaded"
        );
    }

    #[test]
    fn cancelling_by_id_drops_only_that_batchs_jobs() {
        let (synthesis, recorded, gate, _load_gate) = fake_synthesis("cancel-ids");
        gate.pause();
        let running = synthesis.submit(0, "running");
        gate.wait_entered();
        let doomed = synthesis.submit(1, "doomed");
        let kept = synthesis.submit(1, "kept");
        synthesis.cancel_ids(&[doomed]);
        assert_eq!(
            synthesis.snapshots()[1].state,
            JobState::Queued,
            "the other job in the same Model queue survives"
        );
        gate.resume();

        let finished = results(&synthesis, 2);

        assert_eq!(finished[0].id, running);
        assert_eq!(finished[1].id, kept, "the cancelled id never reports");
        assert!(
            !events(&recorded)
                .iter()
                .any(|event| event == "synthesize doomed"),
            "the cancelled job never reaches the runner"
        );
    }

    #[test]
    fn cancelling_a_running_job_reports_cancelled_and_drops_its_next_job() {
        let (synthesis, recorded, gate, _load_gate) = fake_synthesis("cancel-running");
        gate.pause();
        let running = synthesis.submit(0, "running");
        gate.wait_entered();
        let next = synthesis.submit(0, "next");
        synthesis.cancel_ids(&[running, next]);
        assert_eq!(
            synthesis.snapshots()[0].state,
            JobState::Cancelling,
            "Cancel is visible while the run is stopping"
        );
        gate.resume();

        let finished = results(&synthesis, 1);

        assert_eq!(finished.len(), 1, "only the running job reports");
        assert!(matches!(finished[0].outcome, Outcome::Cancelled));
        assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
        assert_eq!(
            synthesis.snapshots()[0].error,
            None,
            "a cancel is not a failure"
        );
        assert_eq!(
            events(&recorded),
            [
                "load heyleydotdev/bedub-sinhala-sanjaya",
                "synthesize running",
            ],
            "the dropped job never runs"
        );
    }

    #[test]
    fn cancelling_while_the_model_loads_reports_cancelled_without_synthesising() {
        let (synthesis, recorded, _gate, load_gate) = fake_synthesis("cancel-load");
        load_gate.pause();
        let job = synthesis.submit(0, "text");
        load_gate.wait_entered();
        assert_eq!(synthesis.snapshots()[0].state, JobState::Loading);

        synthesis.cancel_ids(&[job]);
        assert_eq!(synthesis.snapshots()[0].state, JobState::Cancelling);
        load_gate.resume();

        let finished = results(&synthesis, 1);

        assert!(matches!(finished[0].outcome, Outcome::Cancelled));
        assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
        assert!(
            !events(&recorded)
                .iter()
                .any(|event| event.starts_with("synthesize")),
            "a cancelled load never reaches synthesis"
        );
    }

    #[test]
    fn a_cancel_writes_no_error_log_entry() {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let gate = Arc::new(Gate::default());
        gate.pause();
        let entries = Arc::new(Mutex::new(Vec::new()));
        let synthesis =
            tracing::subscriber::with_default(capture_layer(Arc::clone(&entries)), || {
                Synthesis::with_runner(
                    PathBuf::from("cancel-log"),
                    Box::new(Fake {
                        recorded,
                        gate: Arc::clone(&gate),
                        load_gate: Arc::new(Gate::default()),
                        load_cause: None,
                        synth_cause: None,
                        unavailable: None,
                    }),
                )
            });
        let job = synthesis.submit(0, "text");
        gate.wait_entered();
        synthesis.cancel_ids(&[job]);
        gate.resume();

        let finished = results(&synthesis, 1);

        assert!(matches!(finished[0].outcome, Outcome::Cancelled));
        assert!(
            entries.lock().unwrap().is_empty(),
            "a cancel is not a failure and writes no Log entry"
        );
    }

    #[test]
    fn a_cancelled_load_leaves_no_resident_session() {
        let (synthesis, recorded, _gate, load_gate) = fake_synthesis("cancel-resident-load");
        load_gate.pause();
        let job = synthesis.submit(0, "first");
        load_gate.wait_entered();
        synthesis.cancel_ids(&[job]);
        load_gate.resume();
        let finished = results(&synthesis, 1);
        assert!(matches!(finished[0].outcome, Outcome::Cancelled));

        synthesis.submit(0, "second");
        let finished = results(&synthesis, 1);

        assert!(matches!(finished[0].outcome, Outcome::Audio(_)));
        assert_eq!(
            events(&recorded)
                .into_iter()
                .filter(|event| event.starts_with("load "))
                .count(),
            2,
            "a later job for the same Model loads again"
        );
    }

    #[test]
    fn a_cancelled_run_keeps_the_resident_session() {
        let (synthesis, recorded, gate, _load_gate) = fake_synthesis("cancel-resident-run");
        gate.pause();
        synthesis.submit(0, "warm");
        gate.wait_entered();
        gate.resume();
        results(&synthesis, 1);

        gate.pause();
        let job = synthesis.submit(0, "running");
        gate.wait_entered();
        synthesis.cancel_ids(&[job]);
        gate.resume();
        let finished = results(&synthesis, 1);
        assert!(matches!(finished[0].outcome, Outcome::Cancelled));

        synthesis.submit(0, "after");
        let finished = results(&synthesis, 1);

        assert!(matches!(finished[0].outcome, Outcome::Audio(_)));
        assert_eq!(
            events(&recorded)
                .into_iter()
                .filter(|event| event.starts_with("load "))
                .count(),
            1,
            "a cancelled run keeps the resident session"
        );
    }

    #[test]
    fn dropping_the_engine_mid_run_cancels_the_job_before_the_worker_joins() {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let gate = Arc::new(Gate::default());
        gate.pause();
        let synthesis = Synthesis::with_runner(
            PathBuf::from("drop-running"),
            Box::new(Interruptible {
                recorded: Arc::clone(&recorded),
                gate: Arc::clone(&gate),
            }),
        );
        synthesis.submit(0, "running");
        gate.wait_entered();

        let dropped = thread::spawn(move || drop(synthesis));
        dropped.join().expect("the worker joins after cancellation");

        assert_eq!(
            events(&recorded),
            [
                "load heyleydotdev/bedub-sinhala-sanjaya",
                "synthesize running",
                "unload",
            ],
            "the interrupt releases the run and the worker unloads before returning"
        );
    }

    #[test]
    fn a_resident_model_is_reused_and_another_unloads_it_first() {
        let (synthesis, recorded, _gate, _load_gate) = fake_synthesis("session");
        synthesis.submit(0, "a");
        results(&synthesis, 1);
        synthesis.submit(0, "b");
        results(&synthesis, 1);
        synthesis.submit(1, "c");
        results(&synthesis, 1);

        let recorded = recorded.lock().unwrap();
        assert_eq!(
            recorded.events,
            [
                "load heyleydotdev/bedub-sinhala-sanjaya",
                "synthesize a",
                "synthesize b",
                "unload",
                "load heyleydotdev/bedub-sinhala-roshan",
                "synthesize c",
            ],
            "the same Voice loads once; another Voice swaps the session"
        );
        assert_eq!(
            recorded.dirs,
            [
                PathBuf::from("session").join("heyleydotdev/bedub-sinhala-sanjaya"),
                PathBuf::from("session").join("heyleydotdev/bedub-sinhala-roshan"),
            ],
            "load receives the Model's folder under the root"
        );
    }

    #[test]
    fn release_unloads_the_resident_model() {
        let (synthesis, recorded, _gate, _load_gate) = fake_synthesis("release");
        synthesis.submit(0, "a");
        results(&synthesis, 1);

        synthesis.release(0);

        wait_until("the session to unload", || {
            events(&recorded).last().map(String::as_str) == Some("unload")
        });
        assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
    }

    #[test]
    fn release_drops_queued_jobs_before_they_reach_the_runner() {
        let (synthesis, recorded, gate, _load_gate) = fake_synthesis("release-queued");
        gate.pause();
        synthesis.submit(0, "resident");
        gate.wait_entered();
        gate.resume();
        results(&synthesis, 1);

        gate.pause();
        synthesis.submit(0, "running");
        gate.wait_entered();
        synthesis.submit(0, "queued");
        synthesis.release(0);
        gate.resume();

        results(&synthesis, 1);
        wait_until("the session to unload", || {
            events(&recorded).last().map(String::as_str) == Some("unload")
        });

        assert!(
            !events(&recorded)
                .iter()
                .any(|event| event == "synthesize queued"),
            "a released Model's queued job never reaches the runner"
        );
    }

    fn probe_test(unavailable: Option<&'static str>) -> (Synthesis, Arc<Mutex<Vec<Entry>>>) {
        let entries = Arc::new(Mutex::new(Vec::new()));
        let runner = Box::new(Fake {
            recorded: Arc::new(Mutex::new(Recorded::default())),
            gate: Arc::new(Gate::default()),
            load_gate: Arc::new(Gate::default()),
            load_cause: None,
            synth_cause: None,
            unavailable,
        });
        let synthesis =
            tracing::subscriber::with_default(capture_layer(Arc::clone(&entries)), || {
                Synthesis::with_runner(PathBuf::from("probe"), runner)
            });
        (synthesis, entries)
    }

    #[test]
    fn a_startup_probe_failure_is_reported_and_logged_once() {
        let (synthesis, entries) = probe_test(Some("DirectML is not available"));

        assert_eq!(
            synthesis.unavailable_reason().as_deref(),
            Some("DirectML is not available")
        );

        let entries = entries.lock().unwrap();
        assert_eq!(entries.len(), 1, "the startup failure is logged once");
        assert_eq!(entries[0].level, Level::Error);
        assert_eq!(entries[0].source, Source::Synthesis);
        assert_eq!(entries[0].message, "DirectML is not available");
    }

    #[test]
    fn a_usable_device_writes_no_startup_error() {
        let (synthesis, entries) = probe_test(None);

        assert!(synthesis.unavailable_reason().is_none());

        assert!(entries.lock().unwrap().is_empty());
    }

    #[test]
    fn dropping_the_engine_unloads_the_resident_model() {
        let (synthesis, recorded, _gate, _load_gate) = fake_synthesis("drop");
        synthesis.submit(0, "a");
        results(&synthesis, 1);

        drop(synthesis);

        assert_eq!(
            events(&recorded).last().map(String::as_str),
            Some("unload"),
            "dropping the engine releases the session"
        );
    }

    #[test]
    fn a_failure_reports_the_cause_logs_it_and_returns_to_idle() {
        let cases = [
            (Some("the model could not load"), None),
            (None, Some("the model could not synthesize")),
        ];
        for (load_cause, synth_cause) in cases {
            let cause = load_cause.or(synth_cause).unwrap();
            let recorded = Arc::new(Mutex::new(Recorded::default()));
            let runner = Box::new(Fake {
                recorded,
                gate: Arc::new(Gate::default()),
                load_gate: Arc::new(Gate::default()),
                load_cause,
                synth_cause,
                unavailable: None,
            });
            let entries = Arc::new(Mutex::new(Vec::new()));
            let synthesis =
                tracing::subscriber::with_default(capture_layer(Arc::clone(&entries)), || {
                    Synthesis::with_runner(PathBuf::from("failure"), runner)
                });

            synthesis.submit(0, "text");
            let finished = results(&synthesis, 1);

            assert!(
                matches!(&finished[0].outcome, Outcome::Failed(message) if message == cause),
                "the Finished job carries the short cause"
            );
            assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
            assert_eq!(synthesis.snapshots()[0].error.as_deref(), Some(cause));

            let entries = entries.lock().unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].level, Level::Error);
            assert_eq!(entries[0].source, Source::Synthesis);
            assert_eq!(entries[0].message, cause);
            assert_eq!(
                entries[0].model.as_deref(),
                Some("heyleydotdev/bedub-sinhala-sanjaya"),
                "the entry names the Model's repository"
            );
        }
    }

    fn test_voice_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("bedub-synthesis-{label}-{}", project::now_millis()))
    }

    #[test]
    fn test_voice_writes_a_timestamped_wav_under_the_voice_folder() {
        let root = test_voice_root("path");

        let path = write_test_voice(&root, "Sanjaya", b"wav").unwrap();

        assert_eq!(path.parent(), Some(root.join("Sanjaya").as_path()));
        assert_eq!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("wav")
        );
        assert!(
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.parse::<u64>().is_ok()),
            "the file name is a timestamp"
        );
        assert_eq!(fs::read(&path).unwrap(), b"wav");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn repeated_test_voice_writes_keep_distinct_files() {
        let root = test_voice_root("distinct");

        let first = write_test_voice(&root, "Sanjaya", b"one").unwrap();
        let second = write_test_voice(&root, "Sanjaya", b"two").unwrap();

        assert_ne!(first, second, "a same-millisecond write picks a free name");
        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert_eq!(fs::read(&second).unwrap(), b"two");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_test_voice_write_failure_returns_a_user_facing_cause() {
        let root = test_voice_root("failure");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Sanjaya"), b"not a folder").unwrap();

        let cause = write_test_voice(&root, "Sanjaya", b"wav").unwrap_err();

        assert!(
            cause.contains("Test voice"),
            "the cause names the failed action: {cause}"
        );
        let _ = fs::remove_dir_all(root);
    }
}
