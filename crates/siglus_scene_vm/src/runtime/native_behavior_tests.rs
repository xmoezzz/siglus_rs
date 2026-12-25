use super::*;
use forms::codes::syscom_op::*;
use input::{VmKey, VmMouseButton};
use siglus_assets::gameexe::GameexeConfig;

fn context(config: &str) -> CommandContext {
    let mut ctx = CommandContext::new(std::env::temp_dir().join("siglus-test-empty"));
    ctx.tables.gameexe = Some(GameexeConfig::from_text(config));
    ctx.apply_gameexe_runtime_defaults();
    ctx
}

fn syscom(ctx: &mut CommandContext, op: i32, arg: i64) -> Value {
    ctx.vm_call = Some(VmCallMeta {
        element: vec![63, op],
        ..Default::default()
    });
    assert!(dispatch_form_code(ctx, 63, &[Value::Int(arg)]).unwrap());
    ctx.vm_call = None;
    ctx.stack.pop().unwrap()
}

#[test]
fn menu_config_and_system_extras_are_independent_of_choices() {
    let mut ctx = context(
        "#SYSTEM.EXTRA_INT_VALUE.CNT=1\n#SYSTEM.EXTRA_INT_VALUE.000=11\n#SYSTEM.EXTRA_STR_VALUE.CNT=2\n#SYSTEM.EXTRA_STR_VALUE.001=Beta\n#SYSCOMMENU.AUTO_SKIP=0,0,Hidden\n#SYSCOMMENU.LOCAL_EXTRA_SWITCH.002=0,1,0,Hidden\n#SYSCOMMENU.LOCAL_EXTRA_MODE.003=0,1,2,Hidden\n",
    );
    ctx.globals.syscom.last_selection_message = "choice".into();
    assert_eq!(
        syscom(&mut ctx, GET_SYSTEM_EXTRA_INT_VALUE, 0).as_i64(),
        Some(11)
    );
    assert_eq!(
        syscom(&mut ctx, GET_SYSTEM_EXTRA_STR_VALUE, 1).as_str(),
        Some("Beta")
    );
    assert_eq!(
        syscom(&mut ctx, GET_SYSTEM_EXTRA_STR_VALUE, -1).as_str(),
        Some("")
    );
    assert_eq!(
        syscom(&mut ctx, GET_AUTO_SKIP_EXIST_FLAG, 0).as_i64(),
        Some(0)
    );
    assert_eq!(
        syscom(&mut ctx, GET_LOCAL_EXTRA_SWITCH_EXIST_FLAG, 2).as_i64(),
        Some(0)
    );
    assert_eq!(
        syscom(&mut ctx, GET_LOCAL_EXTRA_MODE_EXIST_FLAG, 3).as_i64(),
        Some(0)
    );
    ctx.globals.script.hide_mwnd_disable = true;
    ctx.globals.script.msg_back_disable = true;
    for op in [
        CHECK_SAVE_ENABLE,
        CHECK_RETURN_TO_SEL_ENABLE,
        CHECK_HIDE_MWND_ENABLE,
        CHECK_MSG_BACK_ENABLE,
    ] {
        assert_eq!(syscom(&mut ctx, op, 0).as_i64(), Some(0), "{op}");
    }
    assert_eq!(syscom(&mut ctx, CHECK_LOAD_ENABLE, 0).as_i64(), Some(1));
}

#[test]
fn script_history_open_requires_text_but_does_not_require_a_menu_button() {
    let mut ctx = context("");
    syscom(&mut ctx, OPEN_MSG_BACK, 0);
    assert!(!ctx.globals.syscom.msg_back_open);
    assert!(forms::stage::cd_text_current_mwnd(&mut ctx, "Line", 1));
    ctx.globals.syscom.msg_back.exist = false;
    assert_eq!(syscom(&mut ctx, CHECK_MSG_BACK_ENABLE, 0).as_i64(), Some(0));
    syscom(&mut ctx, OPEN_MSG_BACK, 0);
    assert!(ctx.globals.syscom.msg_back_open);
}

