//! The open Project's Script and its runtime state: rendered audio, failures and the Render batch.

use std::{path::PathBuf, time::Duration};

use crate::{
    models,
    player::{self, LineAudio},
    project::{Project, Store},
    script::{self, ScriptLine},
    wav,
};

/// The cause a Script line gets when its Model is removed mid-render.
pub(crate) const MODEL_REMOVED_CAUSE: &str = "The Model was removed.";

/// The Model that speaks a Script line, or why Render must skip it.
pub(crate) fn line_target(line: &ScriptLine, downloaded: &[&str]) -> Result<usize, &'static str> {
    voice_target(line.voice.as_deref(), downloaded)
}

/// The Model that speaks `voice`, or why Render must skip it.
pub(crate) fn voice_target(
    voice: Option<&str>,
    downloaded: &[&str],
) -> Result<usize, &'static str> {
    let Some(voice) = voice else {
        return Err("No Voice");
    };
    match models::CATALOGUE
        .iter()
        .position(|model| model.voice.name == voice)
    {
        Some(model) if downloaded.contains(&voice) => Ok(model),
        _ => Err("Voice not downloaded"),
    }
}

/// How a finished Synthesis job ended, handed to the Script's Render batch.
pub(crate) enum RenderOutcome {
    Audio(Vec<u8>),
    Failed(String),
    Cancelled,
}

/// One settled Render line, so the app can log its failure.
pub(crate) struct SettledRender {
    /// The Script position this line belongs to.
    #[allow(dead_code)]
    // Settlement logs only Model and failure; index keeps the result complete.
    pub index: usize,
    /// The catalogue index of the Model that spoke the line, if any.
    pub model: Option<usize>,
    /// Why the line failed, when it did.
    pub failure: Option<String>,
}

/// The stage of an active Render run, for the Editor header.
pub(crate) struct RenderProgress {
    pub kind: RenderKind,
    pub settled: usize,
    pub total: usize,
}

/// One active or last Render run and the Synthesis jobs the worker owns for it.
pub(crate) struct RenderBatch {
    /// The Project the WAVs are written into.
    pub(crate) project_id: String,
    pub(crate) kind: RenderKind,
    /// Every Script line this run covers, in Script order.
    pub(crate) lines: Vec<RenderedLine>,
    /// The job ids still queued or running; empty once the batch has settled.
    pub(crate) jobs: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RenderKind {
    All,
    Line(usize),
}

impl RenderBatch {
    fn active(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Settles the line rendered by `job` to `state` and drops the job from the batch.
    fn settle(&mut self, job: u64, state: RenderedState) {
        self.jobs.retain(|pending| *pending != job);
        if let Some(line) = self.lines.iter_mut().find(|line| line.job == Some(job)) {
            line.state = state;
        }
    }

    fn settled_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.state != RenderedState::Queued)
            .count()
    }
}

pub(crate) struct RenderedLine {
    /// The Script position this line belongs to.
    pub(crate) index: usize,
    /// The job rendering this line; `None` for a skipped line.
    pub(crate) job: Option<u64>,
    /// The catalogue index of the Model that speaks it.
    pub(crate) model: Option<usize>,
    pub(crate) state: RenderedState,
}

#[derive(PartialEq, Eq, Debug)]
pub(crate) enum RenderedState {
    Queued,
    Done,
    Failed(String),
    Cancelled,
}

/// The open Project's Script plus the per-line audio and Render state that follows it.
pub(crate) struct OpenScript {
    project: Project,
    /// The current Script's readable line audio, aligned with its lines.
    rendered_lines: Vec<Option<LineAudio>>,
    /// The last render attempt's failure cause per line, session-only.
    last_render_failures: Vec<Option<String>>,
    /// The active or last Render run.
    render: Option<RenderBatch>,
}

