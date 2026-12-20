//! Engine-provided menus: returning to the title, the system command menu,
//! save/load slot menus, name entry and text input boxes.

use anyhow::Result;

use crate::bytecode::Command;
use crate::machine::{Frame, FrameKind, Machine};
use crate::settings::syscom;

/// `ReturnMenu` / `MenuReturn`: restart at `#SEEN_MENU` with fresh local
/// state. `fade` fades the screen out first (the menu version).
pub fn return_to_menu(machine: &mut Machine, fade: bool) -> Result<()> {
    let scene = machine
        .gameexe
        .int("SEEN_MENU")
        .or_else(|| machine.gameexe.int("SEEN_START"))
        .or_else(|| machine.archive.first())
        .unwrap_or(1);
    let scenario = machine.archive.scenario(scene)?;
    let ip = scenario.entrypoint(0).unwrap_or(0);
    if fade {
        machine.sys.request_fade_out();
    }
    machine.reset_for_load();
    machine.memory.local = Default::default();
    machine.init_local_memory();
    machine.stack = vec![Frame::new(scenario, ip, FrameKind::Root)];
    machine.halted = false;
    machine.sys.in_menu = false;
    machine.mark_savepoint();
    Ok(())
}

/// `#CANCELCALL`: the scenario and entrypoint of a custom menu, if enabled.
pub fn cancel_call(machine: &Machine) -> Option<(i32, i32)> {
    if machine.gameexe.int("CANCELCALL_MOD").unwrap_or(0) == 0 {
        return None;
    }
    let values = machine.gameexe.ints("CANCELCALL");
    Some((*values.first()?, values.get(1).copied().unwrap_or(0)))
}

/// A right click or `ContextMenu()`: runs the `#CANCELCALL` routine or
/// opens the built-in system command menu.
pub fn open_context_menu(machine: &mut Machine) -> Result<()> {
    if !machine.sys.syscom.menu_enabled {
        return Ok(());
    }
    if cancel_call(machine).is_some() {
        // ContextMenu() has no effect when a custom menu is installed.
        return Ok(());
    }
    machine.sys.ui.request(crate::ui::Request::SyscomMenu);
    Ok(())
}

/// Invokes the custom menu (right click with `#CANCELCALL`).
pub fn invoke_cancel_call(machine: &mut Machine) -> Result<bool> {
    if machine.special.is_some() {
        return Ok(false);
    }
    let Some((scene, entrypoint)) = cancel_call(machine) else {
        return Ok(false);
    };
    super::special::enter(machine, scene, entrypoint)?;
    Ok(true)
}

