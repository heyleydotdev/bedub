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
    /// The SHA-256 the file must have; weights carry one, small files only a size.
    pub sha256: Option<&'static str>,
}

/// One downloadable Model: a Hugging Face repository of a single Sinhala Voice.
pub struct Model {
    pub voice: Voice,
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

const ROMANIZER_BYTES: u64 = 2_877;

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
        repo: "dialoglk/SinhalaVITS-TTS-M1",
        revision: "033d0ed3a3783a782cbc6c2b06ddb794b159f11b",
        files: &[
            ModelFile {
                name: "Sanjaya_170000.pth",
                bytes: 997_726_134,
                sha256: Some("9a4231b18977eeb92f2381db10aa97b1ee2c335ec54f90a600162ebe3d41ce01"),
            },
            ModelFile {
                name: "Sanjaya_config.json",
                bytes: 8_118,
                sha256: None,
            },
            ModelFile {
                name: "romanizer.py",
                bytes: ROMANIZER_BYTES,
                sha256: None,
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Roshan",
            female: false,
        },
        repo: "dialoglk/SinhalaVITS-TTS-M2",
        revision: "910605269fd5ab31177129458655d3c5a36b8529",
        files: &[
            ModelFile {
                name: "Roshan_270000.pth",
                bytes: 997_726_134,
                sha256: Some("c265dcf0b4659317a12c39fcb64c6d012cc40f6d4ee1dbbb4bf42f022b195040"),
            },
            ModelFile {
                name: "Roshan_config.json",
                bytes: 8_114,
                sha256: None,
            },
            ModelFile {
                name: "romanizer.py",
                bytes: ROMANIZER_BYTES,
                sha256: None,
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Nipunika",
            female: true,
        },
        repo: "dialoglk/SinhalaVITS-TTS-F1",
        revision: "0a695a76ebcdb8b0cfb73e49b37814e67d1e893c",
        files: &[
            ModelFile {
                name: "Nipunika_210000.pth",
                bytes: 997_726_134,
                sha256: Some("778101ca4560c43f149a07ae09b519cb581cf76a096e6d5fbfd9e1d1157d6c20"),
            },
            ModelFile {
                name: "Nipunika_config.json",
                bytes: 7_976,
                sha256: None,
            },
            ModelFile {
                name: "romanizer.py",
                bytes: ROMANIZER_BYTES,
                sha256: None,
            },
        ],
    },
    Model {
        voice: Voice {
            name: "Sanuki",
            female: true,
        },
        repo: "dialoglk/SinhalaVITS-TTS-F2",
        revision: "db11f510c2459ebe9e3f92c04daed7a8fa3af4c8",
        files: &[
            ModelFile {
                name: "Sanuki_190000.pth",
                bytes: 997_726_134,
                sha256: Some("f980fda44d2b264f6a4ec14069fa6dfc91a51b4979fbcbebb557d22b72e7b19a"),
            },
            ModelFile {
                name: "Sanuki_config.json",
                bytes: 7_966,
                sha256: None,
            },
            ModelFile {
                name: "romanizer.py",
                bytes: ROMANIZER_BYTES,
                sha256: None,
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
    fn catalogue_lists_the_sinhala_voices_in_catalogue_order() {
        let entries: Vec<_> = CATALOGUE
            .iter()
            .map(|model| (model.voice.name, model.repo))
            .collect();

        assert_eq!(
            entries,
            [
                ("Sanjaya", "dialoglk/SinhalaVITS-TTS-M1"),
                ("Roshan", "dialoglk/SinhalaVITS-TTS-M2"),
                ("Nipunika", "dialoglk/SinhalaVITS-TTS-F1"),
                ("Sanuki", "dialoglk/SinhalaVITS-TTS-F2"),
            ]
        );
    }

    #[test]
    fn every_model_downloads_its_weights_config_and_the_romanizer() {
        for model in &CATALOGUE {
            let weights = &model.files[0];
            assert!(weights.name.ends_with(".pth"), "{}", model.repo);
            assert!(
                weights.sha256.is_some(),
                "{} weights carry a checksum",
                model.repo
            );
            assert!(
                model.files[1].name.ends_with("_config.json"),
                "{}",
                model.repo
            );
            assert_eq!(model.files[2].name, "romanizer.py", "{}", model.repo);
        }
    }

    #[test]
    fn a_models_size_is_the_sum_of_its_files() {
        let model = &CATALOGUE[0];

        assert_eq!(model.bytes(), 997_737_129);
    }

    #[test]
    fn sizes_round_to_whole_megabytes() {
        assert_eq!(format_mb(512 * MIB), "512 MB");
        assert_eq!(format_mb(512 * MIB + MIB / 2), "513 MB");
    }
}