impl OpenScript {
    /// Opens `project` and reads its Script lines' readable WAVs from disk.
    pub(crate) fn open(store: &Store, project: &Project) -> Self {
        let rendered_lines = (0..project.script.len())
            .map(|index| {
                let bytes = store.read_line_audio(&project.id, index)?;
                let analysis = wav::analyse(&bytes, player::WAVEFORM_POINTS)?;
                let path = store.line_audio_path(&project.id, index).ok()?;
                Some(LineAudio {
                    path,
                    duration: analysis.duration,
                    peaks: analysis.peaks,
                })
            })
            .collect();
        Self {
            project: project.clone(),
            rendered_lines,
            last_render_failures: vec![None; project.script.len()],
            render: None,
        }
    }

    /// The open Project, as last saved or refreshed.
    pub(crate) fn project(&self) -> &Project {
        &self.project
    }

    /// The current Script lines, aligned with rendered audio and failures.
    pub(crate) fn script(&self) -> &[ScriptLine] {
        &self.project.script
    }

    /// Replaces the Project metadata with the version just read from the Store.
    pub(crate) fn refresh_project(&mut self, project: &Project) {
        self.project = project.clone();
    }

    /// Writes the Script to the Store and keeps the saved Project.
    pub(crate) fn save(&mut self, store: &Store) -> Result<(), String> {
        let saved = store.save_script(&self.project.id, &self.project.script)?;
        self.project = saved;
        Ok(())
    }

    /// Adds a line at the end and removes any stale WAV at its new position.
    pub(crate) fn add_line(&mut self, store: &Store, line: ScriptLine) -> Result<usize, String> {
        if self.render_active() {
            return Err(RENDER_LOCK_ERROR.to_owned());
        }
        let index = self.project.script.len();
        // A new line never inherits a stale out-of-range WAV.
        store.remove_line_audio(&self.project.id, index)?;
        self.project.script.push(line);
        self.rendered_lines.push(None);
        self.last_render_failures.push(None);
        Ok(index)
    }

    /// Replaces a line, dropping its rendered audio when its text or Voice changed.
    /// Returns whether the audio was invalidated.
    pub(crate) fn update_line(
        &mut self,
        store: &Store,
        index: usize,
        line: ScriptLine,
    ) -> Result<bool, String> {
        if self.render_active() {
            return Err(RENDER_LOCK_ERROR.to_owned());
        }
        let Some(old) = self.project.script.get(index) else {
            return Err("The Script line is no longer there.".to_owned());
        };
        let audio_changed = old.text != line.text || old.voice != line.voice;
        if audio_changed {
            store.remove_line_audio(&self.project.id, index)?;
            self.set_rendered_line(index, None);
        }
        self.set_line_failure(index, None);
        self.project.script[index] = line;
        Ok(audio_changed)
    }

    /// Deletes a line, its audio and its failure, renumbering later lines' WAVs.
    pub(crate) fn delete_line(&mut self, store: &Store, index: usize) -> Result<(), String> {
        if self.render_active() {
            return Err(RENDER_LOCK_ERROR.to_owned());
        }
        if index >= self.project.script.len() {
            return Ok(());
        }
        let old_len = self.project.script.len();
        store.shift_line_audio_after_delete(&self.project.id, index, old_len)?;
        self.project.script.remove(index);
        if index < self.rendered_lines.len() {
            self.rendered_lines.remove(index);
        }
        if index < self.last_render_failures.len() {
            self.last_render_failures.remove(index);
        }
        // Shifted WAVs moved on disk, so later cached paths must follow their slots.
        for (new_index, audio) in self.rendered_lines.iter_mut().enumerate().skip(index) {
            if let Some(audio) = audio {
                audio.path = store.line_audio_path(&self.project.id, new_index)?;
            }
        }
        Ok(())
    }

    /// Replaces the whole Script with imported lines, removing all rendered audio and failures.
    pub(crate) fn replace_script(
        &mut self,
        store: &Store,
        lines: &[ScriptLine],
    ) -> Result<(), String> {
        if self.render_active() {
            return Err(RENDER_LOCK_ERROR.to_owned());
        }
        store.clear_line_audio(&self.project.id)?;
        self.project.script = lines.to_vec();
        self.rendered_lines = vec![None; lines.len()];
        self.last_render_failures = vec![None; lines.len()];
        self.render = None;
        Ok(())
    }

