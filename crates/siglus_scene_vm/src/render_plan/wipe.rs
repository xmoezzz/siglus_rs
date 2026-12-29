//! Per-draw constants shared by the desktop, Switch and Vita wipe shaders.
//! See eng_disp_wipe.cpp and the corresponding shader.cfx preshaders.

use std::cell::Cell;

pub(super) fn raster(kind: i32, opt: &[f32; 16], p: f32) -> [f32; 4] {
    let cross = kind == 220;
    let t = if !cross && opt[4] != 0.0 { 1.0 - p } else { p };
    // Only the envelope folds at the midpoint. Phase follows the original time.
    let distance = if cross { (2.0 * p - 1.0).abs() } else { t };
    let amplitude = if distance == 0.0 {
        // Neither warped texture contributes at this point.
        0.0
    } else {
        1.0 - ((distance * 100.0).log10() + 1.0) / 3.0
    };
    let (old, new) = if cross {
        (
            (2.0 - 4.0 * p).clamp(0.0, 1.0),
            (4.0 * p - 2.0).clamp(0.0, 1.0),
        )
    } else {
        (1.0 - t, t)
    };
    // The original shader uses the literal 3.14 for both sine terms.
    #[allow(clippy::approx_constant)]
    let phase = 3.14 * t * opt[3];
    [phase, amplitude, old, new]
}

pub(super) fn mosaic(kind: i32, opt: &[f32; 16], p: f32) -> [f32; 4] {
    // Horizontal cell sizes in ten-thousandths of the image width.
    const END: [f32; 10] = [
        250., 400., 600., 800., 1000., 1500., 2000., 3000., 4000., 5000.,
    ];
    let level = opt[0].clamp(0.0, 9.0) as usize;
    let start = 10.0 * (level + 1) as f32;
    let end = END[level];
    let (size, old, opacity) = if kind == 230 {
        let step = (p * 50.0).trunc() / 50.0;
        let t = if step < 0.95 {
            (step * 65536.0).trunc() / 65536.0
        } else {
            p
        };
        let ramp = 2.0 * t.min(1.0 - t);
        ((start + ramp * ramp * (end - start)).trunc(), p < 0.5, 1.0)
    } else {
        let old = opt[1] == 0.0;
        let step = (p * 25.0).trunc() / 25.0;
        let t = if old {
            step
        } else if step < 0.95 {
            1.0 - step
        } else {
            1.0 - p
        };
        (
            start + t * (end - start),
            old,
            if old { 1.0 - p } else { p },
        )
    };
    [
        size / 10000.0,
        if old { 1.0 } else { 0.0 },
        (opacity * 255.0).trunc() / 255.0,
        0.0,
    ]
}

fn envelope(kind: f32, p: f32) -> f32 {
    match kind as i32 {
        0 => 1.0 - p,
        10 => p,
        _ => {
            let peak = kind / 10.0;
            if p < peak {
                p / peak
            } else {
                (1.0 - p) / (1.0 - peak)
            }
        }
    }
}

// Use the Windows rand() recurrence for visual jitter without advancing
// the script RNG or changing the stable seed of generated wipe masks.
fn quake_coordinate(extent: f32) -> f32 {
    thread_local! {
        static STATE: Cell<u32> = const { Cell::new(1) };
    }
    let next = STATE.get().wrapping_mul(214013).wrapping_add(2531011);
    STATE.set(next);
    let value = (next >> 16) & 0x7fff;
    (value % extent as u32) as f32 / extent
}

pub(super) fn blur(kind: i32, opt: &[f32; 16], p: f32, [w, h]: [f32; 2]) -> [f32; 4] {
    let (x, y, i) = if kind <= 241 {
        (opt[0] / w, opt[1] / h, 2)
    } else {
        (quake_coordinate(w), quake_coordinate(h), 0)
    };
    let tr = (255.0 * envelope(opt[i], p)).trunc();
    let alpha = if opt[i + 1] != 0.0 { 255.0 - tr } else { tr };
    let power = envelope(opt[i + 2], p);
    let power = if opt[i + 3] != 0.0 {
        1.0 - power
    } else {
        power
    };
    [x, y, power * opt[i + 4] / w, alpha / 255.0]
}