#[test]
fn menu_buttons_follow_runtime_availability_and_the_selected_slot() {
    let mut ctx = context(
        "#QUICK_SAVE.CNT=1\n#SYSCOMMENU.LOCAL_EXTRA_SWITCH.002=0,1,0,Hidden\n#SYSCOMMENU.LOCAL_EXTRA_MODE.001=1,1,2,Mode\n",
    );
    let button = |sys_type, sys_type_opt| globals::ObjectButtonState {
        sys_type,
        sys_type_opt,
        ..Default::default()
    };
    let available = |ctx: &CommandContext, kind, index| {
        syscom_feature_enabled_for_button(
            &ctx.globals.syscom,
            &button(kind, index),
            ctx.menu_conditions(),
        )
    };
    for (kind, op) in [
        (TNM_SYSCOM_TYPE_RETURN_SEL, CHECK_RETURN_TO_SEL_ENABLE),
        (TNM_SYSCOM_TYPE_SAVE, CHECK_SAVE_ENABLE),
        (TNM_SYSCOM_TYPE_MSG_BACK, CHECK_MSG_BACK_ENABLE),
    ] {
        assert!(!available(&ctx, kind, 0));
        assert_eq!(syscom(&mut ctx, op, 0).as_i64(), Some(0));
    }
    ctx.has_selection_snapshot = true;
    ctx.local_save_snapshot = Some(LocalSaveSnapshot {
        local_stream: vec![1],
        ..Default::default()
    });
    assert!(available(&ctx, TNM_SYSCOM_TYPE_RETURN_SEL, 0));
    assert!(available(&ctx, TNM_SYSCOM_TYPE_SAVE, 0));
    assert!(available(&ctx, TNM_SYSCOM_TYPE_QUICK_SAVE, 0));
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_QUICK_SAVE, 1));
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_QUICK_LOAD, 0));
    ctx.globals.syscom.quick_save_slots = vec![
        globals::SaveSlotState {
            exist: true,
            ..Default::default()
        };
        2
    ];
    assert!(available(&ctx, TNM_SYSCOM_TYPE_QUICK_LOAD, 0));
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_QUICK_LOAD, 1));
    assert!(forms::stage::cd_text_current_mwnd(&mut ctx, "Line", 1));
    assert!(available(&ctx, TNM_SYSCOM_TYPE_MSG_BACK, 0));
    assert_eq!(syscom(&mut ctx, CHECK_MSG_BACK_ENABLE, 0).as_i64(), Some(1));
    ctx.globals.script.msg_back_disable = true;
    ctx.globals.script.hide_mwnd_disable = true;
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_MSG_BACK, 0));
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_HIDE_MWND, 0));
    ctx.globals.script.cur_koe_no = -1;
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_KOE_PLAY, 0));
    ctx.globals.script.cur_koe_no = 0;
    assert!(available(&ctx, TNM_SYSCOM_TYPE_KOE_PLAY, 0));
    ctx.globals.syscom.config_feature.exist = false;
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_CONFIG, 0));
    assert!(!available(&ctx, TNM_SYSCOM_TYPE_LOCAL_EXTRA_SWITCH, 2));
    assert!(available(&ctx, TNM_SYSCOM_TYPE_LOCAL_EXTRA_MODE, 1));
    assert_eq!(
        syscom_mode_for_button(
            &ctx.globals.syscom,
            &button(TNM_SYSCOM_TYPE_LOCAL_EXTRA_MODE, 1)
        ),
        2
    );
    ctx.globals.syscom.original_config.global_extra_mode_flag[2] = 3;
    assert_eq!(
        syscom_mode_for_button(
            &ctx.globals.syscom,
            &button(TNM_SYSCOM_TYPE_GLOBAL_EXTRA_MODE, 2)
        ),
        3
    );
    for index in [-1, 4] {
        assert_eq!(
            syscom(&mut ctx, GET_LOCAL_EXTRA_MODE_EXIST_FLAG, index).as_i64(),
            Some(0)
        );
        assert!(!available(&ctx, TNM_SYSCOM_TYPE_LOCAL_EXTRA_MODE, index));
    }
}

#[test]
fn object_settings_apply_by_slot_and_in_file_order() {
    let mut ctx = context(
        "#OBJECT.CNT=8\n#OBJECT.001-003.OBJECT_DISP_NO=0\n#OBJECT.002.OBJECT_DISP_NO=-1\n#OBJECT.004.SPACE_HIDE=1\n",
    );
    ctx.globals.syscom.original_config.object_disp_flag[0] = false;
    assert!(!ctx.object_slot_visible(1));
    assert!(ctx.object_slot_visible(2));
    assert!(!ctx.object_slot_visible(3));
    assert!(ctx.object_slot_visible(4));
    ctx.globals.syscom.hide_mwnd.onoff = true;
    assert!(!ctx.object_slot_visible(4));
}

