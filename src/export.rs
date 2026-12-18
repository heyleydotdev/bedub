//! Export: joins a Render's finished line WAVs into one audio file.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use mp3lame_encoder::{Bitrate, Builder, FlushNoGap, MonoPcm, Quality};

use crate::{project::Store, wav};

/// Silence inserted between rendered lines in the joined file.
const GAP_MS: u32 = 250;
/// Mono speech at 22 kHz is transparent at this rate, and it is the catalogue's.
const MP3_BITRATE: Bitrate = Bitrate::Kbps96;
/// LAME writes at most five bytes for every four input samples.
const MP3_BYTES_PER_SAMPLE_NUMERATOR: usize = 5;
const MP3_BYTES_PER_SAMPLE_DENOMINATOR: usize = 4;
/// LAME's flush window, in bytes.
const MP3_FLUSH_HEADROOM_BYTES: usize = 7200;
/// Stems are cut at this many characters so a deep Project location cannot push the path
/// past Windows' limit.
const MAX_STEM: usize = 80;
/// Characters Windows forbids in a file name.
const FORBIDDEN: &str = r#"<>:"/\|?*"#;

/// The audio format an Export writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Format {
    #[default]
    Wav,
    Mp3,
}

impl Format {
    /// Every format the Export dialog offers.
    const ALL: [Self; 2] = [Self::Wav, Self::Mp3];

    /// The name shown on the Export dialog's format choice.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Mp3 => "MP3",
        }
    }

    /// The file extension a save name for this format gets.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }
}

/// The format a file name asks for, when its extension is one this app writes.
pub(crate) fn format_of(path: &Path) -> Option<Format> {
    let extension = path.extension()?.to_str()?;
    Format::ALL
        .into_iter()
        .find(|format| extension.eq_ignore_ascii_case(format.extension()))
}

