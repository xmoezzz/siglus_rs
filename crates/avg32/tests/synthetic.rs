//! Engine behaviour on small hand-assembled scenarios.

use std::path::{Path, PathBuf};

use avg32::{Avg32Engine, EngineOptions, Key};

/// AVG32 compact number (`0x80` marks a variable reference).
fn num(value: i32) -> Vec<u8> {
    encode(value as u32, false)
}

fn var(index: i32) -> Vec<u8> {
    encode(index as u32, true)
}

fn encode(value: u32, variable: bool) -> Vec<u8> {
    let mut length = 1;
    while length < 5 && (value >> 4) >> (8 * (length - 1)) != 0 {
        length += 1;
    }
    let mut out =
        vec![((length as u8) << 4) | (value & 0x0f) as u8 | if variable { 0x80 } else { 0 }];
    for byte in 0..length - 1 {
        out.push(((value >> 4) >> (8 * byte)) as u8);
    }
    out
}

struct Menu {
    id: u8,
    title: &'static str,
    subs: Vec<(u8, &'static str)>,
}

/// A `TPC32` scene; `menus` adds a scenario-menu header whose blocks follow
/// `code` (which must then end with the `0x00` menu point).
fn scene(code: &[u8], menus: &[Menu], blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"TPC32".to_vec();
    bytes.extend_from_slice(&[0; 0x13]);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let mut fixed = [0u8; 0x30];
    fixed[0x08..0x0c].copy_from_slice(&1u32.to_le_bytes());
    fixed[0x0c..0x10].copy_from_slice(&(menus.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&fixed);
    let mut strings: Vec<&str> = Vec::new();
    for menu in menus {
        bytes.extend_from_slice(&[menu.id, menu.subs.len() as u8]);
        strings.push(menu.title);
        for (id, title) in &menu.subs {
            bytes.extend_from_slice(&[*id, 1]);
            strings.push(title);
            bytes.push(0); // one repetition, no flag conditions
        }
    }
    for text in strings {
        bytes.push(text.len() as u8 + 1);
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
    }
    let mut trailer = [0u8; 0x13];
    trailer[0x0f..0x13].copy_from_slice(&(code.len().max(1) as u32).to_le_bytes());
    bytes.extend_from_slice(&trailer);
    bytes.extend_from_slice(code);
    for block in blocks {
        bytes.extend_from_slice(&(block.len() as u32).to_le_bytes());
        bytes.extend_from_slice(block);
    }
    bytes
}

fn game(scenes: &[(i32, Vec<u8>)]) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "avg32-synthetic-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("DAT")).unwrap();
    std::fs::create_dir_all(root.join("PDT")).unwrap();
    std::fs::write(
        root.join("GAMEEXE.INI"),
        "#SEEN_START=001\n#DIRC.TXT=\"DAT\" =N\n#DIRC.PDT=\"PDT\" =N\n#MESSAGE_SIZE=020,003\n\
#MSG_MOJI_SIZE=012,024\n#WINDOW_MSG_POS=020,340\n#SEL_BLINK_COUNT=000\n#SEL_BLINK_SPEED=000\n",
    )
    .unwrap();
    for (number, bytes) in scenes {
        std::fs::write(root.join("DAT").join(format!("SEEN{number:03}.TXT")), bytes).unwrap();
    }
    root
}

fn open(root: &Path) -> Avg32Engine {
    Avg32Engine::open(
        root,
        EngineOptions {
            audio: false,
            virtual_clock: true,
            persist: false,
            ..EngineOptions::default()
        },
    )
    .unwrap()
}

fn frames(engine: &mut Avg32Engine, count: usize, input: impl Fn(usize, &mut Avg32Engine)) {
    for frame in 0..count {
        input(frame, engine);
        engine.tick();
        engine.advance_clock(20);
    }
}

fn value(engine: &Avg32Engine, index: i32) -> i32 {
    engine.system().flags.value(index)
}

fn end() -> Vec<u8> {
    // `0x60:20`: quit.
    vec![0x60, 0x20]
}

#[test]
fn arithmetic_conditions_and_strings() {
    let mut code = Vec::new();
    code.extend([0x3b].iter().chain(num(1).iter()).chain(num(40).iter())); // V1 = 40
    code.extend([0x3c].iter().chain(num(1).iter()).chain(num(2).iter())); // V1 += 2
    code.extend([0x3b].iter().chain(num(2).iter()).chain(num(1).iter())); // V2 = 1
    code.extend([0x49].iter().chain(num(3).iter()).chain(var(2).iter())); // V3 = V[V2] (indirect)
    // if (V1 == 42) skip the next assignment
    code.push(0x15);
    code.extend(
        [0x28, 0x3b]
            .iter()
            .chain(num(1).iter())
            .chain(num(42).iter())
            .chain([0x29].iter()),
    );
    let jump_at = code.len();
    code.extend_from_slice(&0u32.to_le_bytes());
    code.extend([0x3b].iter().chain(num(4).iter()).chain(num(99).iter())); // V4 = 99 (true branch)
    let target = code.len() as u32;
    code[jump_at..jump_at + 4].copy_from_slice(&target.to_le_bytes());
    // Str[0] = "12"; V5 = atoi(Str[0]); V6 = strlen(Str[0])
    code.extend(
        [0x59, 0x01]
            .iter()
            .chain(num(0).iter())
            .chain(b"12\0".iter()),
    );
    code.extend(
        [0x59, 0x08]
            .iter()
            .chain(num(0).iter())
            .chain(num(5).iter()),
    );
    code.extend(
        [0x59, 0x02]
            .iter()
            .chain(num(6).iter())
            .chain(num(0).iter()),
    );
    // V7 = 100 * 3 / 4 via percentage command 0x5f:10 (3 of 4 = 75)
    code.extend(
        [0x5f, 0x10]
            .iter()
            .chain(num(7).iter())
            .chain(num(3).iter())
            .chain(num(4).iter()),
    );
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut engine = open(&root);
    frames(&mut engine, 10, |_, _| {});
    assert_eq!(value(&engine, 1), 42);
    assert_eq!(value(&engine, 3), 42, "indirect index goes through V2");
    assert_eq!(value(&engine, 4), 99, "true condition falls through");
    assert_eq!(value(&engine, 5), 12);
    assert_eq!(value(&engine, 6), 2);
    assert_eq!(value(&engine, 7), 75);
    assert!(!engine.running());
}

#[test]
fn calls_and_returns_share_one_stack_across_scenes() {
    // SEEN001: call SEEN002; V1 += 1; local call; quit.
    let mut first = Vec::new();
    first.extend([0x16, 0x02].iter().chain(num(2).iter()));
    first.extend([0x3c].iter().chain(num(1).iter()).chain(num(1).iter()));
    first.push(0x1b);
    let call_at = first.len();
    first.extend_from_slice(&0u32.to_le_bytes());
    first.extend(end());
    let subroutine = first.len() as u32;
    first[call_at..call_at + 4].copy_from_slice(&subroutine.to_le_bytes());
    first.extend([0x3c].iter().chain(num(2).iter()).chain(num(5).iter()));
    first.extend([0x20, 0x01]);
    // SEEN002: V1 = 10; return to caller scene.
    let mut second = Vec::new();
    second.extend([0x3b].iter().chain(num(1).iter()).chain(num(10).iter()));
    second.extend([0x20, 0x02]);
    let root = game(&[(1, scene(&first, &[], &[])), (2, scene(&second, &[], &[]))]);
    let mut engine = open(&root);
    frames(&mut engine, 10, |_, _| {});
    assert_eq!(value(&engine, 1), 11);
    assert_eq!(value(&engine, 2), 5);
    assert!(engine.system().flags.stack().is_empty());
    assert!(!engine.running());
}

#[test]
fn choices_number_hidden_items_and_honour_colours() {
    // 0x58:02 V10 { "A", (V1==1)"B" (hidden), "C" (disabled, colour 2), "D" }
    let mut code = Vec::new();
    code.extend([0x58, 0x02].iter().chain(num(10).iter()));
    code.extend([0x22, 0x00]);
    code.extend([0xff].iter().chain(b"A\0".iter()));
    code.push(0x00);
    code.extend(
        [0x28, 0x3b]
            .iter()
            .chain(num(1).iter())
            .chain(num(1).iter())
            .chain([0x29].iter()),
    );
    code.extend([0xff].iter().chain(b"B\0".iter()));
    code.push(0x00);
    // ((V0 == 0) $58 $22 colour): shown in colour 2 but not selectable.
    code.extend(
        [0x28, 0x28, 0x3b]
            .iter()
            .chain(num(0).iter())
            .chain(num(0).iter())
            .chain([0x29, 0x58, 0x22].iter())
            .chain(num(2).iter())
            .chain([0x29].iter()),
    );
    code.extend([0xff].iter().chain(b"C\0".iter()));
    code.push(0x00);
    code.extend([0xff].iter().chain(b"D\0".iter()));
    code.push(0x00);
    code.push(0x23);
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut engine = open(&root);
    // Down x2 skips the disabled "C" and lands on "D"; Enter confirms.
    frames(&mut engine, 60, |frame, engine| match frame {
        5 | 8 => engine.key_down(Key::Down),
        12 => engine.key_down(Key::Enter),
        _ => {}
    });
    assert_eq!(
        value(&engine, 10),
        4,
        "D is the fourth item including hidden B"
    );
}

#[test]
fn scenario_menu_runs_the_chosen_block_and_returns() {
    let block_a = {
        let mut block = Vec::new();
        block.extend([0x3b].iter().chain(num(1).iter()).chain(num(11).iter()));
        block.push(0x00);
        block
    };
    let block_b = {
        let mut block = Vec::new();
        block.extend([0x3b].iter().chain(num(1).iter()).chain(num(22).iter()));
        block.push(0x00);
        block
    };
    let menus = [
        Menu {
            id: 1,
            title: "first",
            subs: vec![(1, "a")],
        },
        Menu {
            id: 1,
            title: "second",
            subs: vec![(1, "b")],
        },
    ];
    let root = game(&[(1, scene(&[0x00], &menus, &[block_a, block_b]))]);
    let mut engine = open(&root);
    frames(&mut engine, 40, |frame, engine| match frame {
        3 | 5 => engine.key_down(Key::Down),
        8 => engine.key_down(Key::Enter),
        _ => {}
    });
    assert_eq!(value(&engine, 1), 22, "second chapter's block ran");
}

#[test]
fn snapshots_pump_for_ten_ms_and_clip_the_last_bank() {
    let mut code = vec![6];
    code.extend(num(3100));
    code.extend([8, 1, 8, 16]);
    code.extend(num(1950));
    code.extend([8, 17]);
    code.extend(num(1998));
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    e.system_mut().flags.set_value(1978, -1);
    e.system_mut().set_scan_code(48, true);
    e.tick();
    e.advance_clock(9);
    e.key_down(Key::Enter);
    e.tick();
    assert_eq!(value(&e, 1978), -1);
    e.advance_clock(1);
    e.tick();
    assert_eq!(value(&e, 1978), 2);
    assert_eq!(value(&e, 1998), 2);
    e.advance_clock(10);
    e.tick();
    assert_eq!(value(&e, 1998), 0);
    assert!(!e.running());
    assert!(e.take_warnings().is_empty());
}

#[test]
fn grid_selects_tiles_by_values_or_bits_and_only_presents_destination_zero() {
    for selector in [1, 2] {
        let mut code = vec![0x65, selector];
        for v in [10, 5, 7, 1, 1, 2, 3, 2, 3, 0, 1, 2, 1, 2, 1, 4, 6, 2] {
            code.extend(num(v));
        }
        code.extend(end());
        let root = game(&[(1, scene(&code, &[], &[]))]);
        let mut e = open(&root);
        let sys = e.system_mut();
        sys.flags.set_value(10, -3);
        sys.flags.set_bit(11, true);
        sys.flags.set_bit(12, true);
        let gfx = &mut sys.gfx;
        for (p, x, y, r) in [(1, 1, 2, 18), (1, 3, 2, 27), (1, 1, 5, 31), (2, 4, 6, 49)] {
            let buf = gfx.ensure(p);
            buf.set_pixel(buf.at(x, y), [r, 0, 0]);
        }
        let pos = gfx.display().at(5, 7);
        gfx.display_mut().mask[pos] = 83;
        e.tick();
        let gfx = &e.system().gfx;
        let red = |x, y| gfx.screen()[gfx.display().at(x, y) * 3];
        assert_eq!(
            [red(5, 7), red(8, 7), red(5, 11), red(8, 11)],
            if selector == 1 {
                [18, 49, 49, 0]
            } else {
                [49, 27, 31, 0]
            }
        );
        assert_eq!(gfx.display().mask[pos], 83);
        e.tick();
        assert!(!e.running());
    }
}

// A TPC32 with real length-prefixed scripts. Each action is a flag
// followed by a little-endian packed destination.
fn branch_scene(main: &[u8], first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut data = scene(&[], &[], &[]);
    data.truncate(0x50);
    data[0x20] = 1;
    data[0x2c] = 1;
    data.extend([1, 1, 1, 2, 2, 0x81, 1, 0, 0, 0x20, 0, 0]);
    data.extend([2, b'M', 0, 2, b'S', 0]);
    for block in [&[0u8][..], &[0], &[0], main, first, second] {
        data.extend((block.len() as i32).to_le_bytes());
        data.extend(block);
    }
    data
}

#[test]
fn scenario_menu_actions_apply_on_return_and_query_reads_its_destination() {
    let data = branch_scene(
        &[0x30, 1, 0x11, 0],
        &[0x30, 1, 0x12, 0],
        &[0x30, 1, 0x13, 0x3b, 0x14, 0x19, 0x60, 0x20],
    );
    let root = game(&[(1, data)]);
    let mut e = open(&root);
    e.system_mut().flags.set_value(3, 55);
    frames(&mut e, 22, |_, _| {});
    assert_eq!(
        [value(&e, 1), value(&e, 2), value(&e, 3), value(&e, 4)],
        [1, 1, 0, 9]
    );
    assert!(e.take_warnings().is_empty());
    assert!(!e.running());
}

#[test]
fn scenario_menu_resets_consume_the_entire_seen_list() {
    let main = [
        0x2f, 1, 0x11, 0x11, 0x12, 0x30, 1, 0x11, 0x31, 1, 0x12, 0x13, 0, 0x30, 1, 0x12, 0x31, 1,
        0x12, 0x11, 0, 0x30, 1, 0x13, 0x2f, 1, 0x11, 0x11, 0x12, 0x31, 2, 0x30, 1, 0x14, 0x60,
        0x20,
    ];
    let root = game(&[(1, branch_scene(&main, &[0], &[0]))]);
    let mut e = open(&root);
    frames(&mut e, 12, |_, _| {});
    assert_eq!(
        [value(&e, 1), value(&e, 2), value(&e, 3), value(&e, 4)],
        [0, 0, 1, 1]
    );
    assert!(!e.running());
    assert!(e.take_warnings().is_empty());
}

#[test]
fn popup_switch_is_reversible_and_keeps_raw_item_values() {
    let code = [
        0x74, 2, 0x11, 0x74, 1, 0x11, 0x74, 2, 0x10, 0x74, 1, 0x12, 0x74, 4, 0x13, 0x17, 0x74, 3,
        0x13, 0x13, 0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    e.tick();
    e.system_mut().open_context_menu();
    assert!(e.system().menu.is_none());
    frames(&mut e, 5, |_, _| {});
    e.system_mut().open_context_menu();
    assert!(e.system().menu.is_some());
    assert_eq!([value(&e, 1), value(&e, 2), value(&e, 3)], [1, 0, 7]);
}

#[test]
#[ignore = "requires AVG32_DATA_ROOT with the 1613 scenario archive"]
fn parse_all_installed_1613_headers_without_running_scripts() {
    let game = avg32::Avg32Game::open(std::env::var_os("AVG32_DATA_ROOT").unwrap()).unwrap();
    let names = game.scene_names();
    assert!(!names.is_empty());
    for name in names {
        let data = game.read_scene(&name).unwrap();
        let header = avg32::Avg32SceneHeader::parse(&data).unwrap();
        assert!(header.code_offset < data.len());
        assert_eq!(
            header.code_offset + header.menu_start as usize + 1,
            data.len(),
            "{name}"
        );
    }
}

#[test]
fn retained_main_block_is_selected_on_reentry() {
    let mut one = scene(&[], &[], &[]);
    one.truncate(0x50);
    one[0x20] = 1;
    one[0x28] = 2;
    for block in [
        &[0][..],
        &[0],
        &[0],
        &[0x2c, 1, 0x12, 0x16, 1, 0x12, 0],
        &[0x3b, 0x11, 0x17, 0x60, 0x20],
    ] {
        one.extend((block.len() as i32).to_le_bytes());
        one.extend(block);
    }
    let two = scene(&[0x16, 1, 0x11], &[], &[]);
    let root = game(&[(1, one), (2, two)]);
    let mut e = open(&root);
    frames(&mut e, 4, |_, _| {});
    assert_eq!(value(&e, 1), 7);
    assert!(!e.running());
}

#[test]
fn menu_mask_changes_affect_the_current_group_and_preserve_indices() {
    let menus = [
        Menu {
            id: 1,
            title: "A",
            subs: vec![(1, "a")],
        },
        Menu {
            id: 0,
            title: "B",
            subs: vec![(1, "b"), (0, "c")],
        },
    ];
    let main = [
        0x2d, 1, 0x11, 0x2d, 2, 0x12, 0x2d, 3, 0x12, 0x11, 0x2d, 4, 0x12, 0x12, 0x2e, 1, 0x13,
        0x2e, 2, 0x12, 0x12, 0,
    ];
    let data = scene(
        &main,
        &menus,
        &[end(), end(), vec![0x3b, 0x14, 0x19, 0x60, 0x20]],
    );
    let root = game(&[(1, data)]);
    let mut e = open(&root);
    frames(&mut e, 80, |i, e| match i % 6 {
        3 => e.key_down(Key::Down),
        5 => e.key_down(Key::Enter),
        _ => {}
    });
    assert_eq!(value(&e, 4), 9);
    assert!(!e.running());
}

#[test]
fn auxiliary_window_uses_its_own_text_and_restores_the_main_geometry() {
    let code = [0x1a, 0xfe, b'A', 0, 0x03, 0x1a, 0x60, 0x20];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    e.system_mut().ini_mut().sub_pos = [44, 33];
    frames(&mut e, 20, |_, _| {});
    let sys = e.system();
    assert_eq!(
        [sys.ini().win_x, sys.ini().win_y, sys.ini().mes_y],
        [44, 33, 1]
    );
    assert!(sys.mes.shown && sys.mes.buf.contains(&b'A'));
    e.key_down(Key::Enter);
    frames(&mut e, 5, |_, _| {});
    let sys = e.system();
    assert_eq!(
        [sys.ini().win_x, sys.ini().win_y, sys.ini().mes_y],
        [20, 340, 3]
    );
    assert!(sys.mes.buf.is_empty());
}

// Give the child a private save root without changing the environment of
// other tests or inheriting an installed title's SAVE.INI.
#[test]
fn menu_slot_resumes_at_block_relative_pc_after_restart() {
    if std::env::var_os("AVG32_TEST_SLOT_CHILD").is_none() {
        let root = game(&[
            (
                1,
                branch_scene(
                    &[0],
                    &[0],
                    &[
                        0x60, 0x03, 0x11, 0x16, 2, 0x12, 0x1c, 11, 0, 0, 0, 0x3b, 0x15, 0x17, 0x60,
                        0x20,
                    ],
                ),
            ),
            (
                2,
                scene(
                    &[0x60, 3, 0x12, 0x3b, 0x28, 0x3e, 0x19, 0x60, 1, 0x20, 2],
                    &[],
                    &[],
                ),
            ),
        ]);
        for phase in ["write", "read"] {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "menu_slot_resumes_at_block_relative_pc_after_restart",
                ])
                .env("AVG32_TEST_SLOT_CHILD", phase)
                .env("AVG32_SAVE_DIR", &root)
                .env("AVG32_VERSION", "1613")
                .status()
                .unwrap();
            assert!(result.success());
        }
        std::fs::remove_dir_all(root).unwrap();
        return;
    }
    let root = PathBuf::from(std::env::var_os("AVG32_SAVE_DIR").unwrap());
    assert!(
        root.starts_with(std::env::temp_dir())
            && root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("avg32-synthetic-")
    );
    let start = || {
        Avg32Engine::open(
            &root,
            EngineOptions {
                audio: false,
                virtual_clock: true,
                persist: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    if std::env::var("AVG32_TEST_SLOT_CHILD").unwrap() == "write" {
        let mut e = start();
        frames(&mut e, 20, |_, _| {});
        assert_eq!(value(&e, 5), 7);
        return;
    }
    let path = root.join("SAVE.INI");
    let mut raw = std::fs::read(&path).unwrap();
    // 60:01 changed V1000 after both slots were written.
    assert_eq!(&raw[0x80..0x84], &9i32.to_le_bytes());
    let slot = &mut raw[0x1468..];
    assert_eq!(&slot[0x34..0x41], &[1, 0, 0, 0, 1, 0, 0, 0, 1, 1, 0, 1, 1]);
    assert_eq!(slot[0x38 + 40], 1);
    assert_eq!(&slot[0x14382..0x14386], &3i32.to_le_bytes());
    // Second slot is inside SEEN002. Its return jumps relative to
    // the second menu block in SEEN001, past a four-byte address.
    let caller = &slot[0x20000 + 0x1447a..];
    let words: Vec<_> = caller
        .chunks_exact(4)
        .take(6)
        .map(|w| i32::from_le_bytes(w.try_into().unwrap()))
        .collect();
    assert_eq!(words, [1, 1, 1, 0, 0, 6]);
    for index in [1, 0] {
        let mut restored = start();
        restored.load(index);
        restored.tick();
        assert_eq!(value(&restored, 5), 0);
        frames(&mut restored, 230, |_, _| {});
        assert_eq!(value(&restored, 5), 7);
        assert!(!restored.running());
        assert!(restored.system().flags.stack().is_empty());
    }
    // An invalid selected block must not replace live flags.
    slot[0x38 + 40] = 25;
    std::fs::write(&path, raw).unwrap();
    let mut clean = start();
    clean.system_mut().flags.set_value(5, 91);
    assert_eq!(clean.system_mut().load(0), None);
    assert_eq!(value(&clean, 5), 91);
}

#[test]
#[ignore = "requires the audited AVG3216M.EXE in AVG32_DATA_ROOT"]
fn installed_1613_dispatch_table_matches_inventory() {
    let root = PathBuf::from(std::env::var_os("AVG32_DATA_ROOT").unwrap());
    let image = std::fs::read(root.join("AVG3216M.EXE")).unwrap();
    // 426CEE selects an address through two jump tables. Zero is handled
    // before dispatch. Do not count the default diagnostic as an instruction.
    let mut addresses = std::collections::BTreeSet::new();
    let mut count = 0;
    for (op, &selector) in (1u8..=255).zip(&image[0x29efc..0x29efc + 255]) {
        let offset = 0x29e1c + usize::from(selector) * 4;
        assert!(offset < 0x29efc);
        let address = u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap());
        let registered = matches!(op,1..=6 | 8 | 0x0b..=0x0c | 0x0e | 0x10 | 0x13 | 0x15..=0x1e | 0x20 | 0x22..=0x29 | 0x2c..=0x31 | 0x37 | 0x39 | 0x3b..=0x43 | 0x49..=0x51 | 0x56..=0x59 | 0x5b..=0x61 | 0x63..=0x6a | 0x6c..=0x70 | 0x72..=0x76 | 0x7f | 0xfe..=0xff);
        assert_eq!(registered, address != 0x429c20, "opcode {op:#04x}");
        if registered {
            addresses.insert(address);
            count += 1;
        }
    }
    assert_eq!((count, addresses.len()), (89, 55));
}

#[test]
fn explicit_gosub_push_returns_to_following_instruction() {
    // 20:04 saves the PC. On the second pass V1 is 2 and execution stops.
    let main = vec![
        0x20, 4, 0x3c, 0x11, 0x11, 0x15, 0x28, 0x3b, 0x11, 0x11, 0x29, 17, 0, 0, 0, 0x20, 1, 0x60,
        0x20,
    ];
    let root = game(&[(1, scene(&main, &[], &[]))]);
    let mut e = open(&root);
    e.tick();
    assert_eq!(value(&e, 1), 2);
    assert!(!e.running());
}

#[test]
fn capture_reads_visible_rgb_and_getput_is_consumed_or_discarded() {
    let mut code = vec![0x63, 0x20, 0x12, 0x3b, 0x11, 0x17];
    let get = [0x63, 1, 0x10, 0x10, 0x10, 0x10, 0x12];
    code.extend(get);
    code.extend([0x63, 2, 0x11, 0x10, 0x13, 0x63, 2, 0x12, 0x10, 0x13]);
    code.extend(get);
    code.extend([0x63, 0x10, 0x63, 2, 0x13, 0x10, 0x13]);
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    let gfx = &mut e.system_mut().gfx;
    gfx.display_mut().set_pixel(0, [11, 12, 13]);
    gfx.present_all();
    gfx.display_mut().set_pixel(0, [24, 25, 26]);
    gfx.ensure(2).mask[0] = 33;
    e.tick();
    let gfx = &e.system().gfx;
    assert_eq!(gfx.display().pixel(0), [24, 25, 26]);
    assert_eq!(gfx.get(2).unwrap().mask[0], 33);
    let dst = gfx.get(3).unwrap();
    assert_eq!(
        [dst.pixel(1), dst.pixel(2), dst.pixel(3)],
        [[11, 12, 13], [0; 3], [0; 3]]
    );
    assert_eq!(value(&e, 1), 7);
    assert!(!e.running());
}

#[test]
fn scene_hooks_run_in_order_across_yields_calls_and_returns() {
    fn with_hooks(blocks: &[&[u8]]) -> Vec<u8> {
        let mut scene = scene(&[], &[], &[]);
        scene.truncate(0x50);
        scene[0x28] = (blocks.len() - 3) as u8;
        for script in blocks {
            scene.extend((script.len() as i32).to_le_bytes());
            scene.extend_from_slice(script);
        }
        scene
    }
    // Each script appends a digit. Init waits for input before it sets
    // main repetition 2. A returned scene must skip init and resume its PC.
    let first = with_hooks(&[
        &[0x3b, 0x11, 0x11, 0x03, 0x2c, 1, 0x12, 0],
        &[0x3e, 0x11, 0x1a, 0x3c, 0x11, 0x13, 0],
        &[0x3e, 0x11, 0x1a, 0x3c, 0x11, 0x12, 0],
        &[0x60, 0x20, 0],
        &[0x16, 2, 0x12, 0x3e, 0x11, 0x1a, 0x3c, 0x11, 0x16, 0],
    ]);
    let second = with_hooks(&[
        &[0x3e, 0x11, 0x1a, 0x3c, 0x11, 0x14, 0],
        &[0x3b, 0x11, 0x10, 0],
        &[0x3e, 0x11, 0x1a, 0x3c, 0x11, 0x15, 0],
        &[0x20, 2, 0],
    ]);
    let root = game(&[(1, first), (2, second)]);
    let mut e = open(&root);
    frames(&mut e, 10, |_, _| {});
    assert_eq!(value(&e, 1), 1);
    e.key_down(Key::Enter);
    frames(&mut e, 10, |_, _| {});
    assert_eq!(value(&e, 1), 12345262);
    assert!(e.take_warnings().is_empty());
    assert!(!e.running());
}

#[test]
fn wait_mode_ime_and_speck_do_not_swallow_operands() {
    let code = [
        0x19, 0x10, 0x19, 0x12, 0x61, 0x30, 0x19, 0x11, 0x19, 0x13, 0x61, 0x31, 0x6c, 1, 0x21,
        0x3b, 0x73, 0x30, 0x12, 0x3b, 0x11, 0x15, 0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    for (raw, want) in [(1, 1), (2, 2), (3, 0), (-1, 0)] {
        let mut e = open(&root);
        e.system_mut().ini_mut().set_value("GAME_SPECK_INIT", raw);
        e.system_mut().skip_enabled = false;
        e.tick();
        assert_eq!(e.system().ini().value("FF_MODE_MENU"), 1);
        e.tick();
        assert!(e.system().check_skip());
        e.mouse_up(false);
        assert!(!e.system().check_skip());
        e.tick();
        assert_eq!(e.system_mut().ime_requested.take(), Some(true));
        e.tick();
        assert_eq!(e.system().ini().value("FF_MODE_MENU"), 0);
        e.system_mut().skip_mode = true;
        e.tick();
        assert!(!e.system().check_skip());
        e.tick();
        assert_eq!(e.system_mut().ime_requested.take(), Some(false));
        frames(&mut e, 6, |_, _| {});
        assert_eq!((value(&e, 2), value(&e, 1)), (want, 5));
        assert!(e.take_warnings().is_empty());
    }
}

#[test]
fn media_status_uses_one_toc_and_reports_invalid_tracks() {
    let mut code = vec![
        0x60, 0x11, 0x11, 0x60, 0x14, 0x12, 0x60, 0x15, 0x12, 0x13, 0x60, 0x15, 0x13, 0x14,
    ];
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    std::fs::write(root.join("SETUP.INI"), "CD_DRIVE=R:\r\n").unwrap();
    std::fs::write(root.join("disc.ccd"),"[Entry 0]\nPoint=0x01\nControl=0x04\nPLBA=0\n[Entry 1]\nPoint=0x02\nControl=0x00\nPLBA=100\n[Entry 2]\nPoint=0xA2\nPLBA=4753\n").unwrap();
    std::fs::File::create(root.join("disc.img"))
        .unwrap()
        .set_len(4753 * 2352)
        .unwrap();
    let mut e = open(&root);
    frames(&mut e, 12, |_, _| {});
    assert_eq!(e.system().flags.string(1), b"R");
    assert_eq!(
        [value(&e, 2), value(&e, 3), value(&e, 4)],
        [2, 10203, 2575755]
    );
    assert!(e.take_warnings().is_empty());
}

fn two_scenes_anm() -> Vec<u8> {
    let stream = 0xb8 + 2 * 96;
    let table = stream + 2 * 104;
    let mut bytes = vec![0; table + 2 * 120];
    bytes[..5].copy_from_slice(b"ANM32");
    bytes[9] = 1;
    bytes[0x1c] = b'*';
    for at in [0x8c, 0x90, 0x94] {
        bytes[at] = 2;
    }
    for i in 0..2 {
        bytes[0xb8 + 96 * i + 12] = 1;
        bytes[0xb8 + 96 * i + 16] = i as u8;
        bytes[0xb8 + 96 * i + 56] = 35;
        bytes[stream + 104 * i + 4] = 1;
        bytes[stream + 104 * i + 8] = i as u8;
        bytes[table + 120 * i + 4] = 1;
        bytes[table + 120 * i + 8] = i as u8;
    }
    bytes
}

#[test]
fn animation_lists_offsets_successors_and_stops_affect_pixels() {
    for mode in [0x10, 0x11, 0x12, 0x13, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x30] {
        let moved = matches!(mode, 0x16..=0x1a);
        let follow = matches!(mode, 0x13 | 0x19);
        let list = !follow && !matches!(mode, 0x10 | 0x16);
        let mut code = vec![0x0c, mode, b'A', 0, 0x10];
        if follow {
            code.push(0x11);
        }
        if moved {
            code.extend([0x13, 0x15]);
        }
        if list {
            code.push(0);
        }
        code.extend([0x19, 1]);
        code.extend(num(140));
        code.extend([
            0x0c, 0x24, b'A', 0, 0x10, 0x11, 0, 0x0c, 0x25, 0x3b, 0x11, 0x17, 0x60, 0x20,
        ]);
        let root = game(&[(1, scene(&code, &[], &[]))]);
        std::fs::write(root.join("DAT/A.ANM"), two_scenes_anm()).unwrap();
        let mut e = open(&root);
        let colour = [42, 87, 159];
        e.system_mut().gfx.ensure(1).set_pixel(0, colour);
        let offset = if moved { 5 * 640 + 3 } else { 0 };
        frames(&mut e, 2, |_, _| {});
        assert_eq!(
            e.system().gfx.display().pixel(offset),
            if matches!(mode, 0x30 | 0x1a) {
                [0; 3]
            } else {
                colour
            },
            "mode {mode:x} {:?}",
            e.take_warnings()
        );
        assert_eq!(e.system().gfx.display().pixel(offset + 1), [0; 3]);
        e.system_mut().gfx.display_mut().set_pixel(offset, [0; 3]);
        frames(&mut e, 4, |_, _| {});
        assert_eq!(
            e.system().gfx.display().pixel(offset + 1) == colour,
            follow,
            "mode {mode:x}"
        );
        assert_eq!(
            e.system().gfx.display().pixel(offset) == colour,
            matches!(mode, 0x12 | 0x18),
            "mode {mode:x}"
        );
        frames(&mut e, 18, |_, _| {});
        assert_eq!(value(&e, 1), 7);
        assert!(e.take_warnings().is_empty());
    }
}

#[test]
fn oversized_anm_records_and_truncated_triples_do_not_cross_boundaries() {
    use avg32::animation::Avg32Animation;
    let mut bytes = two_scenes_anm();
    bytes[0xb8 + 192 + 4] = 25;
    assert!(
        Avg32Animation::parse(bytes)
            .unwrap()
            .stream_frames(0, 0)
            .is_err()
    );
    let mut bytes = two_scenes_anm();
    bytes[0xb8 + 192 + 208 + 4] = 29;
    assert!(
        Avg32Animation::parse(bytes)
            .unwrap()
            .scene_stream_count(0)
            .is_err()
    );
    let code = [
        12, 0x18, b'A', 0, 0x10, 0x12, 0, 12, 0x20, b'A', 0, 0x10, 0, 12, 0x21, 0x3b, 0x12, 0x16,
        0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    frames(&mut e, 9, |_, _| {});
    assert_eq!(value(&e, 2), 6);
    let warnings = e.take_warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("invalid list"));
}

#[test]
#[ignore = "set AVG32_MPG_TEST to a 400 ms red MPEG-1 program stream"]
fn mpeg_transport_renders_waits_skips_loops_and_stops() {
    for mode in 0x70..=0x73 {
        let mut code = vec![14, mode, b'M', 0];
        for n in [4, 7, 20, 14] {
            code.extend(num(n));
        }
        code.extend([0x3b, 0x11, 0x17, 0x19, 1]);
        code.extend(num(800));
        code.extend([14, 0x78, 0x19, 1]);
        code.extend(num(100));
        code.extend(end());
        let root = game(&[(1, scene(&code, &[], &[]))]);
        std::fs::create_dir_all(root.join("MOV")).unwrap();
        std::fs::copy(
            std::env::var_os("AVG32_MPG_TEST").unwrap(),
            root.join("MOV/M.MPG"),
        )
        .unwrap();
        let mut e = open(&root);
        let at = 7 * 640 + 4;
        e.tick();
        let pixel = |e: &Avg32Engine| e.system().gfx.display().pixel(at);
        assert!(
            pixel(&e)[0] > 200,
            "{mode:x} {:?} {:?}",
            pixel(&e),
            e.take_warnings()
        );
        assert_eq!(e.system().gfx.display().pixel(at + 20), [0; 3]);
        e.set_skip(true);
        e.tick();
        e.set_skip(false);
        e.tick();
        assert_eq!(value(&e, 1) == 7, mode != 0x72, "{mode:x}");
        frames(&mut e, 26, |_, _| {});
        assert_eq!(value(&e, 1), 7);
        e.system_mut().gfx.display_mut().set_pixel(at, [0; 3]);
        frames(&mut e, 6, |_, _| {});
        assert_eq!(pixel(&e)[0] > 200, mode == 0x71);
        frames(&mut e, 55, |_, _| {});
        assert!(!e.running());
        assert!(e.take_warnings().is_empty());
    }
}

#[test]
fn unsupported_or_missing_movies_do_not_desync_the_vm() {
    for mode in [
        0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x70, 0x71, 0x72, 0x73,
    ] {
        let mut code = vec![14, mode, b'X', 0];
        if matches!(mode, 0x54..=0x57) {
            code.extend(b"VOICE\0");
        }
        code.extend([0x10, 0x10, 0x12, 0x13]);
        if matches!(mode, 0x56 | 0x57) {
            code.push(0x12);
        }
        code.extend([
            14, 0x61, 14, 0x62, 14, 0x60, 14, 0x78, 0x3b, 0x11, 0x19, 0x60, 0x20,
        ]);
        let root = game(&[(1, scene(&code, &[], &[]))]);
        let mut e = open(&root);
        frames(&mut e, 15, |_, _| {});
        assert_eq!(value(&e, 1), 9);
        assert_eq!(e.take_warnings().len(), 1);
    }
}

#[test]
fn voice_target_and_lsb_timing_drive_only_the_selected_mouth() {
    let mut bytes = two_scenes_anm();
    let stream = 0xb8 + 192;
    bytes[stream + 104 + 4] = 2;
    bytes[stream + 104 + 8] = 0;
    bytes[stream + 104 + 12] = 1;
    bytes[0xb8 + 96 + 12] = 1;
    bytes[0xb8 + 96 + 16] = 0;
    bytes[0xb8 + 96] = 1;
    bytes[0xb8 + 96 + 8] = 1;
    let mut table = vec![0; 45];
    table[16] = 1;
    table[20] = 44;
    table[32] = 7;
    table[36] = 1;
    table[44] = 1;
    let mut code = vec![
        12, 0x1a, b'A', 0, 0x10, 0x12, 0x10, 0x11, 0x13, 0x10, 0, 14, 0x22, 0x17, 0x11, 0x19, 1,
    ];
    code.extend(num(400));
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    std::fs::write(root.join("DAT/A.ANM"), bytes).unwrap();
    std::fs::write(root.join("DAT/LIP.BIN"), table).unwrap();
    let ini = root.join("GAMEEXE.INI");
    let text = std::fs::read_to_string(&ini).unwrap();
    std::fs::write(ini, text + "#KOEANM_FILE=\"LIP.BIN\"\n").unwrap();
    let mut e = open(&root);
    e.system_mut().gfx.ensure(1).set_pixel(0, [190, 0, 0]);
    e.system_mut().gfx.ensure(1).set_pixel(1, [0, 120, 0]);
    frames(&mut e, 3, |_, _| {});
    assert_eq!(e.system().gfx.display().pixel(2), [0; 3]);
    assert_eq!(
        e.system().gfx.display().pixel(3),
        [190, 0, 0],
        "{:?}",
        e.take_warnings()
    );
    frames(&mut e, 7, |_, _| {});
    assert_eq!(e.system().gfx.display().pixel(3), [0, 120, 0]);
    assert!(e.take_warnings().is_empty());
}

#[cfg(not(target_os = "horizon"))]
mod video_tests {
    use super::*;
    fn riff_chunk(id: &[u8; 4], body: Vec<u8>) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        let odd = body.len() % 2 == 1;
        out.extend(body);
        if odd {
            out.push(0);
        }
        out
    }

    fn riff_list(kind: &[u8; 4], body: Vec<u8>) -> Vec<u8> {
        let mut payload = kind.to_vec();
        payload.extend(body);
        riff_chunk(b"LIST", payload)
    }

    /// A Cinepak AVI (three 100 ms frames) with a PCM audio track.
    fn cinepak_avi() -> Vec<u8> {
        let (w, h) = (32u32, 16u32);
        let rgb: Vec<u8> = (0..w * h).flat_map(|_| [10u8, 200, 30]).collect();
        let frame = oxideav_cinepak::encode_rgb24(&rgb, w, h, Default::default()).unwrap();
        let mut video_strf = vec![0u8; 40];
        video_strf[16..20].copy_from_slice(b"cvid");
        let mut audio_strf = vec![0u8; 16];
        audio_strf[0..2].copy_from_slice(&1u16.to_le_bytes());
        audio_strf[2..4].copy_from_slice(&2u16.to_le_bytes());
        audio_strf[4..8].copy_from_slice(&22_050u32.to_le_bytes());
        audio_strf[14..16].copy_from_slice(&16u16.to_le_bytes());
        let strl = |kind: &[u8; 4], strf: Vec<u8>| {
            riff_list(
                b"strl",
                [
                    riff_chunk(b"strh", kind.to_vec()),
                    riff_chunk(b"strf", strf),
                ]
                .concat(),
            )
        };
        let hdrl = riff_list(
            b"hdrl",
            [
                riff_chunk(b"avih", 100_000u32.to_le_bytes().to_vec()),
                strl(b"vids", video_strf),
                strl(b"auds", audio_strf),
            ]
            .concat(),
        );
        let mut movi = Vec::new();
        let red = [200u8, 10, 30].repeat((w * h) as usize);
        let first = oxideav_cinepak::encode_rgb24(&red, w, h, Default::default()).unwrap();
        for i in 0..3 {
            movi.extend(riff_chunk(
                b"00dc",
                if i == 0 { first.clone() } else { frame.clone() },
            ));
            movi.extend(riff_chunk(b"01wb", vec![0; 8820]));
        }
        let mut body = b"AVI ".to_vec();
        body.extend(hdrl);
        body.extend(riff_list(b"movi", movi));
        riff_chunk(b"RIFF", body)
    }

    #[test]
    fn avi_can_be_paused_closed_and_resumed_in_virtual_time() {
        let mut code = vec![14, 0x51, b'A', 0, 0x11, 0x11, 0x13, 0x13, 14, 0x61, 0x19, 1];
        code.extend(num(400));
        code.extend([14, 0x62, 0x19, 1]);
        code.extend(num(240));
        code.extend([14, 0x60, 0x19, 1]);
        code.extend(num(400));
        code.extend(end());
        let root = game(&[(1, scene(&code, &[], &[]))]);
        std::fs::write(root.join("DAT/A.AVI"), cinepak_avi()).unwrap();
        let mut e = open(&root);
        frames(&mut e, 17, |_, _| {});
        let pixel = |e: &Avg32Engine| e.system().gfx.display().pixel(641);
        assert!(pixel(&e)[0] > 150, "{:?}", e.take_warnings());
        frames(&mut e, 15, |_, _| {});
        assert!(pixel(&e)[1] > 150);
        frames(&mut e, 7, |_, _| {});
        e.system_mut().gfx.display_mut().set_pixel(641, [1; 3]);
        frames(&mut e, 22, |_, _| {});
        assert_eq!(pixel(&e), [1; 3]);
        assert!(!e.running());
    }

    #[test]
    fn avi_restore_uses_width_height_and_interruptible_flag() {
        for mode in [0x56, 0x57] {
            let mut code = vec![
                14, mode, b'A', 0, 0, 0x13, 0x12, 0x14, 0x12, 0x11, 0x3b, 0x11, 0x19,
            ];
            code.extend(end());
            let root = game(&[(1, scene(&code, &[], &[]))]);
            std::fs::write(root.join("DAT/A.AVI"), cinepak_avi()).unwrap();
            let mut e = open(&root);
            let at = 3 * 640 + 6;
            e.system_mut().gfx.ensure(1).set_pixel(at, [81, 82, 83]);
            e.tick();
            assert!(
                e.system().gfx.display().pixel(at)[0] > 150,
                "{mode:x} {:?}",
                e.take_warnings()
            );
            assert_eq!(e.system().gfx.display().pixel(at + 1), [0; 3]);
            e.set_skip(true);
            e.tick();
            e.set_skip(false);
            e.tick();
            assert_eq!(value(&e, 1) == 9, mode == 0x57);
            frames(&mut e, 20, |_, _| {});
            assert_eq!(e.system().gfx.display().pixel(at), [81, 82, 83]);
            assert_eq!(value(&e, 1), 9);
        }
    }
}
#[test]
fn named_stop_and_finish_current_stream_are_distinct() {
    for mode in [0x20, 0x21, 0x24, 0x25] {
        let mut bytes = two_scenes_anm();
        bytes[0xb8 + 192] = 1;
        bytes[0xb8 + 192 + 4] = 2;
        bytes[0xb8 + 192 + 12] = 1;
        bytes[0xb8 + 56] = 100;
        let mut code = vec![12, 0x12, b'A', 0, 0x10, 0, 12, mode];
        if mode & 1 == 0 {
            code.extend([b'A', 0, 0x10, 0]);
        }
        code.extend([0x3b, 0x11, 0x17, 0x19, 1]);
        code.extend(num(400));
        code.extend(end());
        let root = game(&[(1, scene(&code, &[], &[]))]);
        std::fs::write(root.join("DAT/A.ANM"), bytes).unwrap();
        let mut e = open(&root);
        e.system_mut().gfx.ensure(1).set_pixel(0, [20, 31, 40]);
        frames(&mut e, 4, |_, _| {});
        assert_eq!(
            value(&e, 1),
            if mode < 0x24 { 0 } else { 7 },
            "mode {mode:x} stop returned early"
        );
        frames(&mut e, 6, |_, _| {});
        assert_eq!(value(&e, 1), 7);
        assert_eq!(
            e.system().gfx.display().pixel(1) == [20, 31, 40],
            mode < 0x24,
            "{mode:x}"
        );
        e.system_mut().gfx.display_mut().set_pixel(0, [0; 3]);
        frames(&mut e, 9, |_, _| {});
        assert_eq!(e.system().gfx.display().pixel(0), [0; 3]);
    }
}

#[cfg(not(windows))]
#[test]
fn missing_media_preserves_unavailable_destinations_and_mci_error_values() {
    let code = [
        0x60, 0x10, 0x11, 0x60, 0x11, 0x12, 0x60, 0x14, 0x13, 0x60, 0x15, 0x11, 0x14, 0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    e.system_mut().flags.set_value(1, 1234);
    e.system_mut().flags.set_string(2, b"old");
    frames(&mut e, 10, |_, _| {});
    assert_eq!(value(&e, 1), 1234);
    assert_eq!(e.system().flags.string(2), b"old");
    assert_eq!(value(&e, 3), -1);
    assert_eq!(value(&e, 4), 2575755);
    let warnings = e.take_warnings();
    assert!(warnings.iter().any(|w| w.contains("0x60:10")));
    assert!(warnings.iter().any(|w| w.contains("0x60:11")));
}

#[test]
fn primary_sound_format_and_transport_are_not_wave_stop_operands() {
    let code = [
        14, 0x13, 14, 0x14, 14, 0x39, 0x21, 0x3b, 14, 0x3a, 0x3b, 0x11, 0x15, 0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    frames(&mut e, 10, |_, _| {});
    assert_eq!(value(&e, 1), 5);
    assert!(!e.running());
    assert!(e.take_warnings().is_empty());
}

fn flat_picture(rgb: [u8; 3]) -> Vec<u8> {
    let mut pdt = vec![0u8; 0x20];
    pdt[..5].copy_from_slice(b"PDT10");
    pdt[0x0c..0x10].copy_from_slice(&640u32.to_le_bytes());
    pdt[0x10..0x14].copy_from_slice(&480u32.to_le_bytes());
    let mut remaining: u32 = 640 * 480 - 1;
    let mut first = true;
    while remaining > 0 {
        let mut flags = 0u8;
        let mut body = Vec::new();
        for bit in 0..8 {
            if first {
                flags |= 0x80 >> bit;
                body.extend_from_slice(&[rgb[2], rgb[1], rgb[0]]);
                first = false;
            } else if remaining > 0 {
                body.extend_from_slice(&0x000fu16.to_le_bytes());
                remaining = remaining.saturating_sub(16);
            }
        }
        pdt.push(flags);
        pdt.extend(body);
    }
    let size = pdt.len() as u32;
    pdt[8..12].copy_from_slice(&size.to_le_bytes());
    pdt
}

#[test]
fn picture_loads_consume_only_their_own_arguments_and_respect_history() {
    for mode in [1, 2, 3, 4, 5, 6, 9, 0x10, 0x11, 0x13] {
        let mut code = vec![11, 0x32, 0x12, 11, mode, b'B', 0];
        match mode {
            1 | 3 | 5 => code.push(0x10),
            2 | 4 | 6 => code.extend([0x10; 15]),
            0x10 => code.push(0x12),
            _ => (),
        }
        code.extend([11, 0x33, 0x11, 0x3b, 0x12, 0x17, 0x60, 0x20]);
        let root = game(&[(1, scene(&code, &[], &[]))]);
        let rgb = [10, 20, 35];
        std::fs::write(root.join("PDT/B.PDT"), flat_picture(rgb)).unwrap();
        let mut e = open(&root);
        e.tick();
        assert_eq!(value(&e, 2), 0);
        e.advance_clock(9);
        e.tick();
        assert_eq!(value(&e, 2), 0);
        e.advance_clock(1);
        frames(&mut e, 8, |_, _| {});
        assert_eq!(
            e.system()
                .gfx
                .get(if mode == 0x10 { 2 } else { 1 })
                .unwrap()
                .pixel(0),
            rgb
        );
        let expected = match mode {
            3 | 4 | 0x10 => 3,
            5 | 6 => 1,
            _ => 2,
        };
        assert_eq!((value(&e, 1), value(&e, 2)), (expected, 7), "mode {mode:x}");
        assert!(e.take_warnings().is_empty());
    }
}

#[test]
fn macro_ring_is_bounded_and_removes_the_newest_records() {
    let mut code = Vec::new();
    for (index, (op, count)) in [
        (0x32, i32::MAX),
        (0x31, 2),
        (0x31, -1),
        (0x32, -1),
        (0x31, 40),
        (0x32, 1),
        (0x30, 0),
    ]
    .into_iter()
    .enumerate()
    {
        code.extend([11, op]);
        if op != 0x30 {
            code.extend(num(count));
        }
        code.extend([11, 0x33, 0x11 + index as u8]);
    }
    code.extend(end());
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    frames(&mut e, 10, |_, _| {});
    assert_eq!(
        (1..=7).map(|i| value(&e, i)).collect::<Vec<_>>(),
        [32, 30, 30, 30, 0, 1, 0]
    );
    assert!(e.take_warnings().is_empty());
}

#[test]
fn picture_overlay_keeps_the_snapshot_until_restore() {
    let code = [
        11, 0x32, 0x13, 11, 0x50, 11, 0x32, 0x14, 11, 0x54, b'*', 0, 0x10, 11, 0x33, 0x11, 0x19, 1,
        0x12, 11, 0x52, 0x10, 11, 0x33, 0x12, 0x60, 0x20,
    ];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    let mut e = open(&root);
    e.system_mut().gfx.display_mut().set_pixel(0, [23, 13, 7]);
    let layer = e.system_mut().gfx.ensure(3);
    layer.mask[0] = 255;
    layer.set_pixel(0, [54, 32, 11]);
    e.tick();
    assert_eq!(
        (value(&e, 1), e.system().gfx.get(1).unwrap().pixel(0)),
        (5, [54, 32, 11])
    );
    e.advance_clock(20);
    frames(&mut e, 6, |_, _| {});
    assert_eq!(
        (value(&e, 2), e.system().gfx.get(1).unwrap().pixel(0)),
        (3, [23, 13, 7])
    );
    assert!(e.take_warnings().is_empty());
}

#[test]
fn truncated_disc_does_not_report_phantom_tracks() {
    let code = [0x60, 0x14, 0x11, 0x60, 0x15, 0x11, 0x12, 0x60, 0x20];
    let root = game(&[(1, scene(&code, &[], &[]))]);
    std::fs::write(
        root.join("disc.ccd"),
        "[Entry 0]\nPoint=0x01\nPLBA=0\n[Entry 1]\nPoint=0xA2\nPLBA=2\n",
    )
    .unwrap();
    std::fs::write(root.join("disc.img"), [0; 2352]).unwrap();
    let mut e = open(&root);
    frames(&mut e, 8, |_, _| {});
    assert_eq!((value(&e, 1), value(&e, 2)), (-1, 2575755));
}
