//! Selections (module 0:2).

use anyhow::Result;

use crate::bytecode::{Command, CommandKind};
use crate::machine::{Machine, Next, SavepointKind};
use crate::select::{self, ObjectButtonSelect};

fn savepoint(machine: &mut Machine) {
    if machine.should_set_savepoint(SavepointKind::Selcom) {
        machine.mark_savepoint();
    }
}

/// The special-case select elements (`select_w`, `select`, `select_s`).
pub fn select(machine: &mut Machine, command: &Command) -> Result<Next> {
    let CommandKind::Select(element) = &command.kind else {
        return machine.unimplemented(command);
    };
    // Classic 443A60 and Max 4CDF90/50BC90 add decimal 10 for cancel.
    // Neither registers 0x10. Never create a savepoint for an unknown form.
    let op = command.op.opcode;
    if !matches!(op, 0..=3 | 10..=13) {
        return machine.unimplemented(command);
    }
    savepoint(machine);
    select::script_select(machine, element, op)?;
    Ok(Next::Advance)
}

fn end_polling(m: &mut Machine) {
    if let Some(mut p) = m.sys.polled_buttons.take() {
        if p.latch && (0..10).contains(&p.group) {
            let index = p.group as usize;
            m.sys.button_groups[index] = Some(p);
        } else {
            p.finish(&mut m.sys);
        }
    }
}

pub fn dispatch(machine: &mut Machine, command: &Command) -> Result<Next> {
    if matches!(command.kind, CommandKind::Select(_)) {
        return select(machine, command);
    }
    let max = machine.profile == crate::engine::Profile::Max;
    match command.op.opcode {
        4 | 14 => {
            savepoint(machine);
            let group = machine.int_param_or(command, 0, 0)?;
            end_polling(machine);
            select::reset_buttons(&mut machine.sys, Some(group));
            let mut op = ObjectButtonSelect::new(group, command.op.opcode == 14);
            op.latch = max;
            machine.push_long_op(Box::new(op));
        }
        // 50BC90: per-group reset and global reset are separate from END.
        20 => {
            let group = machine.int_param_or(command, 0, 0)?;
            if !max || (0..10).contains(&group) {
                select::reset_buttons(&mut machine.sys, Some(group));
            }
        }
        21 => select::reset_buttons(&mut machine.sys, None),
        23 => end_polling(machine),
        22 | 122 => {
            let group = machine.int_param_or(command, 0, 0)?;
            let sound = machine.int_param_or(command, 1, -1)?;
            end_polling(machine);
            if max && !(0..10).contains(&group) {
                return Ok(Next::Advance);
            }
            let mut polled = machine
                .sys
                .button_groups
                .get_mut(group as usize)
                .and_then(Option::take)
                .unwrap_or_else(|| crate::select::PolledButtons::new(group));
            polled.latch = max;
            polled.cancel_sound = (sound >= 0).then_some(sound);
            polled.right_click = command.op.opcode == 122;
            polled.update(&mut machine.sys);
            machine.sys.polled_buttons = Some(polled);
        }
        // select_btnobjnow_hit / select_btnobjnow_decide
        30 => {
            machine.store = machine
                .sys
                .polled_buttons
                .as_ref()
                .map_or(-1, |p| p.hovered());
        }
        // select_btnobjnow_push (_left, _right) / _decide (_left, _right)
        31 | 33 | 35 => {
            let right = [max.then_some(false), Some(false), Some(true)]
                [usize::from((command.op.opcode - 31) / 2)];
            machine.store = machine
                .sys
                .polled_buttons
                .as_ref()
                .map_or(-1, |p| p.pushed(right));
        }
        32 | 34 | 36 => {
            let right = [max.then_some(false), Some(false), Some(true)]
                [usize::from((command.op.opcode - 32) / 2)];
            machine.store = machine
                .sys
                .polled_buttons
                .as_mut()
                .map_or(-1, |p| p.take_decided(right));
        }
        _ => return machine.unimplemented(command),
    }
    Ok(Next::Advance)
}
