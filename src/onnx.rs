//! The real Synthesis runner: one DirectML session for a downloaded Model at a time.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use ort::{
    environment::Environment,
    ep,
    session::{builder::SessionBuilder, RunOptions, Session},
    value::Tensor,
};

use crate::{
    model_config::ModelConfig,
    models::Model,
    synthesis::{CancelToken, Runner},
};

/// A tiny identity graph that proves DirectML can create a session.
const PROBE_GRAPH: &[u8] = include_bytes!("../tests/fixtures/synthesis/probe.onnx");
/// The graph suffix a Model's catalogue entry carries.
const GRAPH_SUFFIX: &str = ".onnx";
/// The config suffix a Model's catalogue entry carries.
const CONFIG_SUFFIX: &str = "_config.json";
/// Decoder frames of z noise per text token; the graph slices what it needs.
const Z_NOISE_FRAMES_PER_TOKEN: usize = 32;
/// A floor that covers short texts; the shared sentence needs about 241 frames.
const Z_NOISE_MIN_FRAMES: usize = 1024;
/// The z noise channel count the graph expects.
const Z_NOISE_CHANNELS: usize = 192;
/// The duration predictor noise channel count the graph expects.
const SDP_NOISE_CHANNELS: usize = 2;

/// The real runner: one resident DirectML session, created on the Synthesis worker.
pub struct OrtRunner {
    session: Option<Loaded>,
}

struct Loaded {
    session: Session,
    config: ModelConfig,
}

/// Deterministic normal noise, seeded from the text so a request is reproducible.
struct Noise(u64);

impl Noise {
    fn seeded(text: &str) -> Self {
        // FNV-1a; xorshift never leaves zero, so force a bit.
        let seed = text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A uniform draw in the open interval `(0, 1)`.
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Box-Muller, because the model was trained on standard normal noise.
    fn gaussian(&mut self) -> f32 {
        let first = self.unit().max(f64::MIN_POSITIVE);
        let second = self.unit();
        ((-2.0 * first.ln()).sqrt() * (std::f64::consts::TAU * second).cos()) as f32
    }
}

impl OrtRunner {
    /// A runner with no session; the worker probes DirectML when it starts.
    pub fn new() -> Self {
        Self { session: None }
    }
}

impl Runner for OrtRunner {
    fn load(
        &mut self,
        model: &'static Model,
        dir: &Path,
        cancel: &CancelToken,
    ) -> Result<(), String> {
        let (graph, config) = resolve(model, dir)?;
        probe().clone()?;
        // A Voice switch drops the old session before the new one can fail.
        self.unload();
        let config = ModelConfig::from_json(&config)?;
        let session = load_session(&graph, cancel)?;
        self.session = Some(Loaded { session, config });
        Ok(())
    }

    fn synthesize(&mut self, text: &str, cancel: &CancelToken) -> Result<Vec<u8>, String> {
        let Some(loaded) = self.session.as_mut() else {
            return Err("Synthesis failed: no model is loaded".to_owned());
        };
        // Encoding owns the text handling, so a bad character keeps its own cause.
        let tokens = loaded.config.encode(text)?;
        let sample_rate = loaded.config.sample_rate();
        let noise_scale = loaded.config.inference_noise_scale();
        let noise_scale_dp = loaded.config.inference_noise_scale_dp();
        let length_scale = loaded.config.length_scale();

        let text_len = tokens.len();
        // shortcut: The buffer is sized from token count, not predicted duration; a long
        // line or length_scale > 1 can overrun it. Upgrade when the graph returns frames.
        let z_frames = text_len
            .saturating_mul(Z_NOISE_FRAMES_PER_TOKEN)
            .max(Z_NOISE_MIN_FRAMES);
        let mut noise = Noise::seeded(text);
        let sdp_noise: Vec<f32> = (0..SDP_NOISE_CHANNELS * text_len)
            .map(|_| noise.gaussian())
            .collect();
        let z_noise: Vec<f32> = (0..Z_NOISE_CHANNELS * z_frames)
            .map(|_| noise.gaussian())
            .collect();
        let ids: Vec<i64> = tokens.into_iter().map(i64::from).collect();

        let run_options = Arc::new(RunOptions::new().map_err(synthesis_failure)?);
        {
            let options = Arc::clone(&run_options);
            cancel.install_interrupt(move || {
                let _ = options.terminate();
            });
        }
        if cancel.is_cancelled() {
            return Err("Synthesis cancelled".to_owned());
        }

        let outputs = loaded
            .session
            .run_with_options(
                ort::inputs![
                    "x" => Tensor::from_array(([1usize, text_len], ids)).map_err(synthesis_failure)?,
                    "x_lengths" => Tensor::from_array(([1usize], vec![text_len as i64])).map_err(synthesis_failure)?,
                    "sdp_noise" => Tensor::from_array(([1usize, SDP_NOISE_CHANNELS, text_len], sdp_noise)).map_err(synthesis_failure)?,
                    "z_noise" => Tensor::from_array(([1usize, Z_NOISE_CHANNELS, z_frames], z_noise)).map_err(synthesis_failure)?,
                    "noise_scale" => Tensor::from_array(((), vec![noise_scale])).map_err(synthesis_failure)?,
                    "noise_scale_dp" => Tensor::from_array(((), vec![noise_scale_dp])).map_err(synthesis_failure)?,
                    "length_scale" => Tensor::from_array(((), vec![length_scale])).map_err(synthesis_failure)?,
                ],
                run_options.as_ref(),
            )
            .map_err(synthesis_failure)?;

        let (shape, samples) = outputs["wav"]
            .try_extract_tensor::<f32>()
            .map_err(synthesis_failure)?;
        if shape.len() != 3 || shape[0] != 1 || shape[1] != 1 {
            return Err(format!(
                "Synthesis failed: expected wav [1, 1, samples], got {shape}"
            ));
        }

        let mut wav = Vec::new();
        crate::wav::write_wav(&mut wav, samples, sample_rate).map_err(synthesis_failure)?;
        Ok(wav)
    }

