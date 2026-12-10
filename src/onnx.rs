//! The real Synthesis runner: one DirectML session for a downloaded Model at a time.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use ort::{
    environment::Environment,
    ep,
    session::{builder::SessionBuilder, Session},
};

use crate::{model_config::ModelConfig, models::Model, synthesis::Runner};

/// A tiny identity graph that proves DirectML can create a session.
const PROBE_GRAPH: &[u8] = include_bytes!("../tests/fixtures/synthesis/probe.onnx");
/// The graph suffix a Model's catalogue entry carries.
const GRAPH_SUFFIX: &str = ".onnx";
/// The config suffix a Model's catalogue entry carries.
const CONFIG_SUFFIX: &str = "_config.json";

/// The real runner: one resident DirectML session, created on the Synthesis worker.
pub struct OrtRunner {
    session: Option<Loaded>,
}

struct Loaded {
    #[allow(dead_code)] // The Synthesis run in #110 drives the session.
    session: Session,
    #[allow(dead_code)] // The Synthesis math in #110 reads the config.
    config: ModelConfig,
}

impl OrtRunner {
    /// Probes DirectML once per process and offers itself to the engine.
    pub fn new() -> Self {
        let _ = probe();
        Self { session: None }
    }
}

impl Runner for OrtRunner {
    fn load(&mut self, model: &'static Model, dir: &Path) -> Result<(), String> {
        let (graph, config) = resolve(model, dir)?;
        probe().clone()?;
        // A Voice switch drops the old session before the new one can fail.
        self.unload();
        let config = ModelConfig::from_json(&config)?;
        let session = load_session(&graph)?;
        self.session = Some(Loaded { session, config });
        Ok(())
    }

    fn synthesize(&mut self, _text: &str) -> Result<Vec<u8>, String> {
        Err("Synthesis is not implemented yet".to_owned())
    }

    fn unload(&mut self) {
        self.session.take();
    }
}

/// The process's one ONNX Runtime environment.
fn environment() -> Result<&'static Environment, String> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_name("bedub")
                .build()
                .map_err(|error| format!("Could not start ONNX Runtime: {error}"))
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
        .map_err(|error| format!("Could not start ONNX Runtime: {error}"))?
        .with_execution_providers([ep::DirectML::default().build().error_on_failure()])
        .map_err(|error| directml_cause(&error))
}

fn load_session(graph: &Path) -> Result<Session, String> {
    let mut builder = directml_builder()?;
    builder
        .commit_from_file(graph)
        .map_err(|error| format!("Could not load {}: {error}", graph.display()))
}

fn directml_cause(error: &impl std::fmt::Display) -> String {
    format!("DirectML is not available: {error}")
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
        return Err(format!("{} is missing or unreadable", graph.display()));
    }
    let config = fs::read_to_string(&config)
        .map_err(|error| format!("{} is missing or unreadable: {error}", config.display()))?;
    Ok((graph, config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ModelFile, Voice};

    static PROBE_MODEL: Model = Model {
        voice: Voice {
            name: "Probe",
            female: false,
        },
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
        let cause = OrtRunner::new().load(&PROBE_MODEL, &dir).unwrap_err();
        assert!(cause.contains("Probe_100000.onnx"), "{cause}");

        place(
            &dir,
            "Probe_100000.onnx",
            include_bytes!("../tests/fixtures/synthesis/probe.onnx"),
        );
        fs::remove_file(dir.join("Probe_config.json")).unwrap();
        let cause = OrtRunner::new().load(&PROBE_MODEL, &dir).unwrap_err();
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

        match OrtRunner::new().load(&PROBE_MODEL, &dir) {
            // A developer machine with a usable DirectML device loads the probe graph.
            Ok(()) => {}
            Err(cause) => assert!(cause.contains("DirectML"), "{cause}"),
        }
    }

    /// Sanjaya's published session, the same asset the catalogue will pin in #99.
    static SANJAYA: Model = Model {
        voice: Voice {
            name: "Sanjaya",
            female: false,
        },
        repo: "heyleydotdev/bedub-sinhala-sanjaya",
        revision: "d8f8d66b78a57213c610c7e5267bc0cce6791a0a",
        files: &[
            ModelFile {
                name: "Sanjaya_170000.onnx",
                bytes: 113_883_168,
                sha256: Some("63de1348de6389fc1eedded7827f74e29fd24eee1c0583796e017233d6c31b81"),
            },
            ModelFile {
                name: "Sanjaya_config.json",
                bytes: 8_118,
                sha256: None,
            },
        ],
    };

    #[test]
    #[ignore = "needs a DirectML GPU and the exported Sanjaya session"]
    fn loads_sanjayas_published_session_on_a_developer_gpu() {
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

        OrtRunner::new()
            .load(&SANJAYA, &dir)
            .expect("Sanjaya's session loads on DirectML");
    }
}
