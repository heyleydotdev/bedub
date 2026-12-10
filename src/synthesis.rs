//! Runs Synthesis on one background worker thread, one job at a time.
//!
//! The real ONNX runner arrives in #109; this module owns the queue and the resident
//! session around the `Runner` seam. The UI thread only submits, cancels and polls.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};

use crate::{
    logging::{Entry, Level, Source},
    models::{self, Model},
    project,
};

/// The real ONNX runner implements this in `onnx.rs`; tests supply fakes.
pub trait Runner: Send {
    /// Loads `model`'s files from `dir`, replacing any resident session.
    fn load(&mut self, model: &'static Model, dir: &Path) -> Result<(), String>;
    /// Synthesises `text` with the resident session; returns WAV bytes.
    fn synthesize(&mut self, text: &str) -> Result<Vec<u8>, String>;
    /// Releases the resident session.
    fn unload(&mut self);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum JobState {
    #[default]
    Idle,
    Queued,
    Running,
}

/// What the UI renders for one Model's Synthesis.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub state: JobState,
    pub error: Option<String>,
}

/// A finished job; `model` indexes the Model catalogue.
#[allow(dead_code)] // #100's Test voice UI reads the result.
pub struct Finished {
    pub model: usize,
    pub result: Result<Vec<u8>, String>,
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
    snapshots: Vec<Snapshot>,
    finished: VecDeque<Finished>,
    /// Models whose session must be unloaded before the next job.
    releases: Vec<usize>,
    running: Option<usize>,
    shutdown: bool,
}

struct Job {
    model: usize,
    text: String,
}

type LogSink = Box<dyn Fn(Entry) + Send>;

impl Synthesis {
    /// Spawns the worker; the runner stays on that thread for its whole life.
    fn spawn(root: PathBuf, mut runner: Box<dyn Runner>, log: LogSink) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                jobs: VecDeque::new(),
                snapshots: vec![Snapshot::default(); models::CATALOGUE.len()],
                finished: VecDeque::new(),
                releases: Vec::new(),
                running: None,
                shutdown: false,
            }),
            ready: Condvar::new(),
        });
        let handle = {
            let shared = Arc::clone(&shared);
            thread::spawn(move || work(&shared, runner.as_mut(), &root, &log))
        };
        Self {
            shared,
            handle: Some(handle),
        }
    }

    /// The app's engine: Models under app data, the real ONNX runner and the production Log.
    pub fn load() -> Self {
        Self::spawn(
            project::app_data_dir().join("models"),
            Box::new(crate::onnx::OrtRunner::new()),
            Box::new(Entry::write),
        )
    }

    #[cfg(test)]
    pub fn with_runner(root: PathBuf, runner: Box<dyn Runner>) -> Self {
        Self::spawn(root, runner, Box::new(Entry::write))
    }

    /// Like `with_runner`, but the failure Log entry goes to `log` instead of the real Log.
    #[cfg(test)]
    pub fn with_runner_and_log(
        root: PathBuf,
        runner: Box<dyn Runner>,
        log: impl Fn(Entry) + Send + 'static,
    ) -> Self {
        Self::spawn(root, runner, Box::new(log))
    }

    /// Queues `text` for `model`; the job runs when every earlier job has finished.
    #[allow(dead_code)] // #100's Test voice UI submits jobs.
    pub fn submit(&self, model: usize, text: impl Into<String>) {
        let Some(snapshot) = self.model_index(model) else {
            return;
        };
        let mut state = lock(&self.shared);
        state.snapshots[snapshot].error = None;
        state.jobs.push_back(Job {
            model: snapshot,
            text: text.into(),
        });
        state.settle(snapshot);
        self.shared.ready.notify_one();
    }

    /// Drops `model`'s queued jobs; a running job always finishes.
    #[allow(dead_code)] // #100's Test voice UI cancels jobs.
    pub fn cancel(&self, model: usize) {
        let Some(snapshot) = self.model_index(model) else {
            return;
        };
        let mut state = lock(&self.shared);
        state.jobs.retain(|job| job.model != snapshot);
        state.settle(snapshot);
    }

    /// Unloads `model`'s session once the worker is free, for example after its files go.
    pub fn release(&self, model: usize) {
        let Some(snapshot) = self.model_index(model) else {
            return;
        };
        let mut state = lock(&self.shared);
        state.releases.push(snapshot);
        self.shared.ready.notify_one();
    }

    /// One snapshot per catalogue Model, in catalogue order.
    #[allow(dead_code)] // #100's Test voice UI reads job state.
    pub fn snapshots(&self) -> Vec<Snapshot> {
        lock(&self.shared).snapshots.clone()
    }

    /// The oldest finished job, if any.
    #[allow(dead_code)] // #100's Test voice UI collects finished jobs.
    pub fn take_finished(&self) -> Option<Finished> {
        lock(&self.shared).finished.pop_front()
    }

    fn model_index(&self, model: usize) -> Option<usize> {
        (model < models::CATALOGUE.len()).then_some(model)
    }
}

