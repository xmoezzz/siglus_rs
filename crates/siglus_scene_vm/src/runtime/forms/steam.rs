use anyhow::Result;

use crate::runtime::forms::prop_access;
use crate::runtime::{CommandContext, Value};

pub fn dispatch(ctx: &mut CommandContext, form_id: u32, args: &[Value]) -> Result<bool> {
    if let Some((pos, [_, op])) = prop_access::parse_element_chain_ctx(ctx, form_id, args) {
        let op = *op;
        if op == ctx.ids.steam_set_achievement {
            if let Some(name) = prop_access::script_args(args, pos)
                .first()
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
            {
                ctx.globals
                    .str_props
                    .entry(form_id)
                    .or_default()
                    .insert(op, name.to_owned());
                ctx.globals
                    .int_props
                    .entry(form_id)
                    .or_default()
                    .insert(op, 1);
                crate::runtime::achievement::announce(ctx, name);
            }
        } else if op == ctx.ids.steam_reset_all_status {
            ctx.globals.int_props.remove(&form_id);
            ctx.globals.str_props.remove(&form_id);
        } else {
            prop_access::store_or_push_prop(ctx, form_id, op, pos, args);
            return Ok(true);
        }
        // Both native commands are void. Only a caller expecting a value
        // needs the compatibility result.
        if prop_access::current_vm_meta(ctx).1 != Some(prop_access::FM_VOID) {
            ctx.push(Value::Int(0));
        }
        return Ok(true);
    }

    prop_access::dispatch_stateful_form(ctx, form_id, args);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::formats::gameexe::GameexeConfig;
    use crate::runtime::{CommandContext, Value, VmCallMeta, achievement::EVENTS, forms::global};

    #[test]
    fn achievement_op_zero_dispatches_without_leaving_a_return_value() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        ctx.tables.gameexe = Some(GameexeConfig::from_text("#GAMENAME=\"Test Game\""));
        let form = ctx.ids.form_global_steam;
        assert_eq!(form, 166);
        let mut call = |op, args: &[Value]| {
            ctx.vm_call = Some(VmCallMeta {
                element: vec![166, op],
                ..Default::default()
            });
            assert!(global::dispatch_global_form(&mut ctx, form, args).unwrap());
            assert!(ctx.pop().is_none());
        };
        call(0, &[]);
        call(0, &[Value::Str(" ".into())]);
        call(0, &[Value::Str("chapter_1 🏆".into())]);
        call(1, &[]);
        EVENTS.with(|events| {
            assert_eq!(
                events.take(),
                [(
                    "Test Game".to_string(),
                    "Achievement unlocked · chapter_1 🏆".to_string()
                )]
            );
        });
        assert!(!ctx.globals.int_props.contains_key(&form));
        assert!(!ctx.globals.str_props.contains_key(&form));
    }
}
