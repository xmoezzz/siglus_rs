//! Voice time compression in Max 20111129 (487640, 4B3190). Keep the
//! sample clock unchanged: cut sections at waveform matches and overlap
//! their neighbours. Both the mixer and koeWait see the shortened clip.

use super::{Pcm, Settings, VoiceRequest};

pub(super) fn prepare(pcm: &mut Pcm, settings: &Settings, request: VoiceRequest) {
    let (mode, gain) = match request {
        VoiceRequest::Replay(_) => (2, 255),
        VoiceRequest::Normal(control) | VoiceRequest::Forced(control) => (
            usize::from(settings.auto_mode),
            settings
                .koe_control_volume
                .get(control as usize)
                .copied()
                .unwrap_or(255),
        ),
    };
    let rate = pcm.rate as usize;
    let percent = settings.koe_speed_percent.clamp(100, 300) as usize;
    if settings.koe_speed_enabled[mode]
        && percent > 100
        && pcm.channels == 1
        && rate / 80 > 10
        && pcm.samples.len() >= rate / 10
    {
        pcm.samples = compress(&pcm.samples, rate, percent);
    }
    // This gain is latched when playback starts. Channel and master ramps
    // continue to operate independently on the mixer handle.
    if gain != 255 {
        for sample in &mut pcm.samples {
            *sample = (i32::from(*sample) * i32::from(gain) / 255) as i16;
        }
    }
}

fn trend(data: &[i16], at: usize) -> i32 {
    let mut votes: i32 = 0;
    for &sample in data[..at].iter().rev().take(10) {
        votes += (i32::from(sample) - i32::from(data[at])).signum();
        if votes.abs() >= 3 {
            return votes.signum();
        }
    }
    0
}

// 4B2BC0 searches backwards first. Prefer a match on the continuation
// side of the last sample, then relax the slope condition.
fn align(input: &[i16], pos: usize, output: &[i16], radius: usize) -> usize {
    let Some(&reference) = output.last() else {
        return pos;
    };
    let slope = trend(output, output.len() - 1);
    for wanted in [slope, 0] {
        for direction in [-1isize, 1] {
            let mut best = None;
            for distance in 0..radius {
                let Some(i) = pos.checked_add_signed(direction * distance as isize) else {
                    break;
                };
                let Some(&sample) = input.get(i) else { break };
                if wanted != 0 && trend(input, i) != wanted {
                    continue;
                }
                let delta = i32::from(sample) - i32::from(reference);
                let rank = (delta * wanted > 0, delta.abs());
                if best.is_none_or(|(score, _)| rank < score) {
                    best = Some((rank, i));
                    if delta.abs() <= 100 {
                        break;
                    }
                }
            }
            if let Some((_, i)) = best {
                return i;
            }
        }
    }
    pos
}

// 4B2CA0: a quiet endpoint in the last eleven samples, refined within
// the same half-wave. Equal minima favour the forward search.
fn block_len(data: &[i16], nominal: usize) -> usize {
    if data.len() <= nominal {
        return data.len();
    }
    let end = (nominal - 11..nominal)
        .rev()
        .min_by_key(|&i| data[i].unsigned_abs())
        .unwrap();
    let mut best = end;
    for direction in [1isize, -1] {
        for offset in 1..(end + 1) / 4 {
            let index = end.wrapping_add_signed(direction * offset as isize);
            let Some(&sample) = data.get(index) else {
                break;
            };
            if (sample < 0) != (data[end] < 0) {
                break;
            }
            if sample.unsigned_abs() < data[best].unsigned_abs() {
                best = index;
            }
            if sample == 0 {
                break;
            }
        }
    }
    best + 1
}

fn clip(value: i32) -> i16 {
    value.clamp(-32760, 32760) as i16
}