    fn unload(&mut self) {
        self.session.take();
    }

    fn unavailable_reason(&self) -> Option<String> {
        probe().clone().err()
    }
}

/// A short cause for an ONNX Runtime that could not start.
fn runtime_cause(error: impl std::fmt::Display) -> String {
    format!("Could not start ONNX Runtime: {error}")
}

/// A short cause naming the file that could not be read.
fn unreadable(path: &Path) -> String {
    format!("{} is missing or unreadable", path.display())
}

/// The process's one ONNX Runtime environment.
fn environment() -> Result<&'static Environment, String> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_name("bedub")
                .build()
                .map_err(runtime_cause)
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Whether DirectML can create a session; cached for the process.
fn probe() -> &'static Result<(), String> {
    static PROBE: OnceLock<Result<(), String>> = OnceLock::new();
    PROBE.get_or_init(|| {
        let mut builder = directml_builder()?;
        builder
            .commit_from_memory(PROBE_GRAPH)
            .map(|_| ())
            .map_err(|error| directml_cause(&error))
    })
}

/// A session builder whose only execution provider is DirectML.
fn directml_builder() -> Result<SessionBuilder, String> {
    let environment = environment()?;
    Session::builder(environment)
        .map_err(runtime_cause)?
        .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
        .map_err(|error| directml_cause(&error))
}

fn load_session(graph: &Path, cancel: &CancelToken) -> Result<Session, String> {
    let mut builder = directml_builder()?;
    let canceler = builder.canceler();
    cancel.install_interrupt(move || {
        let _ = canceler.cancel();
    });
    if cancel.is_cancelled() {
        return Err("Model load cancelled".to_owned());
    }
    builder
        .commit_from_file(graph)
        .map_err(|error| format!("Could not load {}: {error}", graph.display()))
}

fn directml_cause(error: &impl std::fmt::Display) -> String {
    format!("DirectML is not available: {error}")
}

/// A short cause the Synthesis error dialog and Log can show.
fn synthesis_failure(error: impl std::fmt::Display) -> String {
    format!("Synthesis failed: {error}")
}

