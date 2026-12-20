use crate::runtime::wait::CounterOwner;
use anyhow::Result;

use crate::runtime::forms::prop_access;
use crate::runtime::globals::{ObjectFrameActionState, PendingFrameActionFinish};
use crate::runtime::{CommandContext, Value};

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Int(n) => Some(*n),
        Value::NamedArg { value, .. } => as_i64(value),
        _ => None,
    }
}

fn push_ok(ctx: &mut CommandContext, ret_form: Option<i64>) {
    let v = if matches!(ret_form, Some(rf) if rf == prop_access::FM_STR) {
        Value::Str(String::new())
    } else {
        Value::Int(0)
    };
    ctx.push(v);
}

fn queue_finish(
    ctx: &mut CommandContext,
    fa: &ObjectFrameActionState,
    frame_action_chain: Vec<i32>,
    reinit_after_finish: bool,
) {
    if fa.cmd_name.is_empty() {
        return;
    }
    ctx.globals
        .pending_frame_action_finishes
        .push(PendingFrameActionFinish {
            frame_action_chain,
            object_chain: None,
            snapshot: fa.clone(),
            reinit_after_finish,
            scn_name: fa.scn_name.clone(),
            cmd_name: fa.cmd_name.clone(),
            end_time: fa.end_time,
            args: fa.args.clone(),
        });
}

fn apply_set_from_parts(
    fa: &mut ObjectFrameActionState,
    scene_name: &str,
    end_time: i64,
    cmd_name: String,
    args: Vec<Value>,
    real_time_flag: bool,
) {
    fa.end_time = end_time;
    fa.cmd_name = cmd_name;
    fa.scn_name = scene_name.to_string();
    fa.real_time_flag = real_time_flag;
    fa.end_flag = false;
    fa.counter.reset();
    if real_time_flag {
        fa.counter.start_real();
    } else {
        fa.counter.start();
    }
    fa.args = args;
}

fn dispatch_one(
    ctx: &mut CommandContext,
    fa: &mut ObjectFrameActionState,
    frame_action_chain: &[i32; 3],
    tail: &[i32],
    script_args: &[Value],
    scene_name: &str,
    rhs: Option<&Value>,
    ret_form: Option<i64>,
) -> bool {
    if tail.is_empty() {
        push_ok(ctx, ret_form);
        return true;
    }
    match tail[0] {
        crate::runtime::constants::elm_value::FRAMEACTION_COUNTER => super::counter::dispatch_one(
            &mut fa.counter,
            CounterOwner::FrameAction {
                form_id: frame_action_chain[0] as u32,
                channel: Some(frame_action_chain[2].max(0) as usize),
            },
            &tail[1..],
            script_args,
            rhs.and_then(as_i64),
            &mut ctx.wait,
            &mut ctx.stack,
        ),
        crate::runtime::constants::elm_value::FRAMEACTION_START => {
            let end_time = script_args.first().and_then(as_i64).unwrap_or(0);
            let cmd_name = script_args
                .get(1)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let fa_args = script_args.iter().skip(2).cloned().collect();
            queue_finish(ctx, fa, frame_action_chain.to_vec(), false);
            apply_set_from_parts(fa, scene_name, end_time, cmd_name, fa_args, false);
            push_ok(ctx, ret_form);
            true
        }
        crate::runtime::constants::elm_value::FRAMEACTION_END => {
            queue_finish(ctx, fa, frame_action_chain.to_vec(), true);
            fa.reinit_without_finish();
            push_ok(ctx, ret_form);
            true
        }
        crate::runtime::constants::elm_value::FRAMEACTION_START_REAL => {
            let end_time = script_args.first().and_then(as_i64).unwrap_or(0);
            let cmd_name = script_args
                .get(1)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let fa_args = script_args.iter().skip(2).cloned().collect();
            queue_finish(ctx, fa, frame_action_chain.to_vec(), false);
            apply_set_from_parts(fa, scene_name, end_time, cmd_name, fa_args, true);
            push_ok(ctx, ret_form);
            true
        }
        crate::runtime::constants::elm_value::FRAMEACTION_IS_END_ACTION => {
            ctx.push(Value::Int(if fa.end_flag { 1 } else { 0 }));
            true
        }
        _ => false,
    }
}

pub(super) fn configured_count(tables: &crate::runtime::tables::AssetTables) -> usize {
    tables
        .gameexe
        .as_ref()
        .and_then(|cfg| cfg.get_usize("FRAME_ACTION_CH.CNT"))
        .unwrap_or(4)
}

pub fn dispatch(ctx: &mut CommandContext, form_id: u32, args: &[Value]) -> Result<bool> {
    let Some((chain_pos, chain_ref)) = prop_access::parse_current_element_chain(ctx, args) else {
        return Ok(false);
    };
    let chain: Vec<i32> = chain_ref.to_vec();
    let tail: Vec<i32> = chain[1..].to_vec();
    let script_args: Vec<Value> = prop_access::script_args(args, chain_pos).to_vec();
    let scene_name = ctx.current_scene_name.clone().unwrap_or_default();
    let (al_id, ret_form) = prop_access::current_vm_meta(ctx);
    let rhs = if al_id == Some(1) {
        script_args.first().cloned()
    } else {
        None
    };
    if tail.is_empty() {
        push_ok(ctx, ret_form);
        return Ok(true);
    }

    if tail[0] == ctx.ids.elm_array || tail[0] == -1 {
        let [array, index, ops @ ..] = tail.as_slice() else {
            return Ok(false);
        };
        let idx = (*index).max(0) as usize;
        let frame_action_chain = [form_id as i32, *array, *index];
        let mut item = {
            let list = ctx
                .globals
                .frame_action_lists
                .entry(form_id)
                .or_insert_with(|| {
                    vec![ObjectFrameActionState::default(); configured_count(&ctx.tables)]
                });
            if list.len() <= idx {
                list.resize_with(idx + 1, ObjectFrameActionState::default);
            }
            std::mem::take(&mut list[idx])
        };
        let handled = dispatch_one(
            ctx,
            &mut item,
            &frame_action_chain,
            ops,
            &script_args,
            &scene_name,
            rhs.as_ref(),
            ret_form,
        );
        ctx.globals.frame_action_lists.entry(form_id).or_default()[idx] = item;
        return Ok(handled);
    }

    match tail[0] {
        crate::runtime::constants::elm_value::FRAMEACTIONLIST_RESIZE => {
            let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
            ctx.globals
                .frame_action_lists
                .entry(form_id)
                .or_default()
                .resize_with(n, ObjectFrameActionState::default);
            push_ok(ctx, ret_form);
            Ok(true)
        }
        crate::runtime::constants::elm_value::FRAMEACTIONLIST_GET_SIZE => {
            let len = ctx
                .globals
                .frame_action_lists
                .get(&form_id)
                .map_or_else(|| configured_count(&ctx.tables), Vec::len);
            ctx.push(Value::Int(len as i64));
            Ok(true)
        }
        _ => Ok(false),
    }
}
