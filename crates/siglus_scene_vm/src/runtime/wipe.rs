//! Timing helpers for original Siglus stage wipes.
//!
//! Scene rendering and WIPE composition are performed exclusively by the wgpu
//! render graph.  The only CPU-side work retained by the original engine is
//! construction of the small 8-bit grayscale mask textures in `wipe_mask`.

pub fn eased_progress(raw: f64, speed_mode: i32) -> f32 {
    let p = raw.clamp(0.0, 1.0);
    // Original progress is an integer in units of 1/65536. Mode 2
    // truncates the remaining distance before subtracting it.
    const UNIT: f64 = 65536.0;
    let ticks = match speed_mode {
        1 => (p * p * UNIT).trunc(),
        2 => UNIT - ((1.0 - p) * (1.0 - p) * UNIT).trunc(),
        3 => p * p * (3.0 - 2.0 * p) * UNIT,
        _ => (p * UNIT).trunc(),
    };
    (ticks / UNIT) as f32
}

#[cfg(test)]
mod tests {
    use super::eased_progress;

    #[test]
    fn endpoints_are_preserved_for_every_speed_mode() {
        for mode in 0..=3 {
            assert_eq!(eased_progress(0.0, mode), 0.0);
            assert_eq!(eased_progress(1.0, mode), 1.0);
        }
    }
}
