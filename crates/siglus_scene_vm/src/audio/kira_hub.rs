use std::fmt;

#[cfg(any(target_os = "horizon", target_os = "vita"))]
use super::switch_backend::SwitchBackend as DeviceBackend;
use anyhow::{Context, Result, anyhow};
use kira::Volume;
use kira::manager::backend::{Backend, Renderer, mock::{MockBackend, MockBackendSettings}};

enum PlatformBackend {
    Device(DeviceBackend),
    Pcm(MockBackend),
}

impl Backend for PlatformBackend {
    type Settings = bool;
    type Error = String;

    fn setup(host: bool) -> Result<(Self, u32), String> {
        if host {
            MockBackend::setup(MockBackendSettings { sample_rate: 48_000 })
                .map(|(b, rate)| (Self::Pcm(b), rate))
                .map_err(|e| format!("{e:?}"))
        } else {
            DeviceBackend::setup(Default::default())
                .map(|(b, rate)| (Self::Device(b), rate))
                .map_err(|e| format!("{e:?}"))
        }
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), String> {
        match self {
            Self::Device(b) => b.start(renderer).map_err(|e| format!("{e:?}")),
            Self::Pcm(b) => b.start(renderer).map_err(|e| format!("{e:?}")),
        }
    }
}

#[cfg(all(not(test), not(any(target_os = "horizon", target_os = "vita"))))]
use kira::manager::backend::DefaultBackend as DeviceBackend;
#[cfg(all(test, not(any(target_os = "horizon", target_os = "vita"))))]
use kira::manager::backend::mock::MockBackend as DeviceBackend;
use kira::manager::{AudioManager, AudioManagerSettings};
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
#[cfg(not(target_arch = "wasm32"))]
use kira::sound::streaming::{StreamingSoundData, StreamingSoundHandle};
use kira::track::{TrackBuilder, TrackHandle};
use kira::tween::Tween;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Bgm,
    Se,
    Pcm,
    Koe,
    Mov,
}

/// Shared Kira backend.
///
/// Kira 0.9 uses `AudioManager::play` plus `StaticSoundData::output_destination(&track)`.
/// We keep one sub-track per Siglus category (BGM/SE/PCM).
pub struct AudioHub {
    host_output: bool,
    manager: Option<AudioManager<PlatformBackend>>,
    bgm: Option<TrackHandle>,
    se: Option<TrackHandle>,
    pcm: Option<TrackHandle>,
    koe: Option<TrackHandle>,
    mov: Option<TrackHandle>,
    bgm_base: u8,
    se_base: u8,
    pcm_base: u8,
    koe_base: u8,
    mov_base: u8,
    bgm_master: u8,
    se_master: u8,
    pcm_master: u8,
    koe_master: u8,
    mov_master: u8,
}

// The mock has no device callback. Drain queued stop commands before dropping
// the manager so the decoder thread releases its stream, just as on a device.
#[cfg(all(test, not(any(target_os = "horizon", target_os = "vita"))))]
impl Drop for AudioHub {
    fn drop(&mut self) {
        if let Some(manager) = self.manager.as_mut() {
            let backend = match manager.backend_mut() {
                PlatformBackend::Device(b) | PlatformBackend::Pcm(b) => b,
            };
            backend.on_start_processing();
            let _ = backend.process();
        }
    }
}

impl fmt::Debug for AudioHub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioHub")
            .field("enabled", &self.manager.is_some())
            .finish()
    }
}

impl Default for AudioHub {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioHub {
    pub fn new() -> Self {
        Self::with_output(cfg!(all(feature = "embedded", not(feature = "device-audio"))))
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::with_output(self.host_output);
    }

    /// Pull one stereo pair per output frame without touching a device.
    pub fn render_host_pcm(&mut self, output: &mut [[f32; 2]]) -> Result<()> {
        let manager = self.manager.as_mut().context("audio mixer unavailable")?;
        let PlatformBackend::Pcm(mixer) = manager.backend_mut() else {
            anyhow::bail!("audio is routed to a platform device");
        };
        mixer.on_start_processing();
        for pair in output {
            let frame = mixer.process();
            *pair = [frame.left, frame.right];
        }
        Ok(())
    }

    pub(crate) fn with_output(host_output: bool) -> Self {
        // Replays on the virtual clock run silent: waits on a playing sound
        // would otherwise end by the device's real playback time.
        let manager = if !host_output && cfg!(feature = "virtual-clock")
            && !cfg!(all(
                test,
                not(any(target_os = "horizon", target_os = "vita"))
            )) {
            Err(anyhow!("virtual clock: audio off"))
        } else {
            AudioManager::<PlatformBackend>::new(AudioManagerSettings { backend_settings: host_output, ..Default::default() })
                .map_err(|e| anyhow!("{e:?}"))
        };
        match manager {
            Ok(mut manager) => {
                let bgm = manager.add_sub_track(TrackBuilder::default()).ok();
                let se = manager.add_sub_track(TrackBuilder::default()).ok();
                let pcm = manager.add_sub_track(TrackBuilder::default()).ok();
                let koe = manager.add_sub_track(TrackBuilder::default()).ok();
                let mov = manager.add_sub_track(TrackBuilder::default()).ok();
                Self {
                    host_output,
                    manager: Some(manager),
                    bgm,
                    se,
                    pcm,
                    koe,
                    mov,
                    bgm_base: 255,
                    se_base: 255,
                    pcm_base: 255,
                    koe_base: 255,
                    mov_base: 255,
                    bgm_master: 255,
                    se_master: 255,
                    pcm_master: 255,
                    koe_master: 255,
                    mov_master: 255,
                }
            }
            Err(e) => {
                eprintln!("kira init failed, audio disabled: {:#}", e);
                Self {
                    host_output,
                    manager: None,
                    bgm: None,
                    se: None,
                    pcm: None,
                    koe: None,
                    mov: None,
                    bgm_base: 255,
                    se_base: 255,
                    pcm_base: 255,
                    koe_base: 255,
                    mov_base: 255,
                    bgm_master: 255,
                    se_master: 255,
                    pcm_master: 255,
                    koe_master: 255,
                    mov_master: 255,
                }
            }
        }
    }

