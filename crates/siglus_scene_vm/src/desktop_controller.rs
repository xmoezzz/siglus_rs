//! Desktop event source. A blocking reader wakes even a sleeping winit loop.
use gilrs::{Axis, Button, EventType};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use winit::event_loop::EventLoopProxy;

fn index(button: Button) -> Option<usize> {
    use Button::*;
    Some(match button {
        South => 0,
        East => 1,
        West => 2,
        North => 3,
        LeftThumb => 4,
        RightThumb => 5,
        LeftTrigger => 6,
        RightTrigger => 7,
        LeftTrigger2 => 8,
        RightTrigger2 => 9,
        Start => 10,
        Select => 11,
        DPadLeft => 12,
        DPadUp => 13,
        DPadRight => 14,
        DPadDown => 15,
        Mode => 24,
        C => 25,
        Z => 26,
        _ => return None,
    })
}

#[derive(Default)]
struct Pads(HashMap<usize, u32>);

impl Pads {
    fn update(&mut self, id: usize, event: EventType) -> impl Iterator<Item = (usize, bool)> {
        let before = self.0.values().fold(0, |all, state| all | state);
        match event {
            EventType::Disconnected => {
                self.0.remove(&id);
            }
            EventType::ButtonPressed(button, _) | EventType::ButtonReleased(button, _) => {
                if let Some(raw) = index(button) {
                    let mask = self.0.entry(id).or_default();
                    if matches!(event, EventType::ButtonPressed(..)) {
                        *mask |= 1 << raw;
                    } else {
                        *mask &= !(1 << raw);
                    }
                }
            }
            EventType::AxisChanged(axis, value, _) => {
                // gilrs applies the controller's dead zone before dispatch.
                let directions = match axis {
                    Axis::LeftStickX => Some((16, 18)),
                    Axis::LeftStickY => Some((19, 17)),
                    Axis::RightStickX => Some((20, 22)),
                    Axis::RightStickY => Some((23, 21)),
                    _ => None,
                };
                if let Some((neg, pos)) = directions {
                    let mask = self.0.entry(id).or_default();
                    *mask &= !((1 << neg) | (1 << pos));
                    if value < 0.0 {
                        *mask |= 1 << neg;
                    }
                    if value > 0.0 {
                        *mask |= 1 << pos;
                    }
                }
            }
            _ => {}
        }
        let after = self.0.values().fold(0, |all, state| all | state);
        (0..u32::BITS as usize).filter_map(move |raw| {
            let bit = 1 << raw;
            ((before ^ after) & bit != 0).then_some((raw, after & bit != 0))
        })
    }
}

fn open_source() -> Option<gilrs::Gilrs> {
    gilrs::Gilrs::new()
        .map_err(|err| log::warn!("Controller input unavailable: {err}"))
        .ok()
}

// The launcher pumps every frame and can destroy and recreate its host.
// Keep the source scoped to its window instead of detaching a reader thread.
#[derive(Default)]
pub(crate) struct PollingPads {
    state: Pads,
    source: Option<gilrs::Gilrs>,
}

impl PollingPads {
    pub(crate) fn new() -> Self {
        Self {
            state: Pads::default(),
            source: open_source(),
        }
    }

    pub(crate) fn is_available(&self) -> bool {
        self.source.is_some()
    }

    pub(crate) fn poll(&mut self, host: &mut crate::host::SiglusHost, active: bool) -> bool {
        let Some(source) = self.source.as_mut() else {
            return false;
        };
        let mut delivered = false;
        while let Some(event) = source.next_event() {
            for (raw, down) in self.state.update(event.id.into(), event.event) {
                if active || !down {
                    host.controller_button(raw, down, false);
                    delivered = true;
                }
            }
        }
        delivered
    }
}

pub fn listen(proxy: EventLoopProxy) -> Receiver<(usize, bool)> {
    let (tx, rx) = mpsc::channel();
    let result = std::thread::Builder::new()
        .name("controller".into())
        .spawn(move || {
            let mut pads = Pads::default();
            let Some(mut source) = open_source() else {
                return;
            };
            while let Some(event) = source.next_event_blocking(None) {
                for edge in pads.update(event.id.into(), event.event) {
                    if tx.send(edge).is_err() {
                        return;
                    }
                    proxy.wake_up();
                }
            }
        });
    if let Err(err) = result {
        log::warn!("Cannot start controller reader: {err}");
    }
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disconnect_releases_only_the_last_owner() {
        assert_eq!(index(Button::West), Some(2));
        let mut pads = Pads::default();
        pads.0.insert(0, 3);
        pads.0.insert(1, 1);
        assert_eq!(
            pads.update(0, EventType::Disconnected).collect::<Vec<_>>(),
            [(1, false)]
        );
        assert_eq!(
            pads.update(1, EventType::Disconnected).collect::<Vec<_>>(),
            [(0, false)]
        );
    }
}