/// Applies the save-path rule: a known audio extension selects the format and keeps the
/// path, otherwise `chosen`'s extension is appended to the final file name.
pub(crate) fn save_target(path: PathBuf, chosen: Format) -> (PathBuf, Format) {
    if let Some(format) = format_of(&path) {
        return (path, format);
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("export");
    let target = path.with_file_name(format!("{name}.{}", chosen.extension()));
    (target, chosen)
}

/// The file stem for a Project: its name with the characters Windows forbids replaced.
pub(crate) fn file_stem(name: &str, fallback: &str) -> String {
    let stem: String = name
        .chars()
        .map(|c| {
            if c.is_control() || FORBIDDEN.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(MAX_STEM)
        .collect();
    let stem = stem.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if stem.is_empty() {
        fallback.to_owned()
    } else {
        stem.to_owned()
    }
}

/// Joins the WAVs of the Script `lines` that rendered (zero-based indexes and each
/// line's timeframe) into one file at `target`, which the user chose.
pub(crate) fn write(
    project: &Path,
    target: &Path,
    format: Format,
    lines: &[(usize, Option<Duration>)],
) -> Result<(), String> {
    let mut pcm = Vec::new();
    let mut sample_rate = 0;
    for (n, &(index, timeframe)) in lines.iter().enumerate() {
        let path = project.join(Store::line_audio_label(index));
        let bytes = fs::read(&path)
            .map_err(|error| format!("Could not read line {}: {error}", index + 1))?;
        let (mut line, rate) = wav::read_i16(&bytes)
            .ok_or_else(|| format!("Line {} is not readable audio.", index + 1))?;
        if sample_rate == 0 {
            sample_rate = rate;
        }
        if rate != sample_rate {
            return Err("The lines were rendered at different sample rates.".to_owned());
        }
        if let Some(limit) = timeframe {
            let keep = (limit.as_nanos() * u128::from(rate) / 1_000_000_000).min(line.len() as u128)
                as usize;
            line.truncate(keep);
        }
        // A gap only belongs between two lines, never before the first.
        if n > 0 {
            pcm.resize(pcm.len() + gap_samples(sample_rate), 0);
        }
        pcm.extend_from_slice(&line);
    }
    if sample_rate == 0 {
        return Err("There is no rendered audio to export.".to_owned());
    }

    let bytes = match format {
        Format::Wav => {
            let mut bytes = Vec::new();
            wav::write_wav_i16(&mut bytes, &pcm, sample_rate)
                .map_err(|error| format!("Could not write the WAV: {error}"))?;
            bytes
        }
        Format::Mp3 => encode_mp3(&pcm, sample_rate)?,
    };
    fs::write(target, bytes)
        .map_err(|error| format!("Could not write {}: {error}", target.display()))?;
    Ok(())
}

fn gap_samples(sample_rate: u32) -> usize {
    (u64::from(sample_rate) * u64::from(GAP_MS) / 1000) as usize
}

fn encode_mp3(pcm: &[i16], sample_rate: u32) -> Result<Vec<u8>, String> {
    let mut builder = Builder::new().ok_or("Could not start the MP3 encoder.")?;
    builder.set_num_channels(1).map_err(mp3_error)?;
    builder.set_sample_rate(sample_rate).map_err(mp3_error)?;
    builder.set_brate(MP3_BITRATE).map_err(mp3_error)?;
    builder.set_quality(Quality::Best).map_err(mp3_error)?;
    let mut encoder = builder.build().map_err(mp3_error)?;
    // LAME writes at most 1.25 bytes per sample plus its 7200-byte flush window.
    let mut out = Vec::with_capacity(
        pcm.len() * MP3_BYTES_PER_SAMPLE_NUMERATOR / MP3_BYTES_PER_SAMPLE_DENOMINATOR
            + MP3_FLUSH_HEADROOM_BYTES,
    );
    encoder
        .encode_to_vec(MonoPcm(pcm), &mut out)
        .map_err(mp3_error)?;
    encoder
        .flush_to_vec::<FlushNoGap>(&mut out)
        .map_err(mp3_error)?;
    Ok(out)
}

fn mp3_error(error: impl std::fmt::Debug) -> String {
    format!("Could not encode the MP3: {error:?}")
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::*;
    use crate::project::{now_millis, Store};

    const RATE: u32 = 22_050;

    /// A Project folder holding a rendered `audio/NNNN.wav` for each sample count.
    fn rendered_project(label: &str, lengths: &[usize]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("bedub-export-{label}-{}", now_millis()));
        fs::create_dir_all(root.join("audio")).unwrap();
        for (n, &length) in lengths.iter().enumerate() {
            let samples = vec![0.2; length];
            let mut bytes = Vec::new();
            wav::write_wav(&mut bytes, &samples, RATE).unwrap();
            fs::write(root.join(Store::line_audio_label(n)), bytes).unwrap();
        }
        root
    }

    #[test]
    fn the_stem_drops_characters_windows_forbids() {
        assert_eq!(
            file_stem(r#"a/b:c*d?e"f<g>h|i\j"#, "7"),
            "a-b-c-d-e-f-g-h-i-j"
        );
        assert_eq!(
            file_stem("  ...  ", "7"),
            "7",
            "an unusable name falls back"
        );
        assert_eq!(file_stem("   ", "7"), "7", "a blank name falls back");
        assert_eq!(file_stem("My Project", "7"), "My Project");
    }

    #[test]
    fn the_stem_replaces_control_characters_and_caps_its_length() {
        assert_eq!(file_stem("a\tb\nc", "7"), "a-b-c");
        assert_eq!(file_stem(&"a".repeat(100), "7"), "a".repeat(MAX_STEM));
    }

    #[test]
    fn the_stem_trims_edge_dots_and_whitespace() {
        assert_eq!(file_stem("  .My Project.  ", "7"), "My Project");
        assert_eq!(file_stem(".hidden.", "7"), "hidden");
    }

    #[test]
    fn a_save_name_keeps_a_known_extension_or_gets_the_chosen_one_appended() {
        let path = PathBuf::from("My Project.wav");
        assert_eq!(save_target(path.clone(), Format::Mp3), (path, Format::Wav));
        let path = PathBuf::from("My Project.MP3");
        assert_eq!(save_target(path.clone(), Format::Wav), (path, Format::Mp3));
        let path = PathBuf::from("My Project.flac");
        assert_eq!(
            save_target(path, Format::Mp3),
            (PathBuf::from("My Project.flac.mp3"), Format::Mp3)
        );
        let path = PathBuf::from("My Project");
        assert_eq!(
            save_target(path, Format::Wav),
            (PathBuf::from("My Project.wav"), Format::Wav)
        );
        let path = PathBuf::from("My Project.v2");
        assert_eq!(
            save_target(path, Format::Wav),
            (PathBuf::from("My Project.v2.wav"), Format::Wav)
        );
    }

    #[test]
    fn a_wav_export_joins_the_lines_with_one_gap_and_keeps_the_header() {
        let root = rendered_project("wav", &[100, 200]);
        let target = root.join("My Project.wav");

        write(&root, &target, Format::Wav, &[(0, None), (1, None)]).unwrap();

        let (pcm, rate) = wav::read_i16(&fs::read(&target).unwrap()).unwrap();
        assert_eq!(rate, RATE);
        assert_eq!(pcm.len(), 100 + gap_samples(RATE) + 200);
        assert!(
            pcm[100..100 + gap_samples(RATE)].iter().all(|s| *s == 0),
            "the gap between lines is silence"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn an_export_trims_each_line_to_its_timeframe() {
        let root = rendered_project("trim", &[100, 200]);
        let target = root.join("My Project.wav");
        let limit = Some(Duration::from_millis(2));

        write(&root, &target, Format::Wav, &[(0, limit), (1, None)]).unwrap();

        let (pcm, _) = wav::read_i16(&fs::read(&target).unwrap()).unwrap();
        assert_eq!(pcm.len(), 44 + gap_samples(RATE) + 200);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn an_mp3_export_of_the_same_lines_is_a_real_mp3() {
        let root = rendered_project("mp3", &[2_205, 2_205]);
        let target = root.join("My Project.mp3");

        write(&root, &target, Format::Mp3, &[(0, None), (1, None)]).unwrap();

        let bytes = fs::read(&target).unwrap();
        assert!(
            bytes.len() > 1_000,
            "half a second of audio cannot fit in {} bytes",
            bytes.len()
        );
        assert_eq!(bytes[0], 0xFF, "an MP3 frame starts with its sync word");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_save_name_asks_for_a_format_only_by_its_audio_extension() {
        assert_eq!(format_of(Path::new("My Project.wav")), Some(Format::Wav));
        assert_eq!(format_of(Path::new("My Project.MP3")), Some(Format::Mp3));
        assert_eq!(format_of(Path::new("My Project.flac")), None);
        assert_eq!(format_of(Path::new("My Project")), None);
    }

    #[test]
    fn lines_rendered_at_different_rates_are_refused() {
        let root = rendered_project("rates", &[100]);
        let mut bytes = Vec::new();
        wav::write_wav(&mut bytes, &[0.1], 24_000).unwrap();
        fs::write(root.join("audio").join("0002.wav"), &bytes).unwrap();

        let cause = write(
            &root,
            &root.join("Mixed.wav"),
            Format::Wav,
            &[(0, None), (1, None)],
        )
        .unwrap_err();

        assert!(
            cause.contains("different sample rates"),
            "the cause names the problem: {cause}"
        );
        let _ = fs::remove_dir_all(root);
    }
}