/// `InvokeSyscom(n[, value])`. Returns true when the machine jumped.
pub fn invoke_syscom(machine: &mut Machine, index: i32, value: Option<i32>) -> Result<bool> {
    match index {
        syscom::SAVE => open_slot_menu(machine, SlotMenuKind::Save)?,
        syscom::LOAD => open_slot_menu(machine, SlotMenuKind::Load)?,
        syscom::MENU_RETURN => {
            return_to_menu(machine, true)?;
            return Ok(true);
        }
        syscom::EXIT_GAME => {
            machine.sys.quit_requested = true;
            machine.halt();
            return Ok(true);
        }
        syscom::SHOW_BACKGROUND => crate::modules::msg::show_background(machine)?,
        syscom::RETURN_TO_PREVIOUS_SELECTION => {
            return crate::save::return_to_previous_selection(machine);
        }
        syscom::OPEN_MANUAL_PATH => {
            let name = machine.gameexe.str("MANUAL_PATH").unwrap_or("");
            match machine.sys.resources.root_file(name) {
                Some(path) => machine.sys.ui.request(crate::ui::Request::OpenFile(path)),
                None => machine.unsupported(format!("missing MANUAL_PATH {name}"))?,
            }
        }
        syscom::DISPLAY_VERSION => crate::ui::MessageBox::inform(
            machine,
            syscom::default_label(index),
            concat!("reallive ", env!("CARGO_PKG_VERSION")),
        ),
        syscom::HIDE_MENU => {}
        syscom::SET_SKIP_MODE => {
            let on = value.map_or(!machine.sys.syscom.skip_mode, |value| value != 0);
            machine.sys.syscom.skip_mode = on;
        }
        syscom::READ_JUMP_CONTINUE => {
            let armed = &mut machine.sys.syscom.read_jump_continue;
            *armed = value.map_or(!*armed, |value| value != 0);
        }
        syscom::AUTO_MODE => {
            let on = value.map_or(!machine.sys.settings.auto_mode, |value| value != 0);
            machine.sys.settings.auto_mode = on;
        }
        other => match value {
            Some(value) => crate::modules::sys::write_syscom(machine, other, value),
            None => crate::ui::settings_dialog::open(machine, other)?,
        },
    }
    Ok(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotMenuKind {
    /// `menu_save`: choose a slot and save.
    Save,
    /// `menu_load`: choose a slot and load.
    Load,
    /// `savemenu`: return the chosen slot in `store`.
    ChooseSave,
    /// `loadmenu`: return the chosen occupied slot in `store`.
    ChooseLoad,
}

impl SlotMenuKind {
    pub fn from_opcode(opcode: u16) -> Self {
        match opcode % 100 {
            0 => SlotMenuKind::Save,
            1 => SlotMenuKind::Load,
            2 => SlotMenuKind::ChooseSave,
            _ => SlotMenuKind::ChooseLoad,
        }
    }
}

pub fn open_slot_menu(machine: &mut Machine, kind: SlotMenuKind) -> Result<()> {
    machine.push_long_op(Box::new(crate::ui::SlotMenu::new(machine, kind)));
    Ok(())
}

/// `nwSingle`, `nwMulti` and the local variants.
pub fn name_entry(machine: &mut Machine, local: bool, fields: Vec<(i32, String)>) -> Result<()> {
    machine.push_long_op(Box::new(crate::ui::NameEntry::new(machine, local, fields)));
    Ok(())
}

/// `CreateInput`, `CloseInput`, `CloseAllInputs`, `FocusInput`,
/// `SetInput`, `GetInput`.
pub fn text_input(machine: &mut Machine, command: &Command) -> Result<()> {
    machine.sys.gfx.refresh_requested = true;
    let max = machine.profile == crate::engine::Profile::Max;
    match command.op.opcode {
        1700 => {
            let mut values = machine.int_params_from(command, 0)?;
            if max && values.len() >= 12 {
                // Max sends text RGB before brush RGB. Classic is reversed.
                values[6..12].rotate_left(3);
            }
            let index = values.first().copied().unwrap_or(0);
            if (0..16).contains(&index) {
                machine
                    .sys
                    .ui
                    .create_input(index, values.get(1..).unwrap_or_default());
            }
            machine.sys.ui.clear_edit_events();
        }
        1701 => {
            let index = machine.int_param(command, 0)?;
            if machine.sys.ui.focused_input == Some(index) {
                machine.sys.ui.focus_input(None);
            }
            machine.sys.ui.inputs.remove(&index);
            machine.sys.ui.clear_edit_events();
        }
        1702 => {
            machine.sys.ui.focus_input(None);
            machine.sys.ui.inputs.clear();
            machine.sys.ui.clear_edit_events();
        }
        1703 => {
            let index = machine.int_param(command, 0)?;
            // 4C30C0 wraps around the 16 native control slots.
            let next = (0..16)
                .map(|d| (index.rem_euclid(16) + d) % 16)
                .find(|id| machine.sys.ui.inputs.contains_key(id));
            machine.sys.ui.focus_input(next);
        }
        1710 => {
            let index = machine.int_param(command, 0)?;
            let text = machine.str_param(command, 1)?;
            machine.sys.ui.set_input(index, text);
        }
        1711 => {
            let index = machine.int_param(command, 0)?;
            let target = machine.str_target_param(command, 1)?;
            let text = machine
                .sys
                .ui
                .inputs
                .get(&index)
                .map(|input| input.text.clone())
                .unwrap_or_default();
            // 44C730 vs Max 51D987 (cchMax includes the NUL).
            let limit = match (max, target.bank) {
                (false, _) => 32,
                (true, crate::expr::bank::STR_K) => 62,
                (true, _) => 256,
            };
            let text = machine.nls().prefix_bytes(&text, limit).to_owned();
            machine.write_string(target, text)?;
        }
        _ => {
            machine.unimplemented(command)?;
        }
    }
    Ok(())
}