    /// How many Script lines currently have rendered audio.
    pub(crate) fn rendered_count(&self) -> usize {
        self.rendered_lines
            .iter()
            .filter(|line| line.is_some())
            .count()
    }

    /// The rendered audio for `index`, or `None` when it has none or is out of range.
    pub(crate) fn rendered_audio(&self, index: usize) -> Option<&LineAudio> {
        self.rendered_lines.get(index).and_then(Option::as_ref)
    }

    /// Whether `index` has rendered audio.
    pub(crate) fn is_rendered(&self, index: usize) -> bool {
        self.rendered_audio(index).is_some()
    }

    /// The last render attempt's failure cause for `index`, if any.
    pub(crate) fn failure(&self, index: usize) -> Option<&str> {
        self.last_render_failures
            .get(index)
            .and_then(Option::as_deref)
    }

    /// Whether `index`'s last render attempt failed.
    pub(crate) fn is_failed(&self, index: usize) -> bool {
        self.failure(index).is_some()
    }

    /// The rendered audio path and its playback length, cut to the line's timeframe.
    pub(crate) fn playback_clip(&self, index: usize) -> Option<(PathBuf, Duration)> {
        let audio = self.rendered_audio(index)?;
        let line = self.project.script.get(index)?;
        let duration =
            script::timeframe(line).map_or(audio.duration, |slot| audio.duration.min(slot));
        Some((audio.path.clone(), duration))
    }

    /// The rendered lines Export writes, with each timed line's timeframe.
    pub(crate) fn export_lines(&self) -> Vec<(usize, Option<Duration>)> {
        self.rendered_lines
            .iter()
            .enumerate()
            .filter_map(|(index, audio)| {
                audio.as_ref().map(|_| {
                    (
                        index,
                        self.project.script.get(index).and_then(script::timeframe),
                    )
                })
            })
            .collect()
    }

    /// Whether a line's rendered audio overruns its timeframe, including an
    /// unsaved draft timeframe while its Line dialog is open.
    pub(crate) fn overrun(&self, index: usize, draft_timeframe: Option<Option<Duration>>) -> bool {
        let Some(audio) = self.rendered_audio(index) else {
            return false;
        };
        let saved = self.project.script.get(index).and_then(script::timeframe);
        draft_timeframe
            .unwrap_or(saved)
            .is_some_and(|slot| audio.duration > slot)
    }

    /// Whether any Script line targets a downloaded Voice.
    pub(crate) fn any_renderable(&self, downloaded: &[&str]) -> bool {
        self.project
            .script
            .iter()
            .any(|line| line_target(line, downloaded).is_ok())
    }

    /// Whether any renderable Script line lacks rendered audio.
    pub(crate) fn has_missing_render(&self, downloaded: &[&str]) -> bool {
        self.project
            .script
            .iter()
            .enumerate()
            .any(|(index, line)| line_target(line, downloaded).is_ok() && !self.is_rendered(index))
    }