#[test]
fn script_overrides_do_not_replace_player_preferences() {
    let mut ctx = context("");
    syscom(&mut ctx, SET_AUTO_MODE_MOJI_WAIT, 70);
    syscom(&mut ctx, SET_AUTO_MODE_MIN_WAIT, 300);
    ctx.globals.script.auto_mode_moji_wait = 31;
    ctx.globals.script.auto_mode_min_wait = 301;
    let saved = forms::syscom::config_state_for_save(&ctx);
    assert_eq!(
        (saved.auto_mode_moji_wait, saved.auto_mode_min_wait),
        (70, 300)
    );
    assert_eq!(
        syscom(&mut ctx, GET_AUTO_MODE_MOJI_WAIT, 0).as_i64(),
        Some(70)
    );
    ctx.globals.script.auto_mode_moji_wait = -1;
    ctx.globals.script.auto_mode_min_wait = -1;
    ctx.globals.script.auto_mode_moji_cnt = 10;
    ctx.globals.script.auto_mode_flag = true;
    ctx.ui.begin_wait_message();
    for (ms, due) in [(701, false), (1000, false), (1001, true)] {
        ctx.ui.mwnd.msg.wait_started_at =
            Some(crate::platform_time::Instant::now() - std::time::Duration::from_millis(ms));
        assert_eq!(
            ctx.ui
                .auto_advance_due(&ctx.globals.script, &ctx.globals.syscom),
            due
        );
    }
    syscom(&mut ctx, SET_WHEEL_NEXT_MESSAGE_ONOFF, 0);
    assert!(!ctx.should_wheel_advance_message());
    syscom(&mut ctx, SET_KOE_DONT_STOP_ONOFF, 1);
    assert!(!ctx.should_stop_koe_on_advance());
    ctx.globals.script.koe_dont_stop_off_flag = true;
    assert!(ctx.should_stop_koe_on_advance());
    ctx.globals.script.koe_dont_stop_on_flag = true;
    assert!(!ctx.should_stop_koe_on_advance());
    ctx.globals.script.mwnd_anime_off_flag = true;
    assert_eq!(ctx.mwnd_animation_time(400), 0);
    ctx.globals.script.mwnd_anime_on_flag = true;
    assert_eq!(ctx.mwnd_animation_time(400), 400);
}

#[test]
fn ordinary_choices_hit_only_enabled_rows_and_require_a_matching_release() {
    let mut ctx = context("");
    let args = [
        Value::Str("Off".into()),
        Value::Int(0),
        Value::Str("One".into()),
        Value::Str("Read".into()),
        Value::Int(2),
        Value::Int(6),
        Value::Str("Two".into()),
    ];
    assert!(forms::stage::dispatch_current_mwnd_global_op(
        &mut ctx,
        constants::elm_value::GLOBAL_SEL_CANCEL,
        &args
    ));
    ctx.sync_mwnd_window_ui();
    let (form, stage, index) = ctx.globals.focused_stage_mwnd.unwrap();
    let m = &ctx.globals.stage_forms[&form].mwnd_lists[&stage][index];
    let sel = m.selection.as_ref().unwrap();
    assert_eq!(sel.cursor, 1);
    assert_eq!(sel.choices[2].color, 6);
    assert_eq!(sel.choices[3].color, -1);
    let (x, y) = ctx
        .ui
        .message_local_point(0, 0, ctx.screen_w, ctx.screen_h)
        .unwrap();
    let pos = |i: usize| {
        (
            (sel.choices[i].pos.0 as f32 - x) as i32,
            (sel.choices[i].pos.1 as f32 - y) as i32,
        )
    };
    let (one, read, two) = (pos(1), pos(2), pos(3));
    assert!(ctx.ui.mwnd.msg.glyphs.iter().any(|g| g.appeared));
    let parked = std::mem::take(&mut ctx.wait);
    ctx.excall_state.ex_call_flag = true;
    ctx.on_key_down(VmKey::Enter);
    assert!(ctx.take_pending_sel_point_result().is_none());
    ctx.excall_state.ex_call_flag = false;
    ctx.wait = parked;
    ctx.on_key_up(VmKey::Enter);
    ctx.on_key_down(VmKey::ArrowDown);
    assert_eq!(
        ctx.globals.stage_forms[&form].mwnd_lists[&stage][index]
            .selection
            .as_ref()
            .unwrap()
            .cursor,
        3
    );
    for (from, to) in [
        ((-90, -90), (-90, -90)),
        (read, read),
        (one, two),
        (two, two),
    ] {
        ctx.on_mouse_move(from.0, from.1);
        ctx.on_mouse_down(VmMouseButton::Left);
        assert!(ctx.wait_poll());
        ctx.on_mouse_move(to.0, to.1);
        ctx.on_mouse_up(VmMouseButton::Left);
        assert_eq!(ctx.wait_poll(), from != two);
    }
    assert_eq!(ctx.stack.pop().and_then(|v| v.as_i64()), Some(3));
    assert_eq!(ctx.take_pending_sel_point_result(), Some(3));
    assert!(ctx.globals.stage_forms[&form].mwnd_lists[&stage][index].clear_ready);
}

