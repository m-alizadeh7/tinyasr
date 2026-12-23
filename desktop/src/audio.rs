use anyhow::{Context, Result, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::{Arc, Mutex};

/// Print the input devices cpal can see (for debugging microphones).
pub fn list_devices() -> Result<()> {
    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.description().ok()).map(|d| d.name().to_string());
    for dev in host
        .input_devices()
        .context("cannot enumerate input devices")?
    {
        let name = dev.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "<unknown>".into());
        let marker = if Some(&name) == default_name.as_ref() { " (default)" } else { "" };
        match dev.default_input_config() {
            Ok(cfg) => println!(
                "{name}{marker} — {} Hz, {} ch, {:?}",
                cfg.sample_rate(),
                cfg.channels(),
                cfg.sample_format()
            ),
            Err(e) => println!("{name}{marker} — unavailable: {e}"),
        }
    }
    Ok(())
}

/// A microphone capture in progress. Audio is kept as mono f32 at the device rate and resampled to 16 kHz on stop.
pub struct Recorder {
    stream: Stream,
    buffer: Arc<Mutex<Vec<f32>>>,
    device_rate: u32,
    device_name: String,
}

impl Recorder {
    pub fn start() -> Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .context("no microphone / default input device found")?;
        let device_name = device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "default input".into());
        let supported = device
            .default_input_config()
            .with_context(|| format!("cannot open microphone \"{device_name}\""))?;
        let format = supported.sample_format();
        let config: StreamConfig = supported.config();
        let channels = config.channels.max(1) as usize;
        let device_rate = config.sample_rate;
        let buffer = Arc::new(Mutex::new(Vec::<f32>::new()));

        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, channels, buffer.clone()),
            SampleFormat::F64 => build::<f64>(&device, config, channels, buffer.clone()),
            SampleFormat::I16 => build::<i16>(&device, config, channels, buffer.clone()),
            SampleFormat::U16 => build::<u16>(&device, config, channels, buffer.clone()),
            SampleFormat::I32 => build::<i32>(&device, config, channels, buffer.clone()),
            SampleFormat::U32 => build::<u32>(&device, config, channels, buffer.clone()),
            SampleFormat::I8 => build::<i8>(&device, config, channels, buffer.clone()),
            SampleFormat::U8 => build::<u8>(&device, config, channels, buffer.clone()),
            other => bail!("unsupported microphone sample format: {other:?}"),
        }?;
        stream
            .play()
            .with_context(|| format!("cannot start microphone \"{device_name}\""))?;
        log::info!(
            "recording from \"{device_name}\" ({} Hz, {} ch, {:?})",
            device_rate,
            channels,
            format
        );
        Ok(Self {
            stream,
            buffer,
            device_rate,
            device_name,
        })
    }

    /// Stop recording and return 16 kHz mono f32 audio, plus the source rate and device name.
    pub fn stop(self) -> (Vec<f32>, u32, String) {
        drop(self.stream);
        let raw = self
            .buffer
            .lock()
            .map(|mut b| std::mem::take(&mut *b))
            .unwrap_or_default();
        let pcm = tinyasr::lid::resample(&raw, self.device_rate, tinyasr::SAMPLE_RATE);
        (pcm, self.device_rate, self.device_name)
    }
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    buffer: Arc<Mutex<Vec<f32>>>,
) -> Result<Stream>
where
    T: SizedSample + Sample + Send + 'static,
    f32: FromSample<T>,
{
    let stream = device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _info| {
                let Ok(mut out) = buffer.lock() else { return };
                if channels <= 1 {
                    out.extend(data.iter().map(|&s| s.to_sample::<f32>()));
                } else {
                    out.reserve(data.len() / channels);
                    for frame in data.chunks_exact(channels) {
                        let mut sum = 0.0f32;
                        for &s in frame {
                            sum += s.to_sample::<f32>();
                        }
                        out.push(sum / channels as f32);
                    }
                }
            },
            move |err| log::error!("microphone stream error: {err}"),
            None,
        )
        .context("cannot build microphone stream")?;
    Ok(stream)
}
