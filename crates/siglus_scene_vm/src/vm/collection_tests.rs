use super::{SceneVm, Value, command_dispatch_tests::test_vm};
use crate::formats::gameexe::GameexeConfig;
use crate::runtime::{forms::codes::*, input::VmMouseButton};

fn query(vm: &mut SceneVm<'_>, chain: Vec<i32>) -> i32 {
    vm.exec_command(chain, 0, vm.cfg.fm_int, &mut vec![])
        .unwrap();
    vm.pop_int().unwrap()
}

fn command(vm: &mut SceneVm<'_>, chain: Vec<i32>, mut args: Vec<Value>) {
    vm.exec_command(chain, 0, vm.cfg.fm_void, &mut args)
        .unwrap();
}

#[test]
fn low_effect_and_quake_access_preserves_higher_slots() {
    for (root, effects, quakes) in [
        (ELM_GLOBAL_SCREEN, ELM_SCREEN_EFFECT, ELM_SCREEN_QUAKE),
        (ELM_GLOBAL_FRONT, ELM_STAGE_EFFECT, ELM_STAGE_QUAKE),
    ] {
        let mut vm = test_vm();
        let effect = |i| vec![root, effects, ELM_ARRAY, i, ELM_EFFECT_X];
        let quake = |i, op| vec![root, quakes, ELM_ARRAY, i, op];
        vm.exec_assign(effect(3), 1, Value::Int(71)).unwrap();
        vm.exec_property(effect(0)).unwrap();
        vm.pop_int().unwrap();
        vm.exec_property(effect(3)).unwrap();
        assert_eq!(vm.pop_int().unwrap(), 71, "root {root}");
        assert_eq!(
            query(&mut vm, vec![root, effects, ELM_EFFECTLIST_GET_SIZE]),
            4,
            "root {root}"
        );
        command(
            &mut vm,
            quake(2, ELM_QUAKE_START_NOWAIT),
            vec![Value::Int(0), Value::Int(900)],
        );
        let check = |vm: &mut SceneVm<'_>, i| query(vm, quake(i, ELM_QUAKE_CHECK));
        assert_eq!(check(&mut vm, 2), 1);
        command(
            &mut vm,
            quake(0, ELM_QUAKE_START_NOWAIT),
            vec![Value::Int(0), Value::Int(500)],
        );
        assert_eq!(check(&mut vm, 0), 1);
        assert_eq!(check(&mut vm, 2), 1);
    }
}

#[test]
fn legacy_mono_targets_only_the_first_effect() {
    let mut vm = test_vm();
    let mono = |i| {
        vec![
            ELM_GLOBAL_SCREEN,
            ELM_SCREEN_EFFECT,
            ELM_ARRAY,
            i,
            ELM_EFFECT_MONO,
        ]
    };
    vm.exec_assign(mono(2), 1, Value::Int(73)).unwrap();
    vm.exec_assign(vec![ELM_GLOBAL_SCREEN, ELM_SCREEN_MONO], 1, Value::Int(128))
        .unwrap();
    for (chain, expected) in [
        (vec![ELM_GLOBAL_SCREEN, ELM_SCREEN_MONO], 128),
        (mono(0), 128),
        (mono(2), 73),
    ] {
        vm.exec_property(chain).unwrap();
        assert_eq!(vm.pop_int().unwrap(), expected);
    }
}

#[test]
fn ordinary_lists_report_configured_sizes_before_first_use() {
    let queries = [
        vec![ELM_GLOBAL_COUNTER, ELM_COUNTERLIST_GET_SIZE],
        vec![ELM_GLOBAL_FRAME_ACTION_CH, ELM_FRAMEACTIONLIST_GET_SIZE],
        vec![ELM_GLOBAL_MASK, ELM_MASKLIST_GET_SIZE],
        vec![ELM_GLOBAL_G00BUF, ELM_G00BUFLIST_GET_SIZE],
        vec![
            ELM_GLOBAL_SCREEN,
            ELM_SCREEN_EFFECT,
            ELM_EFFECTLIST_GET_SIZE,
        ],
    ];
    for (cfg, expected) in [
        ("", [16, 4, 16, 16, 4]),
        (
            "#COUNTER.CNT=7\n#FRAME_ACTION_CH.CNT=6\n#MASK.CNT=5\n#G00BUF.CNT=4\n#EFFECT.CNT=3",
            [7, 6, 5, 4, 3],
        ),
        (
            "#COUNTER.CNT=0\n#FRAME_ACTION_CH.CNT=0\n#MASK.CNT=0\n#G00BUF.CNT=0\n#EFFECT.CNT=0",
            [0; 5],
        ),
    ] {
        let mut vm = test_vm();
        vm.ctx.tables.gameexe = Some(GameexeConfig::from_text(cfg));
        assert_eq!(queries.clone().map(|q| query(&mut vm, q)), expected);
    }
}