impl Drop for Synthesis {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.shared);
            state.shutdown = true;
            self.shared.ready.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl State {
    /// Derives a Model's state from what is queued and running.
    fn settle(&mut self, model: usize) {
        self.snapshots[model].state = if self.running == Some(model) {
            JobState::Running
        } else if self.jobs.iter().any(|job| job.model == model) {
            JobState::Queued
        } else {
            JobState::Idle
        };
    }
}

fn work(shared: &Shared, runner: &mut dyn Runner, root: &Path, log: &LogSink) {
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
                state.running = Some(job.model);
                state.settle(job.model);
                break Some(job);
            }
            state = shared
                .ready
                .wait(state)
                .unwrap_or_else(|error| error.into_inner());
        };
        drop(state);

        let Some(job) = job else {
            // Shutting down: release the session before the thread ends.
            if resident.take().is_some() {
                runner.unload();
            }
            return;
        };

        let result = run_job(runner, &mut resident, root, &job);
        if let Err(cause) = &result {
            log(Entry::new(Level::Error, Source::Synthesis, cause.clone())
                .model(models::CATALOGUE[job.model].repo));
        }

        let mut state = lock(shared);
        state.running = None;
        state.snapshots[job.model].error = result.as_ref().err().cloned();
        state.settle(job.model);
        state.finished.push_back(Finished {
            model: job.model,
            result,
        });
    }
}

