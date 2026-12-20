//! Software equivalent of the two cursor handles per pattern (Max
//! 448EC0, 449110, 448A50). The pointer is presentation-only. It never
//! becomes a DC, a transition source or part of a save thumbnail.

use crate::{surface::Surface, system::System};

#[derive(Default)]
pub(crate) struct Pointer {
    selected: Option<i32>,
    strip: Option<Strip>,
}

struct Strip {
    pixels: Surface,
    hotspot: (i32, i32),
    count: u64,
    period: u64,
    start: u64,
}

impl Strip {
    fn load(sys: &mut System, id: i32) -> Option<Self> {
        if !(0..64).contains(&id) {
            return None;
        }
        let key = format!("MOUSE_CURSOR.{id:03}");
        let name = sys.gameexe.str(&format!("{key}.NAME"))?.to_owned();
        let count = sys.gameexe.int_or(&format!("{key}.CONT"), 1).clamp(1, 32);
        let period = sys.gameexe.int_or(&format!("{key}.SPEED"), 0).max(0) as u64;
        let image = crate::textout::load_named(sys, &name)?;
        let src = &image.surface;
        if src.width < 8 + 32 * count || src.height < 40 {
            return None;
        }
        let hotspot = (0..1024)
            .find_map(|i| {
                let (x, y) = (i % 32, i / 32);
                let [r, g, b, _] = src.pixel(8 + x, 48 + y);
                (u32::from(r) + u32::from(g) + u32::from(b) >= 255).then_some((x, y))
            })
            .unwrap_or_default();
        let key = src.pixel(0, 0);
        let mut pixels = Surface::new(32 * count, 32);
        for y in 0..32 {
            for x in 0..pixels.width {
                let mut p = src.pixel(x + 8, y + 8);
                if p[..3] == key[..3] || p[3] < 128 {
                    p = [0; 4];
                }
                let i = ((y * pixels.width + x) * 4) as usize;
                pixels.rgba[i..i + 4].copy_from_slice(&p);
            }
        }
        Some(Self {
            pixels,
            count: count as u64,
            hotspot,
            period,
            start: sys.now(),
        })
    }

    fn draw(&self, sys: &System, frame: &mut Surface) {
        let pattern = match self.period {
            0 => 0,
            period => sys.now().saturating_sub(self.start) % period * self.count / period,
        } as i32;
        let (mx, my) = sys.input.mouse;
        for y in 0..32 {
            for x in 0..32 {
                let tx = mx.saturating_add(x - self.hotspot.0);
                let ty = my.saturating_add(y - self.hotspot.1);
                if !frame.rect().contains(tx, ty) {
                    continue;
                }
                let [r, g, b, a] = self.pixels.pixel(pattern * 32 + x, y);
                if a == 0 {
                    continue;
                }
                let rgb = if sys.settings.cursor_mono {
                    let light = 30 * u32::from(r) + 59 * u32::from(g) + 11 * u32::from(b);
                    [if light >= 12700 { 255 } else { 0 }; 3]
                } else {
                    [r, g, b]
                };
                let at = ((ty * frame.width + tx) * 4) as usize;
                frame.rgba[at..at + 3].copy_from_slice(&rgb);
                frame.rgba[at + 3] = 255;
            }
        }
    }
}

impl Pointer {
    pub fn draw(&mut self, sys: &mut System, frame: &mut Surface) {
        let id = sys.mouse_cursor;
        if self.selected != Some(id) {
            self.selected = Some(id);
            self.strip = Strip::load(sys, id);
        }
        if sys.cursor_visible
            && let Some(strip) = &self.strip
        {
            strip.draw(sys, frame);
        }
    }

    pub fn uses_host_arrow(&self, sys: &System) -> bool {
        sys.cursor_visible && (self.selected != Some(sys.mouse_cursor) || self.strip.is_none())
    }
}