#[test]
fn excall_zero_shares_main_counters_and_frame_actions() {
    let mut vm = test_vm();
    let alias = |op| vec![ELM_GLOBAL_EXCALL, ELM_ARRAY, 0, op];
    let mut counter = alias(ELM_EXCALL_COUNTER);
    counter.extend([ELM_ARRAY, 0, ELM_COUNTER_SET]);
    command(&mut vm, counter, vec![Value::Int(53)]);
    assert_eq!(
        query(
            &mut vm,
            vec![ELM_GLOBAL_COUNTER, ELM_ARRAY, 0, ELM_COUNTER_GET]
        ),
        53
    );
    let mut action = alias(ELM_EXCALL_FRAME_ACTION);
    action.push(ELM_FRAMEACTION_START);
    command(
        &mut vm,
        action,
        vec![Value::Int(88), Value::Str("ordinary".into())],
    );
    assert_eq!(
        vm.ctx.globals.frame_actions[&FORM_GLOBAL_FRAME_ACTION].end_time,
        88
    );
    let mut channel = alias(ELM_EXCALL_FRAME_ACTION_CH);
    channel.extend([ELM_ARRAY, 0, ELM_FRAMEACTION_START]);
    command(
        &mut vm,
        channel,
        vec![Value::Int(89), Value::Str("ordinary_ch".into())],
    );
    assert_eq!(
        vm.ctx.globals.frame_action_lists[&FORM_GLOBAL_FRAME_ACTION_CH][0].end_time,
        89
    );
}

#[test]
fn savepoint_never_uses_excall_storage() {
    let mut vm = test_vm();
    vm.current_scene_name = Some("main".into());
    command(&mut vm, vec![ELM_GLOBAL_EXCALL, ELM_EXCALL_ALLOC], vec![]);
    let system = |tail: &[i32]| [&[ELM_GLOBAL_EXCALL, ELM_ARRAY, 1][..], tail].concat();
    let counter = |op| system(&[ELM_EXCALL_COUNTER, ELM_ARRAY, 0, op]);
    command(&mut vm, counter(ELM_COUNTER_SET), vec![Value::Int(872)]);
    command(
        &mut vm,
        system(&[ELM_EXCALL_FRAME_ACTION, ELM_FRAMEACTION_START]),
        vec![Value::Int(80), Value::Str("system".into())],
    );
    command(
        &mut vm,
        system(&[
            ELM_EXCALL_FRAME_ACTION_CH,
            ELM_ARRAY,
            0,
            ELM_FRAMEACTION_START,
        ]),
        vec![Value::Int(90), Value::Str("system_ch".into())],
    );
    let targets = crate::runtime::forms::excall::tick_targets(&vm.ctx);
    for ordinary in [false, true] {
        if ordinary {
            command(
                &mut vm,
                vec![ELM_GLOBAL_COUNTER, ELM_ARRAY, 0, ELM_COUNTER_SET],
                vec![Value::Int(19)],
            );
            command(
                &mut vm,
                vec![ELM_GLOBAL_FRAME_ACTION, ELM_FRAMEACTION_START],
                vec![Value::Int(70), Value::Str("main".into())],
            );
            command(
                &mut vm,
                vec![
                    ELM_GLOBAL_FRAME_ACTION_CH,
                    ELM_ARRAY,
                    0,
                    ELM_FRAMEACTION_START,
                ],
                vec![Value::Int(60), Value::Str("main_ch".into())],
            );
        }
        assert_eq!(query(&mut vm, counter(ELM_COUNTER_GET)), 872);
        assert_eq!(
            vm.ctx.globals.frame_actions[&targets.frame_action_id].cmd_name,
            "system"
        );
        assert_eq!(
            vm.ctx.globals.frame_action_lists[&targets.frame_action_ch_list_id][0].cmd_name,
            "system_ch"
        );
        vm.build_local_save_snapshot();
        let bytes = &vm.ctx.local_save_snapshot.as_ref().unwrap().local_stream;
        let mut restored = test_vm();
        restored.parse_original_local_stream(bytes).unwrap();
        assert_eq!(
            query(
                &mut restored,
                vec![ELM_GLOBAL_COUNTER, ELM_ARRAY, 0, ELM_COUNTER_GET]
            ),
            if ordinary { 19 } else { 0 }
        );
        assert_eq!(
            restored.ctx.globals.frame_actions[&FORM_GLOBAL_FRAME_ACTION].cmd_name,
            if ordinary { "main" } else { "" }
        );
        let ch = restored
            .ctx
            .globals
            .frame_action_lists
            .get(&FORM_GLOBAL_FRAME_ACTION_CH)
            .and_then(|list| list.first());
        assert_eq!(
            ch.map(|a| a.cmd_name.as_str()).unwrap_or(""),
            if ordinary { "main_ch" } else { "" }
        );
    }
}

