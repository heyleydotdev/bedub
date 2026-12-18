//! The curated Model catalogue. Nothing here touches the network or the disk.

const MIB: u64 = 1024 * 1024;

/// The speaker a Model speaks with. Today every Model has exactly one.
pub struct Voice {
    pub name: &'static str,
    pub female: bool,
}

/// One file a Model download stores, with what it must end up being.
pub struct ModelFile {
    pub name: &'static str,
    /// The file's exact length, in bytes.
    pub bytes: u64,
    /// The SHA-256 the file must have; every catalogue file carries one.
    pub sha256: Option<&'static str>,
}

/// One downloadable Model: the exported ONNX assets of a single Sinhala Voice.
pub struct Model {
    pub voice: Voice,
    /// The Model's stable identity colour (hex) in the catalogue, badges and selectors.
    pub color: &'static str,
    /// The original repository the Voice came from, kept as provenance.
    pub upstream: &'static str,
    /// The assets repository, whose commit pins the files' sizes and hashes.
    pub repo: &'static str,
    /// The commit the files come from, so their sizes and hashes cannot drift.
    pub revision: &'static str,
    /// Everything a download stores, in fetch order.
    pub files: &'static [ModelFile],
}

impl Model {
    /// The bytes a full download stores.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }
}

/// The language every Model in the catalogue speaks.
pub const LANGUAGE: &str = "Sinhala";
/// The architecture and sample rate every Model in the catalogue shares.
pub const ARCHITECTURE: &str = "VITS \u{00b7} 22 kHz";
/// The licence every Model in the catalogue is published under.
pub const LICENCE: &str = "MPL-2.0";

