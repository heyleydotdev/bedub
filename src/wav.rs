//! Writes a mono 16-bit PCM WAV from a buffer of float samples.

use std::{
    io::{self, Write},
    time::Duration,
};

const PCM_FORMAT: u16 = 1;
const FMT_CHUNK_LEN: u32 = 16;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
/// One 16-bit sample.
const BYTES_PER_SAMPLE: u32 = 2;
/// Bytes before the sample data: RIFF, fmt and data chunk headers.
const HEADER_LEN: u32 = 44;

/// Writes `samples` as a mono 16-bit PCM WAV at `sample_rate` hertz.
///
/// Samples are clamped to -1.0..=1.0 and scaled by [`i16::MAX`].
pub fn write_wav(writer: &mut impl Write, samples: &[f32], sample_rate: u32) -> io::Result<()> {
    let pcm: Vec<i16> = samples
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16)
        .collect();
    write_wav_i16(writer, &pcm, sample_rate)
}

/// Writes `samples` as a mono 16-bit PCM WAV at `sample_rate` hertz.
pub fn write_wav_i16(writer: &mut impl Write, samples: &[i16], sample_rate: u32) -> io::Result<()> {
    let data_len = samples.len() as u32 * BYTES_PER_SAMPLE;
    let byte_rate = sample_rate * CHANNELS as u32 * BYTES_PER_SAMPLE;
    let block_align = CHANNELS * BYTES_PER_SAMPLE as u16;

    writer.write_all(b"RIFF")?;
    writer.write_all(&(HEADER_LEN - 8 + data_len).to_le_bytes())?;
    writer.write_all(b"WAVE")?;
    writer.write_all(b"fmt ")?;
    writer.write_all(&FMT_CHUNK_LEN.to_le_bytes())?;
    writer.write_all(&PCM_FORMAT.to_le_bytes())?;
    writer.write_all(&CHANNELS.to_le_bytes())?;
    writer.write_all(&sample_rate.to_le_bytes())?;
    writer.write_all(&byte_rate.to_le_bytes())?;
    writer.write_all(&block_align.to_le_bytes())?;
    writer.write_all(&BITS_PER_SAMPLE.to_le_bytes())?;
    writer.write_all(b"data")?;
    writer.write_all(&data_len.to_le_bytes())?;

    for &sample in samples {
        writer.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}

/// Reads back the mono 16-bit PCM WAV this module writes.
///
/// Returns `None` for anything else, so a file the app did not write is never guessed at.
pub fn read_i16(wav: &[u8]) -> Option<(Vec<i16>, u32)> {
    if wav.len() < HEADER_LEN as usize
        || &wav[0..4] != b"RIFF"
        || &wav[8..12] != b"WAVE"
        || &wav[12..16] != b"fmt "
        || &wav[36..40] != b"data"
    {
        return None;
    }
    let fmt_len = u32::from_le_bytes(wav[16..20].try_into().ok()?);
    let format_tag = u16::from_le_bytes(wav[20..22].try_into().ok()?);
    let channels = u16::from_le_bytes(wav[22..24].try_into().ok()?);
    let sample_rate = u32::from_le_bytes(wav[24..28].try_into().ok()?);
    let bits = u16::from_le_bytes(wav[34..36].try_into().ok()?);
    let data_len = u32::from_le_bytes(wav[40..44].try_into().ok()?) as usize;
    if fmt_len != FMT_CHUNK_LEN
        || format_tag != PCM_FORMAT
        || channels != CHANNELS
        || bits != BITS_PER_SAMPLE
        || sample_rate == 0
        || !data_len.is_multiple_of(BYTES_PER_SAMPLE as usize)
        || u64::from(HEADER_LEN) + data_len as u64 != wav.len() as u64
    {
        return None;
    }
    let samples = wav[HEADER_LEN as usize..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect();
    Some((samples, sample_rate))
}

/// What the player needs from a written take: its length and a shape for the waveform.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub duration: Duration,
    /// `buckets` peak amplitudes in 0.0..=1.0, scaled so the loudest is 1.
    pub peaks: Vec<f32>,
}

/// Reads the mono 16-bit PCM WAV that [`write_wav`] produces.
///
/// Returns `None` when the bytes are not a WAV this app wrote; the player then shows
/// the take as unreadable instead of guessing.
pub fn analyse(wav: &[u8], buckets: usize) -> Option<Analysis> {
    if wav.len() < HEADER_LEN as usize || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let sample_rate = u32::from_le_bytes(wav.get(24..28)?.try_into().ok()?);
    let data_len = u32::from_le_bytes(wav.get(40..44)?.try_into().ok()?) as usize;
    if sample_rate == 0 {
        return None;
    }
    let data = wav.get(HEADER_LEN as usize..HEADER_LEN as usize + data_len)?;
    let samples = data.len() / BYTES_PER_SAMPLE as usize;
    let duration = Duration::from_secs_f64(samples as f64 / sample_rate as f64);
    let buckets = buckets.max(1);
    let mut peaks = Vec::with_capacity(buckets);
    for bucket in 0..buckets {
        let start = bucket * samples / buckets;
        let end = (bucket + 1) * samples / buckets;
        let peak = data[start * BYTES_PER_SAMPLE as usize..end * BYTES_PER_SAMPLE as usize]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair).unsigned_abs())
            .max()
            .unwrap_or(0);
        peaks.push(peak as f32 / i16::MAX as f32);
    }
    let loudest = peaks.iter().copied().fold(0.0, f32::max);
    if loudest > 0.0 {
        for peak in &mut peaks {
            *peak /= loudest;
        }
    }
    Some(Analysis { duration, peaks })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: u32 = 24_000;

    fn written(samples: &[f32]) -> Vec<u8> {
        let mut wav = Vec::new();
        write_wav(&mut wav, samples, SAMPLE_RATE).unwrap();
        wav
    }

    fn u16_at(wav: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([wav[at], wav[at + 1]])
    }

    fn u32_at(wav: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([wav[at], wav[at + 1], wav[at + 2], wav[at + 3]])
    }

    #[test]
    fn output_starts_with_a_valid_riff_wave_header_for_mono_16_bit_pcm() {
        let wav = written(&[0.0; 4]);

        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32_at(&wav, 4), 44);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u32_at(&wav, 16), 16);
        assert_eq!(u16_at(&wav, 20), 1); // PCM
        assert_eq!(u16_at(&wav, 22), CHANNELS);
        assert_eq!(u16_at(&wav, 34), BITS_PER_SAMPLE);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(u32_at(&wav, 40), 8);
        assert_eq!(wav.len(), 52);
    }

    #[test]
    fn header_records_the_sample_rate_passed_in() {
        let wav = written(&[0.0; 4]);

        assert_eq!(u32_at(&wav, 24), SAMPLE_RATE);
        assert_eq!(u32_at(&wav, 28), 48_000);
        assert_eq!(u16_at(&wav, 32), 2);
    }

    #[test]
    fn header_declares_the_number_of_samples_in_the_buffer() {
        let wav = written(&[0.0; 5]);

        assert_eq!(u32_at(&wav, 40), 10);
        assert_eq!(wav.len(), 54);
    }

    #[test]
    fn samples_convert_to_signed_16_bit_in_order() {
        let wav = written(&[-1.0, -0.5, 0.0, 0.5, 1.0]);

        let written: Vec<i16> = wav[HEADER_LEN as usize..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect();
        assert_eq!(written, [-32767, -16384, 0, 16384, 32767]);
    }

    #[test]
    fn read_i16_returns_the_written_samples_and_sample_rate() {
        let samples = [-1.0, -0.5, 0.0, 0.5, 1.0];

        let (read, rate) = read_i16(&written(&samples)).unwrap();

        assert_eq!(rate, SAMPLE_RATE);
        assert_eq!(read, [-32767, -16384, 0, 16384, 32767]);
    }

    #[test]
    fn read_i16_rejects_anything_the_writer_could_not_have_produced() {
        let valid = written(&[0.0, 0.5]);
        assert!(read_i16(&valid).is_some());

        let mut float = valid.clone();
        float[20..22].copy_from_slice(&3u16.to_le_bytes());
        assert!(read_i16(&float).is_none(), "IEEE float is not PCM");

        let mut bad_fmt_id = valid.clone();
        bad_fmt_id[12..16].copy_from_slice(b"fmtX");
        assert!(read_i16(&bad_fmt_id).is_none());

        let mut bad_fmt_len = valid.clone();
        bad_fmt_len[16..20].copy_from_slice(&18u32.to_le_bytes());
        assert!(read_i16(&bad_fmt_len).is_none());

        let mut bad_data_id = valid.clone();
        bad_data_id[36..40].copy_from_slice(b"datX");
        assert!(read_i16(&bad_data_id).is_none());

        let mut stereo = valid.clone();
        stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
        assert!(read_i16(&stereo).is_none());

        let mut eight_bit = valid.clone();
        eight_bit[34..36].copy_from_slice(&8u16.to_le_bytes());
        assert!(read_i16(&eight_bit).is_none());

        let mut zero_rate = valid.clone();
        zero_rate[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert!(read_i16(&zero_rate).is_none());

        let mut truncated = valid.clone();
        truncated.pop();
        assert!(read_i16(&truncated).is_none());

        let mut trailing = valid.clone();
        trailing.extend_from_slice(&[0, 0]);
        assert!(read_i16(&trailing).is_none());

        let mut odd = valid;
        odd.pop();
        odd[40..44].copy_from_slice(&3u32.to_le_bytes());
        assert!(read_i16(&odd).is_none());
    }

    #[test]
    fn analysis_reports_the_duration_and_normalised_bucket_peaks() {
        let wav = written(&[0.0, 1.0, 0.0, 0.0, 0.0, 0.5]);

        let analysis = analyse(&wav, 3).unwrap();

        assert_eq!(analysis.duration, Duration::from_micros(250));
        assert_eq!(analysis.peaks.len(), 3);
        assert_eq!(analysis.peaks[0], 1.0);
        assert_eq!(analysis.peaks[1], 0.0);
        assert!((analysis.peaks[2] - 0.5).abs() < 0.001);
    }

    #[test]
    fn silence_keeps_zero_peaks_and_any_bucket_count() {
        let wav = written(&[0.0; 10]);

        let analysis = analyse(&wav, 4).unwrap();

        assert_eq!(analysis.peaks, [0.0, 0.0, 0.0, 0.0]);
        assert!(analysis.duration > Duration::ZERO);
    }

    #[test]
    fn malformed_or_truncated_bytes_are_rejected() {
        assert!(analyse(b"", 4).is_none());
        assert!(analyse(b"not a wav", 4).is_none());
        let mut wav = written(&[0.0; 8]);
        wav.truncate(50);
        assert!(analyse(&wav, 4).is_none());
    }

    #[test]
    fn the_written_data_length_bounds_the_samples_read() {
        let mut wav = written(&[1.0, 0.0, 0.5, 0.0, 0.0, 0.0]);
        wav.extend_from_slice(&[1, 2, 3, 4]);

        let analysis = analyse(&wav, 2).unwrap();

        assert_eq!(analysis.duration, Duration::from_micros(250));
    }
}
