//! The primary buffer format is independent of the physical device.
//! Mix at the script-selected rate, quantize the mixed stereo frame and
//! bridge to the device rate without restarting playing clips.

use anyhow::{Context, Result, bail};
use cpal::{
    SampleFormat, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use kira::{
    Frame,
    manager::backend::{Backend, Renderer},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

use super::output_format;

#[derive(Default)]
struct Converter {
    left: Frame,
    right: Frame,
    phase: u64,
    primed: bool,
}

impl Converter {
    fn next(&mut self, device: u32, rate: u32, bits: u8, mut mix: impl FnMut() -> Frame) -> Frame {
        // DirectSound PCM8 is unsigned, with silence at 128. Work in
        // signed normalized space until the final CPAL conversion.
        let step = (1u32 << (bits - 1)) as f32;
        let sample = |v: f32| (v * step).round().clamp(-step, step - 1.) / step;
        let mut pull = || {
            let f = mix();
            Frame::new(sample(f.left), sample(f.right))
        };
        if !self.primed {
            self.left = pull();
            self.right = pull();
            self.primed = true;
        }
        while self.phase >= u64::from(device) {
            self.phase -= u64::from(device);
            self.left = self.right;
            self.right = pull();
        }
        let t = self.phase as f32 / device as f32;
        self.phase += u64::from(rate);
        self.left * (1. - t) + self.right * t
    }
}

struct Mixer {
    renderer: Renderer,
    mode: u8,
    converter: Converter,
}

impl Mixer {
    fn write<T: cpal::Sample + cpal::FromSample<f32>>(
        &mut self,
        dst: &mut [T],
        channels: usize,
        device: u32,
        mode: u8,
    ) {
        let (rate, bits) = output_format(i32::from(mode));
        if self.mode != mode {
            self.renderer.on_change_sample_rate(rate);
            self.mode = mode;
            self.converter = Converter::default();
        }
        self.renderer.on_start_processing();
        for frame in dst.chunks_exact_mut(channels) {
            let f = self
                .converter
                .next(device, rate, bits, || self.renderer.process());
            if channels == 1 {
                frame[0] = T::from_sample((f.left + f.right) * 0.5);
            } else {
                frame[0] = T::from_sample(f.left);
                frame[1] = T::from_sample(f.right);
                frame[2..].fill(T::EQUILIBRIUM);
            }
        }
    }
}

pub(super) struct Output {
    stream: Option<Stream>,
    // Retain the renderer through a device disconnect. A stale callback
    // must never wait for the replacement stream.
    mixer: Option<Arc<Mutex<Mixer>>>,
    mode: Arc<AtomicU8>,
    disconnected: Arc<AtomicBool>,
    paused: bool,
    pause_unsupported: bool,
    retry_at: u64,
}

impl Backend for Output {
    type Settings = u8;
    type Error = anyhow::Error;

    fn setup(mode: u8) -> Result<(Self, u32)> {
        let (rate, _) = output_format(i32::from(mode));
        Ok((
            Self {
                stream: None,
                mixer: None,
                mode: Arc::new(AtomicU8::new(mode)),
                disconnected: Default::default(),
                paused: false,
                pause_unsupported: false,
                retry_at: 0,
            },
            rate,
        ))
    }

    fn start(&mut self, renderer: Renderer) -> Result<()> {
        self.mixer = Some(Arc::new(Mutex::new(Mixer {
            renderer,
            mode: self.mode.load(Ordering::Relaxed),
            converter: Default::default(),
        })));
        self.connect()
    }
}

impl Output {
    fn connect(&mut self) -> Result<()> {
        self.stream = None;
        let device = cpal::default_host()
            .default_output_device()
            .context("no default audio device")?;
        let config = device.default_output_config()?;
        let stream = match config.sample_format() {
            SampleFormat::F32 => self.build::<f32>(&device, &config)?,
            SampleFormat::F64 => self.build::<f64>(&device, &config)?,
            SampleFormat::I16 => self.build::<i16>(&device, &config)?,
            SampleFormat::U16 => self.build::<u16>(&device, &config)?,
            SampleFormat::I32 => self.build::<i32>(&device, &config)?,
            other => bail!("unsupported audio sample format {other:?}"),
        };
        stream.play()?;
        self.stream = Some(stream);
        self.pause_unsupported = false;
        self.paused = false;
        Ok(())
    }

    fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
        &self,
        device: &cpal::Device,
        config: &cpal::SupportedStreamConfig,
    ) -> Result<Stream> {
        let channels = usize::from(config.channels());
        let rate = config.sample_rate().0;
        anyhow::ensure!(channels > 0 && rate > 0, "invalid default audio format");
        let mixer = self.mixer.as_ref().context("missing mixer")?.clone();
        let mode = self.mode.clone();
        let lost = self.disconnected.clone();
        Ok(device.build_output_stream(
            &config.config(),
            move |output: &mut [T], _| {
                if let Ok(mut mixer) = mixer.try_lock() {
                    mixer.write(output, channels, rate, mode.load(Ordering::Relaxed));
                } else {
                    output.fill(T::EQUILIBRIUM);
                }
            },
            move |err| {
                if matches!(err, cpal::StreamError::DeviceNotAvailable) {
                    lost.store(true, Ordering::Relaxed);
                }
            },
            None,
        )?)
    }

    pub(super) fn set_mode(&self, mode: u8) {
        self.mode.store(mode, Ordering::Relaxed);
    }

    pub(super) fn run(&mut self, running: bool, now: u64) {
        if now >= self.retry_at && self.disconnected.swap(false, Ordering::Relaxed) {
            if self.connect().is_err() {
                self.retry_at = now.saturating_add(1000);
                self.disconnected.store(true, Ordering::Relaxed);
                return;
            }
        }
        let Some(stream) = self.stream.as_ref() else {
            return;
        };
        if running && self.paused {
            if stream.play().is_ok() {
                self.paused = false;
            } else {
                self.disconnected.store(true, Ordering::Relaxed);
            }
        } else if !running && !self.paused && !self.pause_unsupported {
            // Do not call a backend with no pause support on every idle frame.
            if stream.pause().is_ok() {
                self.paused = true;
            } else {
                self.pause_unsupported = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Pcm;
    use kira::{
        manager::{AudioManager, AudioManagerSettings},
        sound::static_sound::StaticSoundData,
    };

    // Run the production mixer on a memory sink, without opening CPAL.
    struct Sink(Option<Mixer>);
    impl Backend for Sink {
        type Settings = ();
        type Error = ();
        fn setup(_: ()) -> std::result::Result<(Self, u32), ()> {
            Ok((Self(None), 44100))
        }
        fn start(&mut self, renderer: Renderer) -> std::result::Result<(), ()> {
            self.0 = Some(Mixer {
                renderer,
                mode: 5,
                converter: Converter::default(),
            });
            Ok(())
        }
    }

    #[test]
    fn modes_run_at_the_logical_rate_and_keep_stereo_and_pcm_resolution() {
        for (mode, rate) in [11025, 11025, 22050, 22050, 44100, 44100, 48000, 48000]
            .into_iter()
            .enumerate()
        {
            let (hz, bits) = output_format(mode as i32);
            assert_eq!(hz, rate);
            let mut converter = Converter::default();
            let mut pulls = 0;
            for _ in 0..48000 {
                let value = converter.next(48000, hz, bits, || {
                    pulls += 1;
                    Frame::new(0.251, -0.501)
                });
                let target = if mode % 2 == 0 {
                    Frame::new(0.25, -0.5)
                } else {
                    Frame::new(8225. / 32768., -16417. / 32768.)
                };
                assert!((value.left - target.left).abs() < 0.00001);
                assert!((value.right - target.right).abs() < 0.00001);
            }
            assert_eq!(pulls, rate + 1);
        }
    }

    #[test]
    fn changing_the_live_primary_format_preserves_playback_and_duration() {
        let mut manager = AudioManager::<Sink>::new(AudioManagerSettings::default()).unwrap();
        let pcm = Pcm {
            rate: 48000,
            channels: 2,
            samples: [8225, -16417].repeat(48000),
            loop_start: None,
        };
        let sound = StaticSoundData::from_cursor(std::io::Cursor::new(pcm.to_wav())).unwrap();
        let _handle = manager.play(sound).unwrap();
        let mixer = manager.backend_mut().0.as_mut().unwrap();
        let mut buf = vec![0f32; 12000];
        for mode in 0..8 {
            mixer.write(&mut buf, 2, 48000, mode);
            let left = if mode % 2 == 0 { 0.25 } else { 8225. / 32768. };
            assert!((buf[5000] - left).abs() < 0.0001, "{mode}: {}", buf[5000]);
            assert!(buf[5001] < -0.49);
        }
        mixer.write(&mut buf, 2, 48000, 7);
        assert!(buf[100..].iter().all(|&s| s == 0.));
    }
}