// 4B2790 / 4B25F0: remove the step at the splice, then crossfade the
// discarded source margins with the tapered samples on either side.
fn join(
    out: &mut [i16],
    mid: usize,
    prev_len: usize,
    input: &[i16],
    prev_end: usize,
    start: usize,
    overlap: usize,
) {
    let delta = (i32::from(out[mid]) - i32::from(out[mid - 1])) >> 1;
    let len = out.len() - mid;
    for (i, sample) in out[mid - prev_len..mid].iter_mut().rev().enumerate() {
        let offset = (delta as f64 / prev_len as f64 * (prev_len - i) as f64) as i32;
        if offset == 0 {
            break;
        }
        *sample = clip(i32::from(*sample) + offset);
    }
    for (i, sample) in out[mid..].iter_mut().enumerate() {
        let offset = (delta as f64 / len as f64 * (len - i) as f64) as i32;
        if offset == 0 {
            break;
        }
        *sample = clip(i32::from(*sample) - offset);
    }
    let left = overlap.min(mid).min(start);
    let right = overlap.min(input.len() - prev_end);
    if left + right <= 1 {
        return;
    }
    let width = (left + right - 1) as f64;
    for (t, sample) in out[mid - left..mid + right.min(len)].iter_mut().enumerate() {
        let (a, b) = if t < left {
            (*sample, clip(i32::from(input[start - left + t]) - delta))
        } else {
            (
                clip(i32::from(input[prev_end + (t - left)]) + delta),
                *sample,
            )
        };
        *sample = clip(
            (f64::from(b) / width * t as f64 + f64::from(a) / width * (width - t as f64)) as i32,
        );
    }
}

fn compress(input: &[i16], rate: usize, percent: usize) -> Vec<i16> {
    let chunk = rate / 80;
    let skip = chunk * (percent - 100) / 100;
    let mut out = Vec::with_capacity(input.len());
    let (mut pos, mut prev_end, mut prev_len) = (0, 0, 0);
    while pos < input.len() && out.len() < input.len() {
        let start = align(input, pos, &out, chunk / 4);
        let len = block_len(&input[start..], chunk).min(input.len() - out.len());
        let mid = out.len();
        out.extend_from_slice(&input[start..start + len]);
        if mid > 0 {
            join(&mut out, mid, prev_len, input, prev_end, start, rate / 110);
        }
        prev_len = len;
        prev_end = start + len;
        pos = prev_end + skip;
    }
    if out.len() >= 100 {
        for (i, sample) in out.iter_mut().rev().take(100).enumerate() {
            *sample = (i32::from(*sample) * (i + 1) as i32 / 100) as i16;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice() -> Pcm {
        Pcm {
            rate: 8000,
            channels: 1,
            samples: vec![20000; 8000],
            loop_start: None,
        }
    }

    #[test]
    fn control_volume_and_speed_use_independent_modes_and_change_the_pcm_clock() {
        let mut settings = Settings::from_gameexe(&Default::default());
        settings.koe_control_volume[7] = 51;
        settings.koe_speed_enabled = [true, false, true];
        let mut normal = voice();
        prepare(&mut normal, &settings, VoiceRequest::Normal(7));
        assert_eq!(
            (normal.rate, normal.frames(), normal.duration_ms()),
            (8000, 4000, 500)
        );
        assert_eq!((normal.samples[0], normal.samples[3999]), (4000, 40));
        settings.auto_mode = true;
        let mut forced = voice();
        prepare(&mut forced, &settings, VoiceRequest::Forced(7));
        assert_eq!(forced.samples, vec![4000; 8000]);
        let mut replay = voice();
        prepare(&mut replay, &settings, VoiceRequest::Replay(2));
        assert_eq!(
            (
                replay.duration_ms(),
                replay.samples[0],
                replay.samples[3999]
            ),
            (500, 20000, 200)
        );
        settings.koe_speed_enabled = [false, true, false];
        let mut auto = voice();
        prepare(&mut auto, &settings, VoiceRequest::Normal(-1));
        assert_eq!(auto, replay);
        let mut replay = voice();
        prepare(&mut replay, &settings, VoiceRequest::Replay(2));
        assert_eq!(replay, voice());
    }

    #[test]
    fn short_and_stereo_voices_retain_samples_and_splices_follow_waveform() {
        let mut settings = Settings::from_gameexe(&Default::default());
        settings.koe_speed_enabled = [true; 3];
        for (n, channels) in [(799, 1), (8000, 2)] {
            let mut pcm = voice();
            pcm.channels = channels;
            pcm.samples.truncate(n);
            let before = pcm.clone();
            prepare(&mut pcm, &settings, VoiceRequest::Normal(64));
            assert_eq!(pcm, before);
        }
        let mut samples = vec![1000; 400];
        samples[96] = 0;
        assert_eq!(block_len(&samples, 100), 97);
        samples[190] = 100;
        assert_eq!(align(&samples, 200, &[0; 12], 25), 190);
        let mut out = vec![-16000, -16000, 16000, 16000];
        join(
            &mut out,
            2,
            2,
            &[-16000, -16000, -16000, -16000, 16000, 16000, 16000, 16000],
            2,
            6,
            2,
        );
        assert_eq!(out, [-8000, 0, 0, 8000]);
    }
}
