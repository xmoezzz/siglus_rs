//! Controller compatibility actions are separate from the script's raw KEY array.
use super::CommandContext;
use super::input::{JOYPAD_KEY_COUNT, VmKey, VmMouseButton};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Key(VmKey),
    Pointer,
    Raw,
}

#[derive(Default)]
pub(super) struct Bindings {
    held: [Option<Action>; JOYPAD_KEY_COUNT],
    consumed: std::collections::HashSet<VmKey>,
    shared_with_keyboard: std::collections::HashSet<VmKey>,
}

fn action(button: usize, pointer: bool) -> Action {
    Action::Key(match button {
        0 if pointer => return Action::Pointer,
        0 => VmKey::Enter,
        1 | 10 => VmKey::Escape,
        2 | 9 => VmKey::Space,
        3 | 11 => VmKey::Tab,
        6 => VmKey::Shift,
        7 | 8 => VmKey::Control,
        12 | 16 => VmKey::ArrowLeft,
        13 | 17 => VmKey::ArrowUp,
        14 | 18 => VmKey::ArrowRight,
        15 | 19 => VmKey::ArrowDown,
        _ => return Action::Raw,
    })
}

impl Bindings {
    pub(super) fn keyboard_event(&mut self, key: VmKey, down: bool) -> bool {
        if !self.held.contains(&Some(Action::Key(key))) || self.consumed.contains(&key) {
            return false;
        }
        if down {
            self.shared_with_keyboard.insert(key);
        } else {
            self.shared_with_keyboard.remove(&key);
        }
        true
    }
}

impl CommandContext {
    /// Keep a press paired with its original release even across a settings change.
    pub fn controller_button(&mut self, raw: usize, down: bool, pointer: bool) {
        let Some(slot) = self.controller.held.get_mut(raw) else {
            return;
        };
        if down == slot.is_some() {
            return;
        }
        let binding = if down {
            action(
                self.globals.syscom.original_config.joypad_index(raw),
                pointer,
            )
        } else {
            slot.take().unwrap()
        };
        // D-pad and stick directions (and some shortcuts) can share a key.
        if !self.controller.held.contains(&Some(binding)) {
            match binding {
                Action::Key(key) if down => {
                    if self.input.is_key_down(key) {
                        self.controller.shared_with_keyboard.insert(key);
                    } else if self.on_compatibility_key_down(key) {
                        self.controller.consumed.insert(key);
                    }
                }
                Action::Key(key) => {
                    if !self.controller.consumed.remove(&key)
                        && !self.controller.shared_with_keyboard.remove(&key)
                    {
                        self.on_key_up(key);
                    }
                }
                Action::Pointer if down => self.on_mouse_down(VmMouseButton::Left),
                Action::Pointer => self.on_mouse_up(VmMouseButton::Left),
                Action::Raw => {}
            }
        }
        if down {
            self.controller.held[raw] = Some(binding);
        }
        self.on_joypad_button(raw, down);
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn controller_pointer_down(&self) -> bool {
        self.controller.held.contains(&Some(Action::Pointer))
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn cancel_controller_pointer(&mut self) {
        if self.controller_pointer_down() {
            for slot in &mut self.controller.held {
                if *slot == Some(Action::Pointer) {
                    *slot = Some(Action::Raw);
                }
            }
            self.on_mouse_up(VmMouseButton::Left);
        }
    }

    pub fn release_controller(&mut self) {
        for raw in 0..JOYPAD_KEY_COUNT {
            if self.controller.held[raw].is_some() {
                self.controller_button(raw, false, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_and_keyboard_can_share_ctrl_without_releasing_each_other() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        ctx.on_key_down(VmKey::Control);
        ctx.controller_button(7, true, false);
        ctx.on_key_up(VmKey::Control);
        assert!(ctx.input.is_key_down(VmKey::Control));
        ctx.controller_button(7, false, false);
        assert!(!ctx.input.is_key_down(VmKey::Control));
        ctx.controller_button(7, true, false);
        ctx.on_key_down(VmKey::Control);
        ctx.release_controller();
        assert!(ctx.input.is_key_down(VmKey::Control));
        ctx.on_key_up(VmKey::Control);
        assert!(!ctx.input.is_key_down(VmKey::Control));
    }

    #[test]
    fn controller_remaps_shortcuts_once_and_keeps_release_ownership() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        ctx.globals.syscom.original_config.joypad_swap_ab = true;
        ctx.globals.syscom.original_config.joypad_swap_xy = true;
        ctx.controller_button(1, true, false);
        assert!(ctx.input.is_key_down(VmKey::Enter));
        assert!(ctx.input.joypad_is_down(1));
        assert!(!ctx.input.joypad_is_down(0));
        ctx.globals.syscom.original_config.joypad_swap_ab = false;
        ctx.controller_button(1, false, false);
        assert!(!ctx.input.is_key_down(VmKey::Enter));
        ctx.controller_button(2, true, false);
        ctx.controller_button(11, true, false);
        ctx.controller_button(2, false, false);
        assert!(ctx.input.is_key_down(VmKey::Tab));
        ctx.release_controller();
        assert!(!ctx.input.is_key_down(VmKey::Tab));
        ctx.globals.syscom.original_config.joypad_swap_ab = true;
        ctx.controller_button(1, true, true);
        assert!(ctx.input.is_mouse_down(VmMouseButton::Left));
        ctx.controller_button(1, false, false);
        assert!(!ctx.input.is_mouse_down(VmMouseButton::Left));
    }
}
