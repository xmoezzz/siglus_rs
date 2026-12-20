//! RealLive 2005: 44C5B0 dispatch, 4C24F0 load, 4C2640 sampling,
//! 4C26D0 cursor status and 4B0360 press/release agreement.
use crate::{
    Machine,
    input::{Button, InputEvent, Key},
    machine::LongOp,
};
use anyhow::{Result, ensure};

use crate::compression::word;
#[derive(Debug, Default)]
pub(crate) struct Area {
    data: Vec<u8>,
    width: usize,
    height: usize,
}
impl Area {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self> {
        let data = crate::compression::unpack_resource(bytes, 64 * 1024 * 1024)?;
        let width = word(&data, 8)?;
        let height = word(&data, 12)?;
        ensure!(
            width > 0
                && height > 0
                && width
                    .checked_mul(height)
                    .is_some_and(|len| len <= data.len().saturating_sub(288)),
            "invalid RealLive cursor area dimensions"
        );
        Ok(Self {
            data,
            width,
            height,
        })
    }
    fn sample(&self, (x, y): (i32, i32)) -> i32 {
        if self.data.is_empty() {
            return -3;
        }
        let (x, y) = ((x >> 1) as usize, (y >> 1) as usize);
        if x >= self.width || y >= self.height {
            return -1;
        }
        // The separate 256-byte table maps area numbers to host cursors.
        // CURSORAREA_GET returns the area number itself.
        i32::from(self.data[288 + y * self.width + x])
    }
}

pub(crate) fn current(m: &Machine, point: Option<(i32, i32)>) -> i32 {
    let area = &m.sys.ui.area;
    if area.data.is_empty() {
        return -3;
    }
    if point.is_none() && m.sys.remembered.get(&1602) == Some(&0) {
        return -2;
    }
    area.sample(point.unwrap_or(m.sys.input.mouse))
}

#[derive(Debug, Default)]
pub(crate) struct Wait {
    pressed: Option<i32>,
}
impl LongOp for Wait {
    fn name(&self) -> &'static str {
        "cursor area"
    }
    fn step(&mut self, m: &mut Machine) -> Result<bool> {
        let index = current(m, None);
        let choice = if index < -1 { 0 } else { index };
        for event in std::mem::take(&mut m.sys.input.events) {
            match event {
                InputEvent::Press(Button::Left) | InputEvent::KeyDown(Key::Enter | Key::Space) => {
                    self.pressed.get_or_insert(choice);
                }
                InputEvent::Release(Button::Left) | InputEvent::KeyUp(Key::Enter | Key::Space) => {
                    if self.pressed.take() == Some(choice) && choice >= 0 {
                        m.store = choice;
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}
