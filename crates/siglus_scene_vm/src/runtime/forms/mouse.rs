use anyhow::Result;

use crate::runtime::{CommandContext, Value};

use super::{codes, key};

fn current_chain(ctx: &CommandContext) -> Option<&[i32]> {
    let vm_call = ctx.vm_call.as_ref()?;
    Some(vm_call.element.as_slice())
}

pub fn dispatch(ctx: &mut CommandContext, args: &[Value]) -> Result<bool> {
    let Some(chain) = current_chain(ctx) else {
        return Ok(false);
    };
    if chain.len() < 2 {
        return Ok(false);
    }

    // testcase startup still uses compact global alias 46 for mouse commands.
    // We only need the sub-op here because the caller has already routed the
    // command into the mouse form family.
    let op = chain[1] as i64;
    match op {
        o if o == ctx.ids.mouse_op_clear as i64 => {
            ctx.script_input.clear_mouse();
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_next as i64 => {
            ctx.script_input.next_mouse_frame();
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_x as i64
            || o == codes::mouse_op::POS_X as i64
            || o == codes::mouse_op::GET_POS_X as i64 =>
        {
            ctx.push(Value::Int(ctx.script_input.mouse_x as i64));
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_y as i64
            || o == codes::mouse_op::POS_Y as i64
            || o == codes::mouse_op::GET_POS_Y as i64 =>
        {
            ctx.push(Value::Int(ctx.script_input.mouse_y as i64));
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_get_pos as i64 => {
            let x = ctx.script_input.mouse_x as i64;
            let y = ctx.script_input.mouse_y as i64;
            let mut assigned = 0usize;
            for v in args.iter() {
                if let Value::Element(chain) = v {
                    if assigned == 0 {
                        super::prop_access::assign_to_chain(ctx, chain, Value::Int(x));
                        assigned += 1;
                    } else if assigned == 1 {
                        super::prop_access::assign_to_chain(ctx, chain, Value::Int(y));
                        break;
                    }
                }
            }
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_set_pos as i64 => {
            let x = args
                .first()
                .and_then(|v| v.as_i64())
                .unwrap_or(ctx.script_input.mouse_x as i64) as i32;
            let y = args
                .get(1)
                .and_then(|v| v.as_i64())
                .unwrap_or(ctx.script_input.mouse_y as i64) as i32;
            ctx.pending_cursor_position = Some((x, y));
            ctx.input.on_mouse_move(x, y);
            ctx.script_input.on_mouse_move(x, y);
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_wheel as i64 => {
            let d = ctx.script_input.wheel_notches();
            ctx.push(Value::Int(d as i64));
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_left as i64 => {
            if chain.len() == 2 {
                ctx.push(Value::Element(chain.to_vec()));
            } else {
                let subop = chain[2] as i64;
                let v = key::query(ctx, 0x01, subop);
                ctx.push(Value::Int(v));
            }
            Ok(true)
        }
        o if o == ctx.ids.mouse_op_right as i64 => {
            if chain.len() == 2 {
                ctx.push(Value::Element(chain.to_vec()));
            } else {
                let subop = chain[2] as i64;
                let v = key::query(ctx, 0x02, subop);
                ctx.push(Value::Int(v));
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{VmCallMeta, input::VmKey};

    #[test]
    fn mouse_snapshot_is_non_consuming_and_isolated() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let call = |ctx: &mut CommandContext, op: i32, args: &[Value]| {
            ctx.vm_call = Some(VmCallMeta {
                element: vec![ctx.ids.form_global_mouse as i32, op],
                ..Default::default()
            });
            assert!(dispatch(ctx, args).unwrap());
        };
        let wheel = ctx.ids.mouse_op_wheel;
        let clear = ctx.ids.mouse_op_clear;
        let next = ctx.ids.mouse_op_next;
        let set_pos = ctx.ids.mouse_op_set_pos;
        ctx.input.on_key_down(VmKey::Enter);
        ctx.input.on_joypad_key_down(0);
        ctx.input.on_mouse_wheel(120);
        ctx.sync_script_input_from_runtime();
        for _ in 0..2 {
            call(&mut ctx, wheel, &[]);
            assert_eq!(ctx.pop().unwrap().as_i64(), Some(-1));
        }
        call(&mut ctx, next, &[]);
        assert_eq!(ctx.script_input.wheel_notches(), 0);
        ctx.script_input.on_mouse_wheel(-60);
        ctx.script_input.next_mouse_frame();
        ctx.script_input.on_mouse_wheel(-180);
        assert_eq!(ctx.script_input.wheel_notches(), 2);
        call(&mut ctx, clear, &[]);
        assert_eq!(ctx.script_input.wheel_notches(), 0);
        assert!(ctx.script_input.vk_down_stock(13));
        assert!(ctx.script_input.joypad_down_stock(0));
        call(&mut ctx, set_pos, &[Value::Int(42), Value::Int(23)]);
        assert_eq!(ctx.pending_cursor_position, Some((42, 23)));
    }
}