/// Reuses the resident session when it is the same Model, otherwise swaps it out.
fn run_job(
    runner: &mut dyn Runner,
    resident: &mut Option<usize>,
    root: &Path,
    job: &Job,
) -> Result<Vec<u8>, String> {
    if *resident != Some(job.model) {
        if resident.take().is_some() {
            runner.unload();
        }
        let model = &models::CATALOGUE[job.model];
        runner.load(model, &root.join(model.repo))?;
        *resident = Some(job.model);
    }
    runner.synthesize(&job.text)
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
    use std::{
        sync::{Arc, Condvar, Mutex},
        thread,
        time::Duration,
    };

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
        load_cause: Option<&'static str>,
        synth_cause: Option<&'static str>,
    }

    impl Runner for Fake {
        fn load(&mut self, model: &'static Model, dir: &Path) -> Result<(), String> {
            let mut recorded = self.recorded.lock().unwrap();
            recorded.events.push(format!("load {}", model.repo));
            recorded.dirs.push(dir.to_owned());
            self.load_cause
                .map_or(Ok(()), |cause| Err(cause.to_owned()))
        }

        fn synthesize(&mut self, text: &str) -> Result<Vec<u8>, String> {
            self.recorded
                .lock()
                .unwrap()
                .events
                .push(format!("synthesize {text}"));
            self.gate.enter();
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
    }

    fn fake_synthesis(label: &str) -> (Synthesis, Arc<Mutex<Recorded>>, Arc<Gate>) {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let gate = Arc::new(Gate::default());
        let runner = Box::new(Fake {
            recorded: Arc::clone(&recorded),
            gate: Arc::clone(&gate),
            load_cause: None,
            synth_cause: None,
        });
        let synthesis = Synthesis::with_runner(PathBuf::from(label), runner);
        (synthesis, recorded, gate)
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
    fn jobs_run_in_submission_order_on_one_thread() {
        let (synthesis, recorded, _gate) = fake_synthesis("order");
        synthesis.submit(0, "one");
        synthesis.submit(0, "two");
        synthesis.submit(1, "three");

        let finished = results(&synthesis, 3);

        let results: Vec<_> = finished
            .iter()
            .map(|finished| (finished.model, finished.result.clone().unwrap()))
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
                "load dialoglk/SinhalaVITS-TTS-M1",
                "synthesize one",
                "synthesize two",
                "unload",
                "load dialoglk/SinhalaVITS-TTS-M2",
                "synthesize three",
            ]
        );
    }

    #[test]
    fn cancelling_a_queued_job_before_it_starts_never_reaches_the_runner() {
        let (synthesis, recorded, gate) = fake_synthesis("cancel-queued");
        gate.pause();
        synthesis.submit(0, "running");
        gate.wait_entered();
        synthesis.submit(1, "queued");
        synthesis.cancel(1);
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
    fn cancelling_a_running_job_lets_it_finish_and_drops_the_next_for_that_model() {
        let (synthesis, recorded, gate) = fake_synthesis("cancel-running");
        gate.pause();
        synthesis.submit(0, "running");
        gate.wait_entered();
        synthesis.submit(0, "next");
        synthesis.cancel(0);
        gate.resume();

        let finished = results(&synthesis, 1);

        assert_eq!(finished.len(), 1, "only the running job reports");
        assert_eq!(
            finished[0].result.as_deref().unwrap(),
            b"running".as_slice()
        );
        assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
        assert_eq!(
            events(&recorded),
            ["load dialoglk/SinhalaVITS-TTS-M1", "synthesize running",]
        );
    }

    #[test]
    fn a_resident_model_is_reused_and_another_unloads_it_first() {
        let (synthesis, recorded, _gate) = fake_synthesis("session");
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
                "load dialoglk/SinhalaVITS-TTS-M1",
                "synthesize a",
                "synthesize b",
                "unload",
                "load dialoglk/SinhalaVITS-TTS-M2",
                "synthesize c",
            ],
            "the same Voice loads once; another Voice swaps the session"
        );
        assert_eq!(
            recorded.dirs,
            [
                PathBuf::from("session").join("dialoglk/SinhalaVITS-TTS-M1"),
                PathBuf::from("session").join("dialoglk/SinhalaVITS-TTS-M2"),
            ],
            "load receives the Model's folder under the root"
        );
    }

    #[test]
    fn release_unloads_the_resident_model() {
        let (synthesis, recorded, _gate) = fake_synthesis("release");
        synthesis.submit(0, "a");
        results(&synthesis, 1);

        synthesis.release(0);

        wait_until("the session to unload", || {
            events(&recorded).last().map(String::as_str) == Some("unload")
        });
        assert_eq!(synthesis.snapshots()[0].state, JobState::Idle);
    }

    #[test]
    fn dropping_the_engine_unloads_the_resident_model() {
        let (synthesis, recorded, _gate) = fake_synthesis("drop");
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
                load_cause,
                synth_cause,
            });
            let entries = Arc::new(Mutex::new(Vec::new()));
            let log = Arc::clone(&entries);
            let synthesis =
                Synthesis::with_runner_and_log(PathBuf::from("failure"), runner, move |entry| {
                    log.lock().unwrap().push(entry)
                });

            synthesis.submit(0, "text");
            let finished = results(&synthesis, 1);

            assert_eq!(
                finished[0].result.as_ref().err().map(String::as_str),
                Some(cause),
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
                Some("dialoglk/SinhalaVITS-TTS-M1"),
                "the entry names the Model's repository"
            );
        }
    }
}
