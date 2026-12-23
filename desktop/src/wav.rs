use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

/// Minimal RIFF/WAVE reader for testing the recognizer on recorded audio.
/// Supports uncompressed PCM (8/16/24/32-bit integer) and 32-bit IEEE float, any channel count / sample rate.
/// Returns mono f32 in [-1, 1] resampled to 16 kHz.
pub fn read_wav_16k(path: &Path) -> Result<Vec<f32>> {
    let data = fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        bail!("{} is not a RIFF/WAVE file", path.display());
    }
    let mut pos = 12usize;
    let mut fmt: Option<Fmt> = None;
    let mut samples: Option<&[u8]> = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(data.len());
        let body = &data[body_start..body_end];
        if id == b"fmt " {
            if body.len() < 16 {
                bail!("truncated fmt chunk");
            }
            let mut format = u16::from_le_bytes(body[0..2].try_into().unwrap());
            let channels = u16::from_le_bytes(body[2..4].try_into().unwrap()) as usize;
            let sample_rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            let bits = u16::from_le_bytes(body[14..16].try_into().unwrap());
            if format == 0xFFFE && body.len() >= 26 {
                // WAVE_FORMAT_EXTENSIBLE: real format is the first two bytes of the SubFormat GUID.
                format = u16::from_le_bytes(body[24..26].try_into().unwrap());
            }
            if channels == 0 || sample_rate == 0 {
                bail!("invalid fmt chunk (channels={channels}, rate={sample_rate})");
            }
            fmt = Some(Fmt { format, channels, sample_rate, bits });
        } else if id == b"data" {
            samples = Some(body);
            // keep scanning only for fmt if it came after data (rare, but allowed)
            if fmt.is_some() {
                break;
            }
        }
        pos = body_start.saturating_add(size).saturating_add(size & 1); // chunks are word-aligned
    }
    let fmt = fmt.context("missing fmt chunk")?;
    let body = samples.context("missing data chunk")?;
    let bytes_per_sample = (fmt.bits as usize + 7) / 8;
    let frame_bytes = bytes_per_sample * fmt.channels;
    if frame_bytes == 0 {
        bail!("invalid sample size");
    }
    let mut mono = Vec::with_capacity(body.len() / frame_bytes);
    for frame in body.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for ch in 0..fmt.channels {
            let b = &frame[ch * bytes_per_sample..(ch + 1) * bytes_per_sample];
            sum += decode_sample(b, fmt.format, fmt.bits)?;
        }
        mono.push(sum / fmt.channels as f32);
    }
    if fmt.sample_rate == tinyasr::SAMPLE_RATE {
        Ok(mono)
    } else {
        Ok(tinyasr::lid::resample(&mono, fmt.sample_rate, tinyasr::SAMPLE_RATE))
    }
}

struct Fmt {
    format: u16,
    channels: usize,
    sample_rate: u32,
    bits: u16,
}

fn decode_sample(b: &[u8], format: u16, bits: u16) -> Result<f32> {
    const PCM: u16 = 1;
    const FLOAT: u16 = 3;
    match (format, bits) {
        (PCM, 8) => Ok((b[0] as f32 - 128.0) / 128.0),
        (PCM, 16) => Ok(i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0),
        (PCM, 24) => {
            let v = (b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i8 as i32) << 16);
            Ok(v as f32 / 8_388_608.0)
        }
        (PCM, 32) => Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0),
        (FLOAT, 32) => Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        (FLOAT, 64) => Ok(f64::from_le_bytes(b.try_into().unwrap()) as f32),
        _ => bail!("unsupported WAV encoding (format={format}, bits={bits})"),
    }
}
