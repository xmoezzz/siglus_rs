//! Gameexe shortcuts and flicks enter the same interruptible EXCALL path as buttons.
use super::{
    CommandContext,
    globals::{PendingButtonAction, PendingButtonActionKind},
};
use siglus_assets::gameexe::GameexeConfig;
use std::{
    collections::BTreeMap,
    f32::consts::{FRAC_PI_2, FRAC_PI_4},
};

#[derive(Debug)]
pub(super) struct Binding {
    trigger: Trigger,
    action: PendingButtonAction,
}

#[derive(Debug, Clone, Copy)]
enum Trigger {
    Down(u8),
    Click(u8),
    Flick(i32),
}

pub(super) fn load(config: Option<&GameexeConfig>) -> Vec<Binding> {
    let Some(config) = config else {
        return Vec::new();
    };
    let mut groups = BTreeMap::new();
    for entry in &config.entries {
        let [prefix, number, field] = entry.key_parts.as_slice() else {
            continue;
        };
        let flick = match prefix.as_str() {
            "SHORTCUT" => false,
            "FLICK_SCENE" => true,
            _ => continue,
        };
        let Ok(index) = number.parse::<usize>() else {
            continue;
        };
        groups
            .entry((flick, index))
            .or_insert_with(BTreeMap::new)
            .insert(field.as_str(), entry);
    }
    groups
        .into_iter()
        .filter_map(|((flick, index), fields)| {
            let count = if flick {
                "FLICK_SCENE.CNT"
            } else {
                "SHORTCUT.CNT"
            };
            if config
                .get_item(count, 0)
                .and_then(|s| s.parse::<usize>().ok())
                .is_some_and(|n| index >= n)
            {
                return None;
            }
            let scene = fields.get("SCENE")?;
            let name = scene.item_unquoted(0)?.trim();
            if name.is_empty() {
                return None;
            }
            let arg = scene.item_unquoted(1).unwrap_or("").trim();
            let (z_no, cmd_name) = match arg.parse::<i32>() {
                Ok(n) => (i64::from(n), String::new()),
                Err(_) if !flick => (0, arg.to_owned()),
                Err(_) if arg.is_empty() => (0, String::new()),
                _ => return None,
            };
            let number = |key: &str| fields.get(key)?.item(0)?.parse::<i32>().ok();
            let trigger = if flick {
                Trigger::Flick(number("ANGLE")?)
            } else {
                let key = u8::try_from(number("KEY")?).ok()?;
                match number("COND").unwrap_or(0) {
                    0 => Trigger::Down(key),
                    1 => Trigger::Click(key),
                    _ => return None,
                }
            };
            Some(Binding {
                trigger,
                action: PendingButtonAction {
                    kind: PendingButtonActionKind::UserCall {
                        scn_name: name.to_owned(),
                        cmd_name,
                        z_no,
                    },
                },
            })
        })
        .collect()
}

fn matches_angle(code: i32, a: f32) -> bool {
    let q = FRAC_PI_4;
    match code {
        1 => !(-FRAC_PI_2..FRAC_PI_2).contains(&a),
        2 => (-FRAC_PI_2..FRAC_PI_2).contains(&a),
        3 => a >= 0.0,
        4 => a < 0.0,
        5 => !(-3.0 * q..3.0 * q).contains(&a),
        6 => (q..3.0 * q).contains(&a),
        7 => (-q..q).contains(&a),
        8 => (-3.0 * q..-q).contains(&a),
        _ => false,
    }
}

impl CommandContext {
    pub(crate) fn queue_input_scene(&mut self) {
        let globals = &mut self.globals;
        if self.tables.input_scenes.is_empty()
            || self.excall_state.ex_call_flag
            || globals.syscom.msg_back_open
            || globals.mov.playing
            || globals.syscom.hide_mwnd.onoff
            || globals.system.messagebox_modal.is_some()
            || globals.syscom.pending_proc.is_some()
            || !globals.pending_button_actions.is_empty()
        {
            return;
        }
        for binding in &self.tables.input_scenes {
            let triggered = match binding.trigger {
                Trigger::Flick(code) => {
                    !globals.syscom.syscom_menu_disable
                        && self.input.vk_flick_stock(1)
                        && matches_angle(code, self.input.vk_flick_angle(1))
                        && self.input.take_flick(1)
                }
                Trigger::Down(vk) => {
                    !globals.script.shortcut_disable && self.input.use_vk_down_stock(vk)
                }
                Trigger::Click(vk) => {
                    !globals.script.shortcut_disable && self.input.use_vk_down_up_stock(vk)
                }
            };
            if triggered {
                if matches!(binding.trigger, Trigger::Flick(_)) {
                    globals.syscom.read_skip.onoff = false;
                }
                globals.pending_button_actions.push(binding.action.clone());
                break;
            }
        }
    }
}