#[test]
fn mouse_flick_returns_millimeters_separately_from_pixels() {
    let mut vm = test_vm();
    let input = &mut vm.ctx.script_input;
    input.on_mouse_move(0, 0);
    input.on_mouse_down(VmMouseButton::Left);
    input.on_mouse_move(96, 0);
    input.on_mouse_up(VmMouseButton::Left);
    let flick = |op| vec![ELM_GLOBAL_MOUSE, ELM_MOUSE_LEFT, op];
    assert_eq!(query(&mut vm, flick(ELM_KEY_GET_FLICK_PIXEL)), 96);
    assert_eq!(query(&mut vm, flick(ELM_KEY_GET_FLICK_MM)), 25);
}

#[test]
fn g00_buffers_keep_preloads_alive_and_round_trip_slot_names() {
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root =
        TempDir(std::env::temp_dir().join(format!("siglus-g00buf-{}-{stamp}", std::process::id())));
    std::fs::create_dir_all(root.0.join("g00")).unwrap();
    std::fs::write(
        root.0.join("g00/bg.g00"),
        [0, 1, 0, 1, 0, 12, 0, 0, 0, 4, 0, 0, 0, 1, 10, 20, 30],
    )
    .unwrap();
    let make_vm = || {
        let mut vm = test_vm();
        vm.current_scene_name = Some("main".into());
        vm.ctx = crate::runtime::CommandContext::new(root.0.clone());
        vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#G00BUF.CNT=2"));
        vm
    };
    let mut vm = make_vm();
    let baseline = vm.ctx.images.resident_bytes();
    let slot = |i, op| vec![ELM_GLOBAL_G00BUF, ELM_ARRAY, i, op];
    for idx in [0, 1] {
        command(
            &mut vm,
            slot(idx, ELM_G00BUF_LOAD),
            vec![Value::Str("bg".into())],
        );
    }
    vm.ctx.images.release_recent_albums();
    assert!(vm.ctx.globals.g00buf.iter().all(Option::is_some));
    assert_eq!(vm.ctx.images.resident_bytes(), baseline + 4);
    command(&mut vm, slot(0, ELM_G00BUF_FREE), vec![]);
    assert!(vm.ctx.globals.g00buf[0].is_none());
    assert!(vm.ctx.globals.g00buf[1].is_some());
    let mut restored = make_vm();
    restored
        .parse_original_local_stream(&vm.build_original_local_stream())
        .unwrap();
    assert_eq!(
        restored.ctx.globals.g00buf_names,
        vec![None, Some("bg".into())]
    );
    assert!(restored.ctx.globals.g00buf[1].is_some());
    command(
        &mut restored,
        vec![ELM_GLOBAL_G00BUF, ELM_G00BUFLIST_FREE_ALL],
        vec![],
    );
    restored.ctx.images.release_recent_albums();
    assert_eq!(restored.ctx.images.resident_bytes(), baseline);
    assert_eq!(restored.ctx.globals.g00buf_names, vec![None, None]);
}

#[test]
fn untouched_screen_keeps_configured_size_across_save() {
    let mut vm = test_vm();
    vm.current_scene_name = Some("main".into());
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#EFFECT.CNT=6"));
    let mut restored = test_vm();
    restored.ctx.tables.gameexe = vm.ctx.tables.gameexe.clone();
    restored
        .parse_original_local_stream(&vm.build_original_local_stream())
        .unwrap();
    assert_eq!(
        query(
            &mut restored,
            vec![
                ELM_GLOBAL_SCREEN,
                ELM_SCREEN_EFFECT,
                ELM_EFFECTLIST_GET_SIZE
            ]
        ),
        6
    );
}

#[test]
fn explicit_resize_can_still_shrink_lists() {
    let mut vm = test_vm();
    for prefix in [
        vec![ELM_GLOBAL_SCREEN, ELM_SCREEN_EFFECT],
        vec![ELM_GLOBAL_STAGE, ELM_ARRAY, 1, ELM_STAGE_EFFECT],
    ] {
        let op = |code| [prefix.as_slice(), &[code]].concat();
        assert_eq!(query(&mut vm, op(ELM_EFFECTLIST_GET_SIZE)), 4);
        command(&mut vm, op(ELM_EFFECTLIST_RESIZE), vec![Value::Int(1)]);
        assert_eq!(query(&mut vm, op(ELM_EFFECTLIST_GET_SIZE)), 1);
    }
    let channels = |code| vec![ELM_GLOBAL_FRAME_ACTION_CH, code];
    command(
        &mut vm,
        vec![
            ELM_GLOBAL_FRAME_ACTION_CH,
            ELM_ARRAY,
            0,
            ELM_FRAMEACTION_START,
        ],
        vec![Value::Int(3), Value::Str("test".into())],
    );
    assert_eq!(query(&mut vm, channels(ELM_FRAMEACTIONLIST_GET_SIZE)), 4);
    command(
        &mut vm,
        channels(ELM_FRAMEACTIONLIST_RESIZE),
        vec![Value::Int(0)],
    );
    assert_eq!(query(&mut vm, channels(ELM_FRAMEACTIONLIST_GET_SIZE)), 0);
}