    /// Starts a Render action: every renderable line without audio, or every one
    /// when `force` is set. `submit` hands each line's Model and text to Synthesis.
    pub(crate) fn start_render(
        &mut self,
        force: bool,
        downloaded: &[&str],
        mut submit: impl FnMut(usize, &str) -> u64,
    ) -> bool {
        if self.render_active() {
            return false;
        }
        let targets: Vec<(usize, String, usize)> = self
            .project
            .script
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                let model = line_target(line, downloaded).ok()?;
                (force || !self.is_rendered(index)).then(|| (index, line.text.clone(), model))
            })
            .collect();
        if targets.is_empty() {
            return false;
        }
        for &(index, _, _) in &targets {
            self.set_line_failure(index, None);
        }
        let mut render = RenderBatch {
            project_id: self.project.id.clone(),
            kind: RenderKind::All,
            lines: Vec::with_capacity(targets.len()),
            jobs: Vec::new(),
        };
        for (index, text, model) in targets {
            let job = submit(model, &text);
            render.jobs.push(job);
            render.lines.push(RenderedLine {
                index,
                job: Some(job),
                model: Some(model),
                state: RenderedState::Queued,
            });
        }
        self.render = Some(render);
        true
    }

    /// Starts a Render line for one Script line. `submit` hands its Model and text to Synthesis.
    pub(crate) fn start_render_line(
        &mut self,
        index: usize,
        downloaded: &[&str],
        mut submit: impl FnMut(usize, &str) -> u64,
    ) -> bool {
        if self.render_active() {
            return false;
        }
        let Some((model, text)) = self.project.script.get(index).and_then(|line| {
            let model = line_target(line, downloaded).ok()?;
            Some((model, line.text.clone()))
        }) else {
            return false;
        };
        self.set_line_failure(index, None);
        let job = submit(model, &text);
        self.render = Some(RenderBatch {
            project_id: self.project.id.clone(),
            kind: RenderKind::Line(index),
            lines: vec![RenderedLine {
                index,
                job: Some(job),
                model: Some(model),
                state: RenderedState::Queued,
            }],
            jobs: vec![job],
        });
        true
    }

    /// Whether a Render run has queued or running jobs.
    pub(crate) fn render_active(&self) -> bool {
        self.render.as_ref().is_some_and(RenderBatch::active)
    }

    /// Whether the active Render run renders only `index`.
    pub(crate) fn is_single_line_render(&self, index: usize) -> bool {
        self.render
            .as_ref()
            .is_some_and(|render| render.active() && render.kind == RenderKind::Line(index))
    }

    /// The pending job rendering `index`, if any.
    pub(crate) fn queued_job(&self, index: usize) -> Option<u64> {
        let render = self.render.as_ref().filter(|render| render.active())?;
        render
            .lines
            .iter()
            .find(|line| line.index == index && line.state == RenderedState::Queued)?
            .job
    }

    /// The active Render run's kind and settled count, or `None` when idle.
    pub(crate) fn render_progress(&self) -> Option<RenderProgress> {
        let render = self.render.as_ref().filter(|render| render.active())?;
        Some(RenderProgress {
            kind: render.kind,
            settled: render.settled_count(),
            total: render.lines.len(),
        })
    }

    /// Whether `job` belongs to this Render batch's still-pending jobs.
    pub(crate) fn is_render_job(&self, job: u64) -> bool {
        self.render
            .as_ref()
            .is_some_and(|render| render.jobs.contains(&job))
    }

    /// Writes a finished Render line's WAV and settles it, or records why it failed.
    pub(crate) fn finish_render(
        &mut self,
        store: &Store,
        job: u64,
        outcome: RenderOutcome,
    ) -> Option<SettledRender> {
        let (index, model, project_id) = self.render.as_ref().and_then(|render| {
            if !render.jobs.contains(&job) {
                return None;
            }
            let line = render.lines.iter().find(|line| line.job == Some(job))?;
            Some((line.index, line.model, render.project_id.clone()))
        })?;
        let mut failure = None;
        let state = match outcome {
            RenderOutcome::Audio(bytes) => match wav::analyse(&bytes, player::WAVEFORM_POINTS) {
                None => {
                    let cause = "The generated audio could not be read.".to_owned();
                    failure = Some(cause.clone());
                    RenderedState::Failed(cause)
                }
                Some(analysis) => match store.write_line_audio(&project_id, index, &bytes) {
                    Ok(()) => match store.line_audio_path(&project_id, index) {
                        Ok(path) => {
                            self.set_rendered_line(
                                index,
                                Some(LineAudio {
                                    path,
                                    duration: analysis.duration,
                                    peaks: analysis.peaks,
                                }),
                            );
                            RenderedState::Done
                        }
                        Err(cause) => {
                            failure = Some(cause.clone());
                            RenderedState::Failed(cause)
                        }
                    },
                    Err(cause) => {
                        failure = Some(cause.clone());
                        RenderedState::Failed(cause)
                    }
                },
            },
            RenderOutcome::Failed(cause) => {
                failure = Some(cause.clone());
                RenderedState::Failed(cause)
            }
            RenderOutcome::Cancelled => RenderedState::Cancelled,
        };
        self.set_line_failure(index, failure.clone());
        if let Some(render) = self.render.as_mut() {
            render.settle(job, state);
        }
        Some(SettledRender {
            index,
            model,
            failure,
        })
    }

    /// Settles queued lines for `model` as failed when the Model is removed, returning
    /// their indices so the app can log each cause.
    pub(crate) fn drop_model(&mut self, model: usize) -> Vec<usize> {
        let mut failed = Vec::new();
        if let Some(render) = self.render.as_mut() {
            let jobs: Vec<(u64, usize)> = render
                .lines
                .iter()
                .filter(|line| line.model == Some(model) && line.state == RenderedState::Queued)
                .filter_map(|line| line.job.map(|job| (job, line.index)))
                .collect();
            for (job, index) in jobs {
                render.settle(job, RenderedState::Failed(MODEL_REMOVED_CAUSE.to_owned()));
                failed.push(index);
            }
        }
        for &index in &failed {
            self.set_line_failure(index, Some(MODEL_REMOVED_CAUSE.to_owned()));
        }
        failed
    }

    /// Cancels the active batch's pending jobs, settling their lines as cancelled;
    /// returns the job ids Synthesis must stop.
    pub(crate) fn cancel_render(&mut self) -> Vec<u64> {
        let Some(render) = self.render.as_mut() else {
            return Vec::new();
        };
        if render.jobs.is_empty() {
            return Vec::new();
        }
        let jobs = std::mem::take(&mut render.jobs);
        for &job in &jobs {
            render.settle(job, RenderedState::Cancelled);
        }
        jobs
    }

    /// Drops the batch and returns its jobs so the app can stop them.
    pub(crate) fn clear_render(&mut self) -> Vec<u64> {
        self.render
            .take()
            .map(|render| render.jobs)
            .unwrap_or_default()
    }

    fn set_rendered_line(&mut self, index: usize, audio: Option<LineAudio>) {
        if self.rendered_lines.len() <= index {
            self.rendered_lines.resize_with(index + 1, || None);
        }
        self.rendered_lines[index] = audio;
    }

    fn set_line_failure(&mut self, index: usize, failure: Option<String>) {
        if self.last_render_failures.len() <= index {
            self.last_render_failures.resize(index + 1, None);
        }
        self.last_render_failures[index] = failure;
    }
}