/// The graph path and config text a downloaded Model stores under `dir`.
fn resolve(model: &Model, dir: &Path) -> Result<(PathBuf, String), String> {
    let listed = |suffix: &str| {
        model
            .files
            .iter()
            .find(|file| file.name.ends_with(suffix))
            .ok_or_else(|| format!("{} has no {suffix} file in the catalogue", model.repo))
    };
    let graph = dir.join(listed(GRAPH_SUFFIX)?.name);
    let config = dir.join(listed(CONFIG_SUFFIX)?.name);
    if !fs::metadata(&graph).is_ok_and(|metadata| metadata.is_file()) {
        return Err(unreadable(&graph));
    }
    let config =
        fs::read_to_string(&config).map_err(|error| format!("{}: {error}", unreadable(&config)))?;
    Ok((graph, config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        models::{ModelFile, Voice, CATALOGUE},
        synthesis::SHARED_SENTENCE,
    };

    static PROBE_MODEL: Model = Model {
        voice: Voice {
            name: "Probe",
            female: false,
        },
        color: "#60a5fa",
        upstream: "heyleydotdev/bedub-test-probe",
        repo: "heyleydotdev/bedub-test-probe",
        revision: "0000000000000000000000000000000000000000",
        files: &[
            ModelFile {
                name: "Probe_100000.onnx",
                bytes: 0,
                sha256: None,
            },
            ModelFile {
                name: "Probe_config.json",
                bytes: 0,
                sha256: None,
            },
        ],
    };

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bedub-onnx-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn place(dir: &Path, name: &str, contents: &[u8]) {
        fs::write(dir.join(name), contents).unwrap();
    }

    #[test]
    fn a_missing_graph_or_config_errors_naming_the_file() {
        let dir = temp_dir("missing");
        let config = include_str!("../tests/fixtures/text_frontend/Sanjaya_config.json");

        place(&dir, "Probe_config.json", config.as_bytes());
        let cause = OrtRunner::new()
            .load(&PROBE_MODEL, &dir, &CancelToken::idle())
            .unwrap_err();
        assert!(cause.contains("Probe_100000.onnx"), "{cause}");

        place(
            &dir,
            "Probe_100000.onnx",
            include_bytes!("../tests/fixtures/synthesis/probe.onnx"),
        );
        fs::remove_file(dir.join("Probe_config.json")).unwrap();
        let cause = OrtRunner::new()
            .load(&PROBE_MODEL, &dir, &CancelToken::idle())
            .unwrap_err();
        assert!(cause.contains("Probe_config.json"), "{cause}");
    }

    #[test]
    fn without_a_usable_provider_load_reports_the_gpu_cause_and_never_a_cpu_session() {
        let dir = temp_dir("provider");
        place(
            &dir,
            "Probe_100000.onnx",
            include_bytes!("../tests/fixtures/synthesis/probe.onnx"),
        );
        place(
            &dir,
            "Probe_config.json",
            include_str!("../tests/fixtures/text_frontend/Sanjaya_config.json").as_bytes(),
        );

        match OrtRunner::new().load(&PROBE_MODEL, &dir, &CancelToken::idle()) {
            // A developer machine with a usable DirectML device loads the probe graph.
            Ok(()) => {}
            Err(cause) => assert!(cause.contains("DirectML"), "{cause}"),
        }
    }

    /// Sanjaya's published session: the same asset the catalogue pins.
    static SANJAYA: &Model = &CATALOGUE[0];

    /// The exported Sanjaya assets, or a clear failure when the developer cache is absent.
    fn sanjaya_cache() -> PathBuf {
        let cache = std::env::var_os("BEDUB_ONNX_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("opencode").join("bedub-onnx"));
        let dir = cache.join("model");
        let graph = dir.join("Sanjaya_170000.onnx");
        let config = dir.join("Sanjaya_config.json");
        assert!(
            graph.is_file() && config.is_file(),
            "missing {} or {}; run tools/export_onnx.py or set BEDUB_ONNX_CACHE",
            graph.display(),
            config.display()
        );
        dir
    }

    #[test]
    fn synthesising_without_a_loaded_model_reports_a_readable_cause() {
        let cause = OrtRunner::new()
            .synthesize(SHARED_SENTENCE, &CancelToken::idle())
            .unwrap_err();

        assert!(cause.starts_with("Synthesis failed:"), "{cause}");
    }

    fn draw_noise(text: &str) -> Vec<f32> {
        let mut noise = Noise::seeded(text);
        (0..8).map(|_| noise.gaussian()).collect()
    }

    #[test]
    fn the_same_text_produces_the_same_finite_noise() {
        assert_eq!(draw_noise(SHARED_SENTENCE), draw_noise(SHARED_SENTENCE));
        assert!(draw_noise(SHARED_SENTENCE)
            .iter()
            .all(|sample| sample.is_finite()));
    }

    #[test]
    fn different_text_produces_different_noise() {
        assert_ne!(draw_noise(SHARED_SENTENCE), draw_noise("ඔබට"));
    }

    #[test]
    #[ignore = "needs a DirectML GPU and the exported Sanjaya session"]
    fn loads_sanjayas_published_session_on_a_developer_gpu() {
        OrtRunner::new()
            .load(SANJAYA, &sanjaya_cache(), &CancelToken::idle())
            .expect("Sanjaya's session loads on DirectML");
    }

    #[test]
    #[ignore = "needs a DirectML GPU and the exported Sanjaya session"]
    fn synthesises_the_shared_sentence_into_a_wav_on_a_developer_gpu() {
        let mut runner = OrtRunner::new();
        runner
            .load(SANJAYA, &sanjaya_cache(), &CancelToken::idle())
            .expect("Sanjaya's session loads on DirectML");

        let wav = runner
            .synthesize(SHARED_SENTENCE, &CancelToken::idle())
            .expect("Sanjaya synthesises the shared sentence");

        assert_eq!(&wav[0..4], b"RIFF", "the result is a WAV");
        assert_eq!(&wav[8..12], b"WAVE", "the result is a WAV");
        assert_eq!(
            u32::from_le_bytes(wav[24..28].try_into().unwrap()),
            22_050,
            "the header records Sanjaya's sample rate"
        );
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap());
        assert!(
            data_len / 2 > 11_025,
            "expected more than half a second of audio, got {} samples",
            data_len / 2
        );
    }
}