#[test]
fn indexed_configuration_is_still_supported_without_a_count() {
    let mut vm = test_vm();
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#MASK.002=1\n#G00BUF.005=1"));
    assert_eq!(
        query(&mut vm, vec![ELM_GLOBAL_MASK, ELM_MASKLIST_GET_SIZE]),
        3
    );
    assert_eq!(
        query(&mut vm, vec![ELM_GLOBAL_G00BUF, ELM_G00BUFLIST_GET_SIZE]),
        6
    );
}

fn camera(index: i32, op: i32) -> Vec<i32> {
    vec![
        ELM_GLOBAL_FRONT,
        ELM_STAGE_WORLD,
        ELM_ARRAY,
        index,
        ELM_WORLD_CAMERA_EYE_X_EVE,
        op,
    ]
}

#[test]
fn reading_world_zero_keeps_other_cameras_and_their_events() {
    let mut vm = test_vm();
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#WORLD.CNT=3"));
    let x = |i| {
        vec![
            ELM_GLOBAL_FRONT,
            ELM_STAGE_WORLD,
            ELM_ARRAY,
            i,
            ELM_WORLD_CAMERA_EYE_X,
        ]
    };
    vm.exec_assign(x(2), 1, Value::Int(731)).unwrap();
    assert_eq!(query(&mut vm, camera(2, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, x(0)), 0);
    assert_eq!(query(&mut vm, x(2)), 731);
    command(
        &mut vm,
        camera(2, ELM_INTEVENT_SET_REAL),
        vec![
            Value::Int(980),
            Value::Int(120),
            Value::Int(0),
            Value::Int(0),
        ],
    );
    assert_eq!(query(&mut vm, camera(0, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, camera(2, ELM_INTEVENT_CHECK)), 1);
    assert!(vm.ctx.needs_continuous_frame());
    command(&mut vm, camera(2, ELM_INTEVENT_WAIT), vec![]);
    vm.ctx.globals.tick_frame(200, 60, &[], None);
    assert!(vm.is_blocked());
    vm.ctx.globals.tick_frame(0, 61, &[], None);
    assert!(!vm.is_blocked());
    assert_eq!(query(&mut vm, camera(2, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, x(2)), 980);
}

#[test]
fn camera_wait_key_ends_only_the_waited_event() {
    let mut vm = test_vm();
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#WORLD.CNT=2"));
    for i in [0, 1] {
        command(
            &mut vm,
            camera(i, ELM_INTEVENT_TURN),
            vec![
                Value::Int(0),
                Value::Int(200),
                Value::Int(80),
                Value::Int(0),
                Value::Int(0),
            ],
        );
    }
    vm.exec_command(
        camera(1, ELM_INTEVENT_WAIT_KEY),
        0,
        vm.cfg.fm_int,
        &mut vec![],
    )
    .unwrap();
    assert!(vm.is_blocked());
    let ctx = &mut vm.ctx;
    assert!(ctx.wait.notify_movie_down_up(&mut ctx.globals, &ctx.ids, 1));
    assert!(!vm.is_blocked());
    assert_eq!(vm.ctx.pop().and_then(|v| v.as_i64()), Some(1));
    assert_eq!(query(&mut vm, camera(1, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, camera(0, ELM_INTEVENT_CHECK)), 1);
}

#[test]
fn frame_counter_commands_and_wait_resolve_the_live_owner() {
    let mut vm = test_vm();
    command(&mut vm, vec![ELM_GLOBAL_EXCALL, ELM_EXCALL_ALLOC], vec![]);
    let targets = crate::runtime::forms::excall::tick_targets(&vm.ctx);
    for prefix in [
        vec![ELM_GLOBAL_FRAME_ACTION],
        vec![ELM_GLOBAL_FRAME_ACTION_CH, ELM_ARRAY, 1],
        vec![
            ELM_GLOBAL_EXCALL,
            ELM_ARRAY,
            1,
            ELM_EXCALL_FRAME_ACTION_CH,
            ELM_ARRAY,
            1,
        ],
        vec![
            ELM_GLOBAL_FRONT,
            ELM_STAGE_OBJECT,
            ELM_ARRAY,
            0,
            ELM_OBJECT_FRAME_ACTION,
        ],
        vec![
            ELM_GLOBAL_FRONT,
            ELM_STAGE_OBJECT,
            ELM_ARRAY,
            0,
            ELM_OBJECT_FRAME_ACTION_CH,
            ELM_ARRAY,
            1,
        ],
    ] {
        let op = |code| [prefix.as_slice(), &[ELM_FRAMEACTION_COUNTER, code]].concat();
        command(&mut vm, op(ELM_COUNTER_SET), vec![Value::Int(731)]);
        assert_eq!(query(&mut vm, op(ELM_COUNTER_GET)), 731, "{prefix:?}");
        command(&mut vm, op(ELM_COUNTER_START_REAL), vec![]);
        assert_eq!(query(&mut vm, op(ELM_COUNTER_CHECK_ACTIVE)), 1);
        command(&mut vm, op(ELM_COUNTER_WAIT), vec![Value::Int(40)]);
        vm.ctx.globals.tick_frame(80, 20, &[], Some(targets));
        assert!(vm.is_blocked(), "{prefix:?}");
        vm.ctx.globals.tick_frame(0, 20, &[], Some(targets));
        assert!(!vm.is_blocked(), "{prefix:?}");
        assert_eq!(query(&mut vm, op(ELM_COUNTER_GET)), 40);
    }
}

#[test]
fn counter_wait_key_reports_decide_timeout_skip_and_removed_channel() {
    let mut vm = test_vm();
    let op = |code| {
        vec![
            ELM_GLOBAL_FRAME_ACTION_CH,
            ELM_ARRAY,
            0,
            ELM_FRAMEACTION_COUNTER,
            code,
        ]
    };
    for case in ["key", "timeout", "skip", "removed"] {
        command(&mut vm, op(ELM_COUNTER_START), vec![]);
        vm.exec_command(
            op(ELM_COUNTER_WAIT_KEY),
            0,
            vm.cfg.fm_int,
            &mut vec![Value::Int(30)],
        )
        .unwrap();
        assert!(vm.is_blocked());
        let ctx = &mut vm.ctx;
        match case {
            "key" => {
                assert!(
                    !ctx.wait
                        .notify_movie_down_up(&mut ctx.globals, &ctx.ids, -1)
                );
                assert!(ctx.wait.notify_movie_down_up(&mut ctx.globals, &ctx.ids, 1));
            }
            "timeout" => ctx.globals.tick_frame(30, 0, &[], None),
            "skip" => assert!(!ctx.wait.is_blocked(
                &mut ctx.bgm,
                &mut ctx.koe,
                &mut ctx.se,
                &mut ctx.pcm,
                &mut ctx.globals,
                &ctx.ids,
                true
            )),
            _ => {
                ctx.globals
                    .frame_action_lists
                    .remove(&FORM_GLOBAL_FRAME_ACTION_CH);
            }
        }
        assert!(!vm.is_blocked());
        assert_eq!(
            vm.ctx.pop().and_then(|v| v.as_i64()),
            Some(i64::from(case == "key"))
        );
        if case == "key" {
            assert_eq!(query(&mut vm, op(ELM_COUNTER_CHECK_ACTIVE)), 1);
        }
    }
}

#[test]
fn local_save_restores_camera_animation_and_channel_counter_in_progress() {
    let mut vm = test_vm();
    vm.current_scene_name = Some("main".into());
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#WORLD.CNT=3"));
    command(
        &mut vm,
        camera(2, ELM_INTEVENT_SET_REAL),
        vec![
            Value::Int(240),
            Value::Int(100),
            Value::Int(0),
            Value::Int(0),
        ],
    );
    let channel = |op| {
        vec![
            ELM_GLOBAL_FRAME_ACTION_CH,
            ELM_ARRAY,
            1,
            ELM_FRAMEACTION_COUNTER,
            op,
        ]
    };
    command(&mut vm, channel(ELM_COUNTER_START), vec![]);
    vm.ctx.globals.tick_frame(20, 30, &[], None);
    let bytes = vm.build_original_local_stream();
    let mut restored = test_vm();
    restored.ctx.tables.gameexe = vm.ctx.tables.gameexe.clone();
    restored.parse_original_local_stream(&bytes).unwrap();
    assert_eq!(query(&mut restored, camera(0, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut restored, camera(2, ELM_INTEVENT_CHECK)), 1);
    assert_eq!(query(&mut restored, channel(ELM_COUNTER_GET)), 20);
    restored.ctx.globals.tick_frame(10, 69, &[], None);
    assert_eq!(query(&mut restored, camera(2, ELM_INTEVENT_CHECK)), 1);
    restored.ctx.globals.tick_frame(0, 2, &[], None);
    assert_eq!(query(&mut restored, camera(2, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut restored, channel(ELM_COUNTER_GET)), 30);
}

#[test]
fn excall_camera_wait_is_independent_of_the_frozen_gameplay_stage() {
    let mut vm = test_vm();
    command(&mut vm, vec![ELM_GLOBAL_EXCALL, ELM_EXCALL_ALLOC], vec![]);
    let system = |op| {
        [
            &[ELM_GLOBAL_EXCALL, ELM_ARRAY, 1, ELM_EXCALL_FRONT][..],
            &camera(0, op)[1..],
        ]
        .concat()
    };
    for target in [camera(0, ELM_INTEVENT_SET), system(ELM_INTEVENT_SET)] {
        command(
            &mut vm,
            target,
            vec![
                Value::Int(200),
                Value::Int(20),
                Value::Int(0),
                Value::Int(0),
            ],
        );
    }
    command(&mut vm, system(ELM_INTEVENT_WAIT), vec![]);
    assert!(vm.is_blocked());
    let targets = crate::runtime::forms::excall::tick_targets(&vm.ctx);
    vm.ctx.globals.script.time_stop_flag = true;
    vm.ctx.globals.tick_frame(21, 21, &[], Some(targets));
    assert!(!vm.is_blocked());
    assert_eq!(query(&mut vm, system(ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, camera(0, ELM_INTEVENT_CHECK)), 1);
}

fn effect_x_targets() -> [(Vec<i32>, i32, i32); 3] {
    [
        (vec![ELM_GLOBAL_SCREEN], ELM_SCREEN_X, ELM_SCREEN_X_EVE),
        (
            vec![ELM_GLOBAL_MASK, ELM_ARRAY, 0],
            ELM_MASK_X,
            ELM_MASK_X_EVE,
        ),
        (
            vec![ELM_GLOBAL_FRONT, ELM_STAGE_EFFECT, ELM_ARRAY, 0],
            ELM_EFFECT_X,
            ELM_EFFECT_X_EVE,
        ),
    ]
}

fn rendered_x(vm: &SceneVm<'_>, root: &[i32]) -> i32 {
    let ctx = &vm.ctx;
    let g = &ctx.globals;
    let event = match root[0] {
        ELM_GLOBAL_SCREEN => &g.screen_forms[&ctx.ids.form_global_screen].effect_list[0].x,
        ELM_GLOBAL_MASK => &g.mask_lists[&ctx.ids.form_global_mask].masks[0].x_event,
        ELM_GLOBAL_FRONT => &g.stage_forms[&ctx.ids.form_global_stage].effect_lists[&1][0].x,
        _ => unreachable!(),
    };
    event.get_total_value()
}

fn move_x() -> Vec<Value> {
    vec![
        Value::Int(120),
        Value::Int(20),
        Value::Int(0),
        Value::Int(0),
    ]
}

#[test]
fn effect_x_named_start_applies_to_both_clocks() {
    for (root, x, event) in effect_x_targets() {
        for op in [ELM_INTEVENT_SET, ELM_INTEVENT_SET_REAL] {
            let mut vm = test_vm();
            let mut args = move_x();
            args.push(Value::NamedArg {
                id: 0,
                value: Box::new(Value::Int(40)),
            });
            command(&mut vm, [root.as_slice(), &[event, op]].concat(), args);
            vm.ctx.globals.tick_frame(10, 10, &[], None);
            assert_eq!(rendered_x(&vm, &root), 80, "{root:?} {op}");
            assert_eq!(
                query(&mut vm, [root.as_slice(), &[x]].concat()),
                120,
                "{root:?} {op}"
            );
        }
    }
}

#[test]
fn effect_x_real_time_survives_fast_forward_and_save() {
    let mut vm = test_vm();
    vm.current_scene_name = Some("main".into());
    for (root, _, event) in effect_x_targets() {
        command(
            &mut vm,
            [root.as_slice(), &[event, ELM_INTEVENT_SET_REAL]].concat(),
            move_x(),
        );
    }
    vm.ctx.globals.tick_frame(320, 10, &[], None);
    let bytes = vm.build_original_local_stream();
    let mut restored = test_vm();
    restored.parse_original_local_stream(&bytes).unwrap();
    for (root, x, event) in effect_x_targets() {
        for state in [&mut vm, &mut restored] {
            assert_eq!(rendered_x(state, &root), 60, "{root:?}");
            assert_eq!(
                query(state, [root.as_slice(), &[x]].concat()),
                120,
                "{root:?}"
            );
            assert_eq!(
                query(
                    state,
                    [root.as_slice(), &[event, ELM_INTEVENT_CHECK]].concat()
                ),
                1,
                "{root:?}"
            );
        }
    }
    restored.ctx.globals.tick_frame(0, 11, &[], None);
    for (root, x, event) in effect_x_targets() {
        assert_eq!(
            query(&mut restored, [root.as_slice(), &[x]].concat()),
            120,
            "{root:?}"
        );
        assert_eq!(
            query(
                &mut restored,
                [root.as_slice(), &[event, ELM_INTEVENT_CHECK]].concat()
            ),
            0,
            "{root:?}"
        );
    }
}

#[test]
fn effect_x_check_and_wait_key_track_the_actual_stage_event() {
    let event = |op| {
        vec![
            ELM_GLOBAL_FRONT,
            ELM_STAGE_EFFECT,
            ELM_ARRAY,
            1,
            ELM_EFFECT_X_EVE,
            op,
        ]
    };
    for skip in [false, true] {
        let mut vm = test_vm();
        command(&mut vm, event(ELM_INTEVENT_SET), move_x());
        assert_eq!(query(&mut vm, event(ELM_INTEVENT_CHECK)), 1);
        vm.exec_command(event(ELM_INTEVENT_WAIT_KEY), 0, vm.cfg.fm_int, &mut vec![])
            .unwrap();
        assert!(vm.is_blocked());
        let ctx = &mut vm.ctx;
        if skip {
            assert!(ctx.wait.notify_movie_down_up(&mut ctx.globals, &ctx.ids, 1));
        } else {
            ctx.globals.tick_frame(21, 0, &[], None);
        }
        assert!(!vm.is_blocked());
        assert_eq!(vm.ctx.pop().and_then(|v| v.as_i64()), Some(i64::from(skip)));
        assert_eq!(query(&mut vm, event(ELM_INTEVENT_CHECK)), 0);
    }
}

#[test]
fn effect_x_keeps_frames_running_only_while_active() {
    for (root, _, event) in effect_x_targets() {
        let mut vm = test_vm();
        assert!(!vm.ctx.needs_continuous_frame());
        command(
            &mut vm,
            [root.as_slice(), &[event, ELM_INTEVENT_SET]].concat(),
            move_x(),
        );
        assert!(vm.ctx.needs_continuous_frame(), "{root:?}");
        vm.ctx.globals.script.time_stop_flag = true;
        assert!(!vm.ctx.needs_continuous_frame(), "{root:?}");
        vm.ctx.globals.script.time_stop_flag = false;
        vm.ctx.globals.tick_frame(21, 0, &[], None);
        assert!(!vm.ctx.needs_continuous_frame(), "{root:?}");
    }
}

#[test]
fn repeating_effects_use_the_selected_clock_after_delay() {
    for (root, _, event) in effect_x_targets() {
        for (op, expected) in [
            (ELM_INTEVENT_LOOP, 30),
            (ELM_INTEVENT_TURN, 90),
            (ELM_INTEVENT_LOOP_REAL, 60),
            (ELM_INTEVENT_TURN_REAL, 60),
        ] {
            let mut vm = test_vm();
            let target = |op| [root.as_slice(), &[event, op]].concat();
            command(
                &mut vm,
                target(op),
                vec![
                    Value::Int(0),
                    Value::Int(120),
                    Value::Int(20),
                    Value::Int(5),
                    Value::Int(0),
                ],
            );
            vm.ctx.globals.tick_frame(30, 15, &[], None);
            assert_eq!(rendered_x(&vm, &root), expected, "{root:?} {op}");
            assert_eq!(query(&mut vm, target(ELM_INTEVENT_CHECK)), 1);
            command(&mut vm, target(ELM_INTEVENT_END), vec![]);
            assert_eq!(query(&mut vm, target(ELM_INTEVENT_CHECK)), 0);
        }
    }
}

#[test]
fn generic_event_named_start_keeps_the_default_value() {
    let mut vm = test_vm();
    let id = FM_INTEVENTLIST as u32;
    vm.ctx.vm_call = Some(crate::runtime::VmCallMeta {
        element: vec![FM_INTEVENTLIST, ELM_ARRAY, 0, ELM_INTEVENT_SET],
        ..Default::default()
    });
    let mut args = move_x();
    args.push(Value::NamedArg {
        id: 0,
        value: Box::new(Value::Int(40)),
    });
    assert!(crate::runtime::forms::int_event::dispatch(&mut vm.ctx, id, &args).unwrap());
    vm.ctx.globals.tick_frame(10, 0, &[], None);
    let event = &vm.ctx.globals.int_event_lists[&id][0];
    assert_eq!(event.def_value, 0);
    assert_eq!(event.get_total_value(), 80);
}

#[test]
fn frozen_stage_only_requests_frames_for_live_excall_effects() {
    let mut vm = test_vm();
    command(&mut vm, vec![ELM_GLOBAL_EXCALL, ELM_EXCALL_ALLOC], vec![]);
    let event = |root: &[i32], op| {
        [
            root,
            &[ELM_STAGE_EFFECT, ELM_ARRAY, 0, ELM_EFFECT_X_EVE, op],
        ]
        .concat()
    };
    let normal = &[ELM_GLOBAL_FRONT];
    let system = &[ELM_GLOBAL_EXCALL, ELM_ARRAY, 1, ELM_EXCALL_FRONT];
    let targets = crate::runtime::forms::excall::tick_targets(&vm.ctx);
    command(&mut vm, event(normal, ELM_INTEVENT_SET_REAL), move_x());
    vm.ctx.globals.script.stage_time_stop_flag = true;
    assert!(!vm.ctx.needs_continuous_frame());
    command(&mut vm, event(system, ELM_INTEVENT_SET_REAL), move_x());
    assert!(vm.ctx.needs_continuous_frame());
    vm.ctx.globals.tick_frame(100, 10, &[], Some(targets));
    assert_eq!(query(&mut vm, event(system, ELM_INTEVENT_CHECK)), 1);
    vm.ctx.globals.tick_frame(0, 10, &[], Some(targets));
    assert_eq!(query(&mut vm, event(system, ELM_INTEVENT_CHECK)), 0);
    assert_eq!(query(&mut vm, event(normal, ELM_INTEVENT_CHECK)), 1);
    assert!(!vm.ctx.needs_continuous_frame());
    vm.ctx.globals.script.stage_time_stop_flag = false;
    assert!(vm.ctx.needs_continuous_frame());
}

#[test]
fn world_orbit_resumes_after_save_without_shifting_other_worlds() {
    let mut vm = test_vm();
    vm.current_scene_name = Some("main".into());
    vm.ctx.tables.gameexe = Some(GameexeConfig::from_text("#WORLD.CNT=2"));
    let op = |i, code| vec![ELM_GLOBAL_FRONT, ELM_STAGE_WORLD, ELM_ARRAY, i, code];
    command(
        &mut vm,
        op(0, ELM_WORLD_SET_CAMERA_EYE),
        vec![Value::Int(100), Value::Int(80), Value::Int(0)],
    );
    command(
        &mut vm,
        op(0, ELM_WORLD_SET_CAMERA_EVE_XZ_ROTATE),
        vec![
            Value::Int(0),
            Value::Int(100),
            Value::Int(100),
            Value::Int(10),
            Value::Int(0),
        ],
    );
    vm.exec_assign(op(0, ELM_WORLD_ORDER), 1, Value::Int(17))
        .unwrap();
    vm.exec_assign(op(1, ELM_WORLD_CAMERA_VIEW_ANGLE), 1, Value::Int(700))
        .unwrap();
    vm.ctx.globals.tick_frame(35, 0, &[], None);
    let data = vm.build_original_local_stream();
    let mut restored = test_vm();
    restored.ctx.tables.gameexe = vm.ctx.tables.gameexe.clone();
    restored.parse_original_local_stream(&data).unwrap();
    assert_eq!(query(&mut restored, op(0, ELM_WORLD_ORDER)), 17);
    assert_eq!(
        query(&mut restored, op(1, ELM_WORLD_CAMERA_VIEW_ANGLE)),
        700
    );
    for (delta, expected) in [(25, (70, 70)), (50, (0, 100))] {
        restored.ctx.globals.tick_frame(delta, 0, &[], None);
        let w = &restored.ctx.globals.stage_forms[&restored.ctx.ids.form_global_stage].world_lists
            [&1][0];
        assert_eq!(
            (
                w.camera_eye_x.get_total_value(),
                w.camera_eye_z.get_total_value()
            ),
            expected
        );
        assert_eq!(w.camera_eye_xz_eve.is_active(), delta == 25);
    }
}

#[test]
fn world_arrays_read_native_and_compact_records_at_nonzero_offsets() {
    use crate::original_save::{NativeLocalLayout, OriginalStreamReader, OriginalStreamWriter};
    for (layout, width) in [
        (NativeLocalLayout::ShortElements, 48),
        (NativeLocalLayout::Early, 428),
        (NativeLocalLayout::Indexed, 428),
        (NativeLocalLayout::Legacy, 424),
        (NativeLocalLayout::Current, 424),
        (NativeLocalLayout::Legacy, 444),
        (NativeLocalLayout::Current, 444),
    ] {
        let mut out = OriginalStreamWriter::new();
        out.push_i32(123);
        out.push_fixed_items(&[0, 1], |w, i| {
            w.push_i32(1);
            w.push_padding(if width == 48 { 9 * 4 } else { 9 * 44 });
            w.push_i32(450 + i);
            w.push_i32(50 + i);
            if width == 428 || width == 444 {
                for n in [31 + i, 120, 7, 0, 2] {
                    w.push_i32(n);
                }
            }
            if width == 424 || width == 444 {
                for n in [81 + i, 92 + i, 1, 0] {
                    w.push_i32(n);
                }
            }
        });
        out.push_i32(456);
        let bytes = out.into_inner();
        let mut rd = OriginalStreamReader::new(&bytes);
        rd.layout = layout;
        assert_eq!(rd.i32().unwrap(), 123);
        assert_eq!(rd.fixed_record_size().unwrap(), Some(width));
        let worlds = SceneVm::read_world_list(&mut rd).unwrap();
        assert_eq!(worlds.len(), 2);
        let world = &worlds[1];
        assert_eq!(world.camera_view_angle, 451);
        assert_eq!(world.mono, 51);
        if width == 428 || width == 444 {
            let orbit = &world.camera_eye_xz_eve;
            assert_eq!(
                (
                    orbit.cur_time,
                    orbit.end_time,
                    orbit.delay_time,
                    orbit.loop_type,
                    orbit.speed_type
                ),
                (32, 120, 7, 0, 2)
            );
        } else {
            assert!(!world.camera_eye_xz_eve.is_active());
        }
        if width == 424 || width == 444 {
            assert_eq!(
                (world.order, world.layer, world.wipe_copy, world.wipe_erase),
                (82, 93, 1, 0)
            );
        }
        assert_eq!(rd.i32().unwrap(), 456);
    }
}