const RENDER_LOCK_ERROR: &str = "Wait for the render to finish before editing.";

#[cfg(test)]
impl OpenScript {
    /// Replaces the runtime state so window tests can inject a batch.
    pub(crate) fn test_set_state(
        &mut self,
        rendered: Vec<Option<LineAudio>>,
        failures: Vec<Option<String>>,
        render: Option<RenderBatch>,
    ) {
        self.rendered_lines = rendered;
        self.last_render_failures = failures;
        self.render = render;
    }

    /// The injected Render batch, for window tests.
    pub(crate) fn test_render(&self) -> Option<&RenderBatch> {
        self.render.as_ref()
    }

    /// The rendered audio state, for window tests.
    pub(crate) fn test_rendered(&self) -> &[Option<LineAudio>] {
        &self.rendered_lines
    }

    /// The open Project for test mutation.
    pub(crate) fn test_project_mut(&mut self) -> &mut Project {
        &mut self.project
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use super::*;

    fn temp_store(label: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "bedub-open-script-{label}-{}",
            crate::project::now_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        (Store::at(dir.clone()), dir)
    }

    fn line(text: &str, start_ms: u64, end_ms: u64, voice: Option<&str>) -> ScriptLine {
        ScriptLine {
            text: text.to_owned(),
            start_ms: Some(start_ms),
            end_ms: Some(end_ms),
            voice: voice.map(str::to_owned),
        }
    }

    fn voice() -> &'static str {
        models::CATALOGUE[0].voice.name
    }

    fn wav_samples(samples: &[f32]) -> Vec<u8> {
        let mut bytes = Vec::new();
        wav::write_wav(&mut bytes, samples, 24_000).unwrap();
        bytes
    }

