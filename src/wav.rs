//! Writes a mono 16-bit PCM WAV from a buffer of float samples.

use std::io::{self, Write};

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
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        writer.write_all(&value.to_le_bytes())?;
    }
    Ok(())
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
        assert_eq!(u32_at(&wav, 4), HEADER_LEN - 8 + 4 * BYTES_PER_SAMPLE);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(u32_at(&wav, 16), 16);
        assert_eq!(u16_at(&wav, 20), 1); // PCM
        assert_eq!(u16_at(&wav, 22), CHANNELS);
        assert_eq!(u16_at(&wav, 34), BITS_PER_SAMPLE);
        assert_eq!(&wav[36..40], b"data");
    }

    #[test]
    fn header_records_the_sample_rate_passed_in() {
        let wav = written(&[0.0; 4]);

        assert_eq!(u32_at(&wav, 24), SAMPLE_RATE);
        assert_eq!(
            u32_at(&wav, 28),
            SAMPLE_RATE * CHANNELS as u32 * BYTES_PER_SAMPLE
        );
        assert_eq!(u16_at(&wav, 32), CHANNELS * BYTES_PER_SAMPLE as u16);
    }

    #[test]
    fn header_declares_the_number_of_samples_in_the_buffer() {
        let wav = written(&[0.0; 5]);

        assert_eq!(u32_at(&wav, 40), 5 * BYTES_PER_SAMPLE);
        assert_eq!(
            wav.len(),
            HEADER_LEN as usize + 5 * BYTES_PER_SAMPLE as usize
        );
    }

    #[test]
    fn samples_convert_to_signed_16_bit_in_order() {
        let wav = written(&[-1.0, -0.5, 0.0, 0.5, 1.0]);

        let written: Vec<i16> = wav[HEADER_LEN as usize..]
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(written, [-32767, -16384, 0, 16384, 32767]);
    }
}