    pub(crate) fn uses_host_output(&self) -> bool {
        self.host_output
    }

    pub fn is_enabled(&self) -> bool {
        self.manager.is_some()
    }

    fn track_ref(&self, kind: TrackKind) -> Option<&TrackHandle> {
        match kind {
            TrackKind::Bgm => self.bgm.as_ref(),
            TrackKind::Se => self.se.as_ref(),
            TrackKind::Pcm => self.pcm.as_ref(),
            TrackKind::Koe => self.koe.as_ref(),
            TrackKind::Mov => self.mov.as_ref(),
        }
    }

    fn track_mut(&mut self, kind: TrackKind) -> Option<&mut TrackHandle> {
        match kind {
            TrackKind::Bgm => self.bgm.as_mut(),
            TrackKind::Se => self.se.as_mut(),
            TrackKind::Pcm => self.pcm.as_mut(),
            TrackKind::Koe => self.koe.as_mut(),
            TrackKind::Mov => self.mov.as_mut(),
        }
    }

    fn track_base_mut(&mut self, kind: TrackKind) -> &mut u8 {
        match kind {
            TrackKind::Bgm => &mut self.bgm_base,
            TrackKind::Se => &mut self.se_base,
            TrackKind::Pcm => &mut self.pcm_base,
            TrackKind::Koe => &mut self.koe_base,
            TrackKind::Mov => &mut self.mov_base,
        }
    }

    fn track_master_mut(&mut self, kind: TrackKind) -> &mut u8 {
        match kind {
            TrackKind::Bgm => &mut self.bgm_master,
            TrackKind::Se => &mut self.se_master,
            TrackKind::Pcm => &mut self.pcm_master,
            TrackKind::Koe => &mut self.koe_master,
            TrackKind::Mov => &mut self.mov_master,
        }
    }

    fn track_base(&self, kind: TrackKind) -> u8 {
        match kind {
            TrackKind::Bgm => self.bgm_base,
            TrackKind::Se => self.se_base,
            TrackKind::Pcm => self.pcm_base,
            TrackKind::Koe => self.koe_base,
            TrackKind::Mov => self.mov_base,
        }
    }

    fn track_master(&self, kind: TrackKind) -> u8 {
        match kind {
            TrackKind::Bgm => self.bgm_master,
            TrackKind::Se => self.se_master,
            TrackKind::Pcm => self.pcm_master,
            TrackKind::Koe => self.koe_master,
            TrackKind::Mov => self.mov_master,
        }
    }

    fn apply_track_volume(&mut self, kind: TrackKind) {
        let base = self.track_base(kind) as f64 / 255.0;
        let master = self.track_master(kind) as f64 / 255.0;
        let amp = base * master;
        let Some(track) = self.track_mut(kind) else {
            return;
        };
        track.set_volume(Volume::Amplitude(amp), Tween::default());
    }

    fn apply_track_volume_fade(&mut self, kind: TrackKind, fade_ms: i64) {
        let base = self.track_base(kind) as f64 / 255.0;
        let master = self.track_master(kind) as f64 / 255.0;
        let amp = base * master;
        let Some(track) = self.track_mut(kind) else {
            return;
        };
        let tween = if fade_ms > 0 {
            Tween {
                duration: std::time::Duration::from_millis(fade_ms as u64),
                ..Tween::default()
            }
        } else {
            Tween::default()
        };
        track.set_volume(Volume::Amplitude(amp), tween);
    }

    pub fn play_static(
        &mut self,
        kind: TrackKind,
        data: StaticSoundData,
    ) -> Result<StaticSoundHandle> {
        // Decide output destination before taking a mutable borrow of the manager.
        let data = if let Some(track) = self.track_ref(kind) {
            data.output_destination(track)
        } else {
            data
        };

        let manager = self
            .manager
            .as_mut()
            .ok_or_else(|| anyhow!("audio disabled"))?;

        manager.play(data).context("kira: play static sound")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn play_streaming<E: Send + 'static>(
        &mut self,
        kind: TrackKind,
        data: StreamingSoundData<E>,
    ) -> Result<StreamingSoundHandle<E>> {
        let data = if let Some(track) = self.track_ref(kind) {
            data.output_destination(track)
        } else {
            data
        };
        let manager = self
            .manager
            .as_mut()
            .ok_or_else(|| anyhow!("audio disabled"))?;
        manager
            .play(data)
            .map_err(|_| anyhow!("kira: play streaming sound failed"))
    }

    pub fn set_track_volume_raw(&mut self, kind: TrackKind, volume_raw: u8) {
        let slot = self.track_base_mut(kind);
        if *slot == volume_raw {
            return;
        }
        *slot = volume_raw;
        self.apply_track_volume(kind);
    }

    pub fn set_track_master_volume_raw(&mut self, kind: TrackKind, volume_raw: u8) {
        let slot = self.track_master_mut(kind);
        if *slot == volume_raw {
            return;
        }
        *slot = volume_raw;
        self.apply_track_volume(kind);
    }

    pub fn set_track_volume_raw_fade(&mut self, kind: TrackKind, volume_raw: u8, fade_ms: i64) {
        *self.track_base_mut(kind) = volume_raw;
        self.apply_track_volume_fade(kind, fade_ms);
    }
}