    fn project_with_script(
        store: &Store,
        dir: &Path,
        label: &str,
        lines: &[ScriptLine],
    ) -> Project {
        let project = store.create(label, dir).unwrap();
        store.save_script(&project.id, lines).unwrap()
    }

    #[test]
    fn adding_a_line_removes_a_stale_wav_at_its_position() {
        let (store, dir) = temp_store("add-stale");
        let project = project_with_script(&store, &dir, "Project", &[]);
        store
            .write_line_audio(&project.id, 0, &wav_samples(&[0.2; 24_000]))
            .unwrap();
        let mut open = OpenScript::open(&store, &project);

        let index = open
            .add_line(&store, line("Hello", 0, 2_000, Some(voice())))
            .unwrap();

        assert_eq!(index, 0);
        assert_eq!(open.script().len(), 1);
        assert!(store.read_line_audio(&project.id, 0).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_text_or_voice_edit_removes_audio_and_a_time_edit_keeps_it() {
        let (store, dir) = temp_store("update-audio");
        let lines = [
            line("One", 0, 2_000, Some(voice())),
            line("Two", 2_000, 4_000, Some(voice())),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        for index in 0..2 {
            store
                .write_line_audio(&project.id, index, &wav_samples(&[0.2; 24_000]))
                .unwrap();
        }
        let mut open = OpenScript::open(&store, &project);
        assert_eq!(open.rendered_count(), 2);

        let audio_changed = open
            .update_line(&store, 0, line("One", 500, 2_500, Some(voice())))
            .unwrap();
        assert!(!audio_changed, "changing times keeps rendered audio");
        assert!(open.is_rendered(0));
        assert!(store.line_audio_path(&project.id, 0).unwrap().exists());

        let audio_changed = open
            .update_line(&store, 0, line("One!", 500, 2_500, Some(voice())))
            .unwrap();
        assert!(audio_changed, "changing text unrenders the line");
        assert!(!open.is_rendered(0));
        assert!(!store.line_audio_path(&project.id, 0).unwrap().exists());
        assert!(open.is_rendered(1), "the other line keeps its audio");

        let audio_changed = open
            .update_line(&store, 1, line("Two", 2_000, 4_000, Some("Roshan")))
            .unwrap();
        assert!(audio_changed, "changing Voice unrenders the line");
        assert!(!open.is_rendered(1));
        assert!(!store.line_audio_path(&project.id, 1).unwrap().exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn replacing_the_script_drops_every_rendered_wav_and_failure() {
        let (store, dir) = temp_store("replace-script");
        let lines = [
            line("One", 0, 1_000, Some(voice())),
            line("Two", 1_000, 2_000, Some(voice())),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        store
            .write_line_audio(&project.id, 0, &wav_samples(&[0.2; 2_400]))
            .unwrap();
        let mut open = OpenScript::open(&store, &project);
        open.set_line_failure(0, Some("Old failure".to_owned()));

        let imported = [line("New", 5_000, 7_000, None)];
        open.replace_script(&store, &imported).unwrap();

        assert_eq!(open.script(), imported.as_slice());
        assert_eq!(open.rendered_count(), 0);
        assert_eq!(open.failure(0), None);
        assert!(!store.line_audio_path(&project.id, 0).unwrap().exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn deleting_a_line_removes_its_audio_and_shifts_later_audio() {
        let (store, dir) = temp_store("delete-shift");
        let lines = [
            line("One", 0, 1_000, Some(voice())),
            line("Two", 1_000, 2_000, Some(voice())),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let first = wav_samples(&[0.2; 4_800]);
        let second = wav_samples(&[0.4; 4_800]);
        store.write_line_audio(&project.id, 0, &first).unwrap();
        store.write_line_audio(&project.id, 1, &second).unwrap();
        let mut open = OpenScript::open(&store, &project);

        open.delete_line(&store, 0).unwrap();

        assert_eq!(open.script().len(), 1);
        assert_eq!(open.script()[0].text, "Two");
        assert_eq!(open.rendered_count(), 1);
        assert_eq!(
            store.read_line_audio(&project.id, 0).unwrap(),
            second,
            "the later line's audio moves down a slot"
        );
        assert!(!store.line_audio_path(&project.id, 1).unwrap().exists());
        let (path, _) = open
            .playback_clip(0)
            .expect("the shifted line still has a playable clip");
        assert_eq!(
            path,
            store.line_audio_path(&project.id, 0).unwrap(),
            "the cached path follows the shifted WAV"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_active_render_locks_script_edits_without_changing_state() {
        let (store, dir) = temp_store("render-lock");
        let lines = [
            line("One", 0, 1_000, Some(voice())),
            line("Two", 1_000, 2_000, Some(voice())),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let audio = wav_samples(&[0.2; 2_400]);
        store.write_line_audio(&project.id, 0, &audio).unwrap();
        let mut open = OpenScript::open(&store, &project);
        assert!(open.start_render_line(1, &[voice()], |_, _| 11));

        assert_eq!(
            open.add_line(&store, line("Three", 2_000, 3_000, Some(voice()))),
            Err(RENDER_LOCK_ERROR.to_owned())
        );
        assert_eq!(
            open.update_line(&store, 0, line("Changed", 0, 1_000, Some(voice()))),
            Err(RENDER_LOCK_ERROR.to_owned())
        );
        assert_eq!(
            open.delete_line(&store, 0),
            Err(RENDER_LOCK_ERROR.to_owned())
        );
        assert_eq!(
            open.replace_script(&store, &lines),
            Err(RENDER_LOCK_ERROR.to_owned())
        );

        assert_eq!(open.script(), lines.as_slice());
        assert_eq!(open.rendered_count(), 1);
        assert!(open.is_rendered(0));
        assert_eq!(open.queued_job(1), Some(11));
        assert_eq!(store.read_line_audio(&project.id, 0).unwrap(), audio);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn render_targets_skip_unvoiced_and_rendered_lines_unless_forced() {
        let (store, dir) = temp_store("targets");
        let lines = [
            line("Rendered", 0, 1_000, Some(voice())),
            line("Missing", 1_000, 2_000, Some(voice())),
            line("No voice", 2_000, 3_000, None),
            line("Unknown", 3_000, 4_000, Some("Unknown")),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        store
            .write_line_audio(&project.id, 0, &wav_samples(&[0.2; 2_400]))
            .unwrap();
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];

        let mut submitted = Vec::new();
        assert!(open.start_render(false, &downloaded, |model, text| {
            submitted.push((model, text.to_owned()));
            1
        }));
        assert_eq!(submitted, [(0, "Missing".to_owned())]);
        assert_eq!(open.queued_job(1), Some(1));
        assert!(open.render_progress().is_some());
        let jobs = open.cancel_render();
        assert_eq!(jobs, [1]);
        assert!(!open.render_active());

        let mut submitted = Vec::new();
        assert!(open.start_render(true, &downloaded, |model, text| {
            submitted.push((model, text.to_owned()));
            2
        }));
        assert_eq!(
            submitted,
            [(0, "Rendered".to_owned()), (0, "Missing".to_owned())]
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_finished_render_writes_audio_and_settles_the_batch() {
        let (store, dir) = temp_store("finish");
        let lines = [line("Hello", 0, 2_000, Some(voice()))];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];

        assert!(open.start_render_line(0, &downloaded, |_, _| 7));
        let settled = open
            .finish_render(&store, 7, RenderOutcome::Audio(wav_samples(&[0.2; 24_000])))
            .expect("the pending job settles");

        assert_eq!(settled.index, 0);
        assert_eq!(settled.model, Some(0));
        assert_eq!(settled.failure, None);
        assert!(open.is_rendered(0));
        assert!(store.line_audio_path(&project.id, 0).unwrap().exists());
        let render = open.test_render().expect("the settled batch stays");
        assert!(render.jobs.is_empty());
        assert_eq!(render.lines[0].state, RenderedState::Done);
        assert!(open.render_progress().is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unreadable_finished_audio_fails_without_writing_a_wav() {
        let (store, dir) = temp_store("finish-unreadable");
        let lines = [line("Hello", 0, 2_000, Some(voice()))];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];
        assert!(open.start_render_line(0, &downloaded, |_, _| 12));

        let settled = open
            .finish_render(&store, 12, RenderOutcome::Audio(vec![0, 1, 2]))
            .expect("the pending job settles");

        assert_eq!(
            settled.failure.as_deref(),
            Some("The generated audio could not be read.")
        );
        assert_eq!(
            open.failure(0),
            Some("The generated audio could not be read.")
        );
        assert!(!open.is_rendered(0));
        assert!(store.read_line_audio(&project.id, 0).is_none());
        assert!(!store.line_audio_path(&project.id, 0).unwrap().exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_render_records_its_cause_without_rendering_the_line() {
        let (store, dir) = temp_store("finish-failed");
        let lines = [line("Hello", 0, 2_000, Some(voice()))];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];
        assert!(open.start_render_line(0, &downloaded, |_, _| 8));

        let settled = open
            .finish_render(
                &store,
                8,
                RenderOutcome::Failed("Synthesis failed".to_owned()),
            )
            .expect("the pending job settles");

        assert_eq!(settled.failure.as_deref(), Some("Synthesis failed"));
        assert_eq!(open.failure(0), Some("Synthesis failed"));
        assert!(!open.is_rendered(0));
        assert_eq!(
            open.test_render().unwrap().lines[0].state,
            RenderedState::Failed("Synthesis failed".to_owned())
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cancelled_render_settles_lines_and_ignores_a_late_result() {
        let (store, dir) = temp_store("cancel");
        let lines = [
            line("One", 0, 2_000, Some(voice())),
            line("Two", 2_000, 4_000, Some(voice())),
        ];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];
        let mut next = 9;
        assert!(open.start_render(false, &downloaded, |_, _| {
            let job = next;
            next += 1;
            job
        }));

        let jobs = open.cancel_render();

        assert_eq!(jobs, [9, 10]);
        assert!(!open.render_active());
        let render = open.test_render().expect("the batch stays");
        assert!(render.jobs.is_empty());
        assert!(render
            .lines
            .iter()
            .all(|line| line.state == RenderedState::Cancelled));
        assert!(open
            .finish_render(&store, 9, RenderOutcome::Cancelled)
            .is_none());
        assert!(!open.is_rendered(0));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dropping_a_model_fails_its_queued_lines() {
        let (store, dir) = temp_store("drop-model");
        let lines = [line("Hello", 0, 2_000, Some(voice()))];
        let project = project_with_script(&store, &dir, "Project", &lines);
        let mut open = OpenScript::open(&store, &project);
        let downloaded = [voice()];
        assert!(open.start_render_line(0, &downloaded, |_, _| 10));

        let failed = open.drop_model(0);

        assert_eq!(failed, [0]);
        assert_eq!(open.failure(0), Some(MODEL_REMOVED_CAUSE));
        assert!(open.test_render().unwrap().jobs.is_empty());
        assert_eq!(
            open.test_render().unwrap().lines[0].state,
            RenderedState::Failed(MODEL_REMOVED_CAUSE.to_owned())
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_overrun_follows_the_saved_or_draft_timeframe() {
        let (store, dir) = temp_store("overrun");
        let lines = [line("Hello", 0, 1_000, Some(voice()))];
        let project = project_with_script(&store, &dir, "Project", &lines);
        store
            .write_line_audio(&project.id, 0, &wav_samples(&[0.2; 48_000]))
            .unwrap();
        let open = OpenScript::open(&store, &project);

        assert!(
            open.overrun(0, None),
            "two seconds overruns a one-second line"
        );
        assert!(
            !open.overrun(0, Some(Some(Duration::from_secs(3)))),
            "a longer draft timeframe fits the audio"
        );
        assert!(
            !open.overrun(0, Some(None)),
            "an untimed draft timeframe has no overrun"
        );
        let _ = fs::remove_dir_all(dir);
    }
}