/// The Model catalogue, in catalogue order.
pub static CATALOGUE: [Model; 4] = [
    Model {
        voice: Voice {
            name: "Sanjaya",
            female: false,
        },
        color: "#60a5fa",
        upstream: "dialoglk/SinhalaVITS-TTS-M1",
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
                sha256: Some("7dfb7d75e64a530f1c9a0574df1bc303fecb4406f36d09239ebe1648c5b47eff"),
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Roshan",
            female: false,
        },
        color: "#34d399",
        upstream: "dialoglk/SinhalaVITS-TTS-M2",
        repo: "heyleydotdev/bedub-sinhala-roshan",
        revision: "a3d834827a97a89540d6ae6407007abccfd4c51a",
        files: &[
            ModelFile {
                name: "Roshan_270000.onnx",
                bytes: 113_883_168,
                sha256: Some("006361c31ec1dc29ff6d87daa79a938453ec369ff9fd152b77ba3fae3166e329"),
            },
            ModelFile {
                name: "Roshan_config.json",
                bytes: 8_114,
                sha256: Some("65bce96db0e176577106d99041716ffba752ef67a3bb6bb2343282545e3e8e5d"),
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Nipunika",
            female: true,
        },
        color: "#f472b6",
        upstream: "dialoglk/SinhalaVITS-TTS-F1",
        repo: "heyleydotdev/bedub-sinhala-nipunika",
        revision: "2803b2b433d67a0d1f21d2a04a1bb52cad95a2d7",
        files: &[
            ModelFile {
                name: "Nipunika_210000.onnx",
                bytes: 113_883_168,
                sha256: Some("b54ba0de165ed9c5f27f6acf32811c9a75ef92144e49b9ed0d4fdc3e89e50d22"),
            },
            ModelFile {
                name: "Nipunika_config.json",
                bytes: 7_976,
                sha256: Some("ab9ab83917496acc7603cce196c1546a1392584ca5424c4eb1687f5c02713745"),
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Sanuki",
            female: true,
        },
        color: "#fbbf24",
        upstream: "dialoglk/SinhalaVITS-TTS-F2",
        repo: "heyleydotdev/bedub-sinhala-sanuki",
        revision: "1922eeca0fdf8249f7ac0d4a4b2cd5ce552fab44",
        files: &[
            ModelFile {
                name: "Sanuki_190000.onnx",
                bytes: 113_883_168,
                sha256: Some("a5943700826679d66db6f368c0adf5cf937318ae8b0d95110919a0d8d52ab13d"),
            },
            ModelFile {
                name: "Sanuki_config.json",
                bytes: 7_966,
                sha256: Some("5174ff972a15829ae86b4cadff92a93e3781dd11079904a7a75b88195042bcee"),
            },
        ],
    },
];

/// Rounds bytes to whole MiB the way the catalogue shows sizes.
fn rounded_mb(bytes: u64) -> u64 {
    (bytes + MIB / 2) / MIB
}

/// Formats a byte count the way the catalogue shows it.
pub fn format_mb(bytes: u64) -> String {
    format!("{} MB", rounded_mb(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_lists_the_sinhala_voices_with_their_assets_repositories() {
        let entries: Vec<_> = CATALOGUE
            .iter()
            .map(|model| (model.voice.name, model.repo, model.upstream, model.revision))
            .collect();

        assert_eq!(
            entries,
            [
                (
                    "Sanjaya",
                    "heyleydotdev/bedub-sinhala-sanjaya",
                    "dialoglk/SinhalaVITS-TTS-M1",
                    "d8f8d66b78a57213c610c7e5267bc0cce6791a0a",
                ),
                (
                    "Roshan",
                    "heyleydotdev/bedub-sinhala-roshan",
                    "dialoglk/SinhalaVITS-TTS-M2",
                    "a3d834827a97a89540d6ae6407007abccfd4c51a",
                ),
                (
                    "Nipunika",
                    "heyleydotdev/bedub-sinhala-nipunika",
                    "dialoglk/SinhalaVITS-TTS-F1",
                    "2803b2b433d67a0d1f21d2a04a1bb52cad95a2d7",
                ),
                (
                    "Sanuki",
                    "heyleydotdev/bedub-sinhala-sanuki",
                    "dialoglk/SinhalaVITS-TTS-F2",
                    "1922eeca0fdf8249f7ac0d4a4b2cd5ce552fab44",
                ),
            ]
        );
    }

    #[test]
    fn catalogue_models_carry_distinct_identity_colours() {
        let colours: Vec<_> = CATALOGUE.iter().map(|model| model.color).collect();

        assert_eq!(
            colours,
            ["#60a5fa", "#34d399", "#f472b6", "#fbbf24"],
            "each Model has its own colour"
        );
    }

    #[test]
    fn every_model_downloads_only_its_onnx_graph_and_config() {
        for model in &CATALOGUE {
            assert_eq!(model.files.len(), 2, "{}", model.voice.name);
            let graph = &model.files[0];
            assert!(graph.name.ends_with(".onnx"), "{}", graph.name);
            assert!(
                graph.sha256.is_some(),
                "{} graph carries a checksum",
                graph.name
            );
            let config = &model.files[1];
            assert!(config.name.ends_with("_config.json"), "{}", config.name);
            assert!(
                config.sha256.is_some(),
                "{} config carries a checksum",
                config.name
            );
            assert!(model.files.iter().all(|file| file.name != "romanizer.py"));
        }
    }

    #[test]
    fn a_models_size_is_the_sum_of_its_graph_and_config() {
        let sizes = [
            ("Sanjaya", 113_883_168, 8_118),
            ("Roshan", 113_883_168, 8_114),
            ("Nipunika", 113_883_168, 7_976),
            ("Sanuki", 113_883_168, 7_966),
        ];

        for (model, (voice, graph, config)) in CATALOGUE.iter().zip(sizes) {
            assert_eq!(model.voice.name, voice);
            assert_eq!(model.files[0].bytes, graph, "{voice}");
            assert_eq!(model.files[1].bytes, config, "{voice}");
            assert_eq!(model.bytes(), graph + config, "{voice}");
        }
    }

    #[test]
    fn sizes_round_to_whole_megabytes() {
        assert_eq!(format_mb(512 * MIB), "512 MB");
        assert_eq!(format_mb(512 * MIB + MIB / 2), "513 MB");
    }
}