#[test]
fn gameexe_shortcuts_and_flicks_dispatch_once() {
    let mut ctx = context(
        "#SHORTCUT.CNT=1\n#SHORTCUT.000.KEY=13\n#SHORTCUT.000.COND=1\n#SHORTCUT.000.SCENE=\"menu\",\"open\"\n#FLICK_SCENE.CNT=1\n#FLICK_SCENE.0.ANGLE=6\n#FLICK_SCENE.0.SCENE=\"log\",02\n",
    );
    ctx.input.on_key_down(VmKey::Enter);
    ctx.queue_input_scene();
    assert!(ctx.globals.pending_button_actions.is_empty());
    ctx.input.on_key_up(VmKey::Enter);
    ctx.globals.script.shortcut_disable = true;
    ctx.queue_input_scene();
    assert!(ctx.globals.pending_button_actions.is_empty());
    ctx.globals.script.shortcut_disable = false;
    ctx.queue_input_scene();
    assert!(
        matches!(ctx.globals.pending_button_actions.pop().unwrap().kind,
        globals::PendingButtonActionKind::UserCall{scn_name,cmd_name,..} if scn_name=="menu" && cmd_name=="open")
    );
    ctx.input.on_mouse_move(10, 10);
    ctx.input.on_mouse_down(VmMouseButton::Left);
    ctx.input.on_mouse_move(110, 10);
    ctx.input.on_mouse_up(VmMouseButton::Left);
    ctx.globals.syscom.read_skip.onoff = true;
    ctx.queue_input_scene();
    assert!(
        matches!(ctx.globals.pending_button_actions.pop().unwrap().kind,
        globals::PendingButtonActionKind::UserCall{scn_name,z_no:2,..} if scn_name=="log")
    );
    assert!(!ctx.globals.syscom.read_skip.onoff);
    ctx.queue_input_scene();
    assert!(ctx.globals.pending_button_actions.is_empty());
}

#[test]
fn message_recording_and_wait_flags_are_independent() {
    let mut ctx = context("");
    ctx.globals.script.msg_back_off = true;
    assert!(forms::stage::cd_text_current_mwnd(&mut ctx, "Hidden", 1));
    assert!(ctx.msg_back_visible_entry_indices().is_empty());
    ctx.wait.clear();
    ctx.globals.script.ignore_r_flag = true;
    assert!(forms::stage::dispatch_current_mwnd_global_op(
        &mut ctx,
        constants::elm_value::GLOBAL_R,
        &[]
    ));
    assert!(!ctx.wait.message_key_waiting());
    assert!(!ctx.wait.message_reveal_waiting());
}

#[test]
fn voice_delay_starts_after_playback_and_uses_the_player_minimum() {
    use crate::platform_time::{Duration, Instant};
    let mut ctx = context("");
    ctx.globals.script.auto_mode_flag = true;
    ctx.globals.script.auto_mode_min_wait = 0;
    syscom(&mut ctx, SET_AUTO_MODE_MIN_WAIT, 300);
    ctx.ui.begin_wait_message();
    ctx.ui.mwnd.msg.wait_for_voice = true;
    ctx.ui.mwnd.msg.wait_started_at = Some(Instant::now() - Duration::from_secs(5));
    ctx.ui.update_voice_wait(true);
    assert!(
        !ctx.ui
            .auto_advance_due(&ctx.globals.script, &ctx.globals.syscom)
    );
    ctx.ui.update_voice_wait(false);
    assert!(
        !ctx.ui
            .auto_advance_due(&ctx.globals.script, &ctx.globals.syscom)
    );
    ctx.ui.mwnd.msg.voice_ended_at = Some(Instant::now() - Duration::from_millis(301));
    assert!(
        ctx.ui
            .auto_advance_due(&ctx.globals.script, &ctx.globals.syscom)
    );
}
