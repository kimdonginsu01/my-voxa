//! Microphone capture with cpal, converted to 16 kHz mono 16-bit WAV for Whisper.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const RATE: u32 = 16_000;

pub fn input_names() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

/// A running recording. The cpal stream lives on its own thread (it is not Send on every platform).
pub struct Recorder {
    stop_tx: mpsc::Sender<()>,
    done_rx: mpsc::Receiver<(Vec<f32>, u32)>,
}

pub fn start(mic: Option<String>, on_level: impl Fn(f32) + Send + 'static) -> Result<Recorder, String> {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    std::thread::spawn(move || {
        let host = cpal::default_host();
        let wanted = mic.filter(|m| !m.is_empty());
        let device = wanted
            .as_ref()
            .and_then(|w| host.input_devices().ok()?.find(|d| d.name().ok().as_deref() == Some(w.as_str())))
            .or_else(|| host.default_input_device());
        let Some(device) = device else {
            let _ = ready_tx.send(Err("No microphone found".into()));
            return;
        };
        let cfg = match device.default_input_config() {
            Ok(c) => c,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("Microphone unavailable: {e}")));
                return;
            }
        };
        let rate = cfg.sample_rate().0;
        let channels = cfg.channels() as usize;
        let fmt = cfg.sample_format();
        let config: StreamConfig = cfg.into();
        let buf = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
        let sink = buf.clone();
        let mut last = Instant::now();
        let mut push = move |mono: &mut dyn Iterator<Item = f32>| {
            let mut peak = 0f32;
            let mut b = sink.lock().unwrap();
            for s in mono {
                peak = peak.max(s.abs());
                b.push(s);
            }
            drop(b);
            if last.elapsed() >= Duration::from_millis(40) {
                last = Instant::now();
                on_level(peak);
            }
        };
        let err = |e| eprintln!("audio stream error: {e}");
        let stream = match fmt {
            SampleFormat::F32 => device.build_input_stream(&config, move |d: &[f32], _: &_| push(&mut d.chunks(channels).map(|c| c.iter().sum::<f32>() / channels as f32)), err, None),
            SampleFormat::I16 => device.build_input_stream(&config, move |d: &[i16], _: &_| push(&mut d.chunks(channels).map(|c| c.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / channels as f32)), err, None),
            SampleFormat::U16 => device.build_input_stream(&config, move |d: &[u16], _: &_| push(&mut d.chunks(channels).map(|c| c.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).sum::<f32>() / channels as f32)), err, None),
            other => {
                let _ = ready_tx.send(Err(format!("Unsupported microphone format {other:?}")));
                return;
            }
        };
        let started = stream.map_err(|e| e.to_string()).and_then(|s| s.play().map(|_| s).map_err(|e| e.to_string()));
        let stream = match started {
            Ok(s) => s,
            Err(e) => {
                let _ = ready_tx.send(Err(format!("Microphone unavailable: {e}")));
                return;
            }
        };
        let _ = ready_tx.send(Ok(()));
        // Stop on request, or after 10 minutes as a guard against a stuck key.
        let _ = stop_rx.recv_timeout(Duration::from_secs(600));
        drop(stream);
        let samples = std::mem::take(&mut *buf.lock().unwrap());
        let _ = done_tx.send((samples, rate));
    });
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(Recorder { stop_tx, done_rx }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("Microphone did not start".into()),
    }
}

impl Recorder {
    /// Stops and returns 16 kHz mono WAV bytes and the length in seconds.
    pub fn stop(self) -> Result<(Vec<u8>, f64), String> {
        let _ = self.stop_tx.send(());
        let (samples, rate) = self.done_rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "Recorder did not stop".to_string())?;
        let pcm = resample(&samples, rate);
        let secs = pcm.len() as f64 / RATE as f64;
        Ok((encode_wav(&pcm), secs))
    }
}

/// Averages each block of input samples into one 16 kHz sample.
pub fn resample(input: &[f32], rate: u32) -> Vec<i16> {
    if input.is_empty() || rate == 0 {
        return Vec::new();
    }
    let ratio = rate as f64 / RATE as f64;
    let n = (input.len() as f64 / ratio).floor() as usize;
    (0..n)
        .map(|i| {
            let a = (i as f64 * ratio).floor() as usize;
            let z = (((i + 1) as f64 * ratio).floor() as usize).clamp(a + 1, input.len());
            let s = input[a..z].iter().sum::<f32>() / (z - a) as f32;
            (s.clamp(-1.0, 1.0) * 32767.0) as i16
        })
        .collect()
}

pub fn encode_wav(pcm: &[i16]) -> Vec<u8> {
    let data = (pcm.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in pcm {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_16k_mono_pcm() {
        let w = encode_wav(&[1, -1, 2]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u16::from_le_bytes(w[22..24].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 6);
        assert_eq!(w.len(), 44 + 6);
    }

    #[test]
    fn resample_48k_to_16k_keeps_duration_and_level() {
        let one_sec = vec![0.5f32; 48_000];
        let out = resample(&one_sec, 48_000);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|&s| (s - 16383).abs() <= 1));
    }

    #[test]
    fn resample_handles_odd_rates_and_clipping() {
        let out = resample(&vec![2.0f32; 44_100], 44_100);
        assert_eq!(out.len(), 16_000);
        assert!(out.iter().all(|&s| s == 32767));
        assert!(resample(&[], 48_000).is_empty());
    }
}
