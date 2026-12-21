//! AVG32 MCI MPEG transport. Queue a packet batch, not the entire decoded movie.
use crate::buffer::PdtBuffer;
use crate::pdtmgr::{PdtManager, Rect};
use crate::sound::Sound;
use anyhow::{Context, Result, ensure};
use na_mpeg2_decoder::av::{
    MpegAudioPipeline, MpegAvEvent, MpegAvPipeline, MpegRgbaFrame as Frame,
};
use std::collections::VecDeque;

struct Stream {
    bytes: Vec<u8>,
    pipe: MpegAvPipeline,
    queue: VecDeque<Frame>,
    pos: usize,
    drained: bool,
}
impl Stream {
    fn new(bytes: Vec<u8>) -> Result<Self> {
        Ok(Self {
            bytes,
            pipe: MpegAvPipeline::new(),
            queue: VecDeque::new(),
            pos: 0,
            drained: false,
        })
    }
    fn rewind(&mut self) -> Result<()> {
        self.pipe = MpegAvPipeline::new();
        self.queue.clear();
        self.pos = 0;
        self.drained = false;
        Ok(())
    }
    fn next_frame(&mut self) -> Result<Option<Frame>> {
        while self.queue.is_empty() && !self.drained {
            let queue = &mut self.queue;
            let video = |ev| {
                if let MpegAvEvent::Video(f) = ev {
                    queue.push_back(f)
                }
            };
            if self.pos == self.bytes.len() {
                self.pipe.flush_with(video)?;
                self.drained = true;
            } else {
                let end = (self.pos + 8192).min(self.bytes.len());
                self.pipe
                    .push_with(&self.bytes[self.pos..end], None, video)?;
                self.pos = end;
            }
        }
        Ok(self.queue.pop_front())
    }
}
fn soundtrack(bytes: &[u8]) -> Result<Track> {
    let mut pipe = MpegAudioPipeline::new();
    let mut track = Track::default();
    let mut add = |chunk: na_mpeg2_decoder::av::MpegAudioF32| {
        track.append(
            chunk.sample_rate,
            chunk.channels,
            chunk
                .samples
                .into_iter()
                .map(|v| (v * 32768.).clamp(-32768., 32767.) as i16),
        );
    };
    for packet in bytes.chunks(32768) {
        pipe.push_with(packet, None, &mut add)?;
    }
    pipe.flush_with(add)?;
    ensure!(
        !track.invalid,
        "unsupported MPEG audio format change or PCM over budget"
    );
    Ok(track)
}

#[derive(Default)]
struct Track {
    rate: u32,
    channels: u16,
    pcm: Vec<u8>,
    invalid: bool,
}
impl Track {
    fn append(&mut self, rate: u32, channels: u16, samples: impl Iterator<Item = i16>) {
        if self.invalid {
            return;
        }
        if rate == 0
            || !(1..=2).contains(&channels)
            || (self.rate != 0 && (self.rate, self.channels) != (rate, channels))
        {
            self.invalid = true;
            return;
        }
        self.rate = rate;
        self.channels = channels;
        for sample in samples {
            if self.pcm.len() >= 64 * 1024 * 1024 {
                self.invalid = true;
                break;
            }
            self.pcm.extend_from_slice(&sample.to_le_bytes());
        }
    }
}
pub(crate) struct MpegPlayer {
    stream: Stream,
    pending: Option<Frame>,
    rect: Rect,
    base: u64,
    first: u64,
    last: u64,
    step: u64,
    looped: bool,
}
impl std::fmt::Debug for MpegPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MpegPlayer")
            .field("rect", &self.rect)
            .finish_non_exhaustive()
    }
}
impl MpegPlayer {
    pub fn start(
        bytes: Vec<u8>,
        rect: Rect,
        looped: bool,
        now: u64,
        gfx: &mut PdtManager,
        sound: &mut Sound,
    ) -> Result<Self> {
        let audio = soundtrack(&bytes)?;
        let mut stream = Stream::new(bytes)?;
        let frame = stream.next_frame()?.context("no MPEG video frames")?;
        let first = u64::try_from(frame.pts_ms).unwrap_or(0);
        let mut player = Self {
            stream,
            pending: Some(frame),
            rect,
            base: now,
            first,
            last: 0,
            step: 40,
            looped,
        };
        player.tick(gfx, now)?;
        if !audio.pcm.is_empty() {
            sound.movie_pcm(audio.rate, audio.channels, 16, &audio.pcm, looped);
        }
        Ok(player)
    }
    pub fn tick(&mut self, gfx: &mut PdtManager, now: u64) -> Result<bool> {
        if self.pending.is_none() {
            if now.saturating_sub(self.base) < self.last.saturating_add(self.step) {
                return Ok(true);
            }
            if !self.looped {
                return Ok(false);
            }
            self.stream.rewind()?;
            self.pending = Some(
                self.stream
                    .next_frame()?
                    .context("empty MPEG after rewind")?,
            );
            self.base = now;
            self.last = 0;
        }
        let frame = self.pending.as_ref().unwrap();
        let pts = u64::try_from(frame.pts_ms)
            .unwrap_or(0)
            .saturating_sub(self.first);
        if now.saturating_sub(self.base) < pts {
            return Ok(true);
        }
        if pts > self.last {
            self.step = pts - self.last;
        }
        self.last = pts;
        let (w, h) = (frame.width as usize, frame.height as usize);
        ensure!(
            w > 0
                && h > 0
                && w.checked_mul(h).and_then(|n| n.checked_mul(4)) == Some(frame.rgba.len()),
            "invalid MPEG surface"
        );
        let mut surface = PdtBuffer::new(w, h);
        for (dst, src) in surface
            .rgb
            .chunks_exact_mut(3)
            .zip(frame.rgba.chunks_exact(4))
        {
            dst.copy_from_slice(&src[..3]);
        }
        gfx.stretch_from(
            &surface,
            Rect::new(0, 0, w as i32 - 1, h as i32 - 1),
            self.rect,
            0,
        );
        self.pending = self.stream.next_frame()?;
        Ok(true)
    }
}
