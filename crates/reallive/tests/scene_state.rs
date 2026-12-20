//! Exercise actual command dispatch without an installed game or persistent saves.
use reallive::bytecode::{Command, CommandKind, Opcode, Param};
use reallive::engine::{Engine, EngineOptions};
use reallive::expr::Expr;
use reallive::graphics::ObjectRef;
use reallive::image::Image;
use reallive::object::ObjectData;
use reallive::surface::Surface;
use reallive::{Machine, Nls, archive, modules, save, scenario, screen};
use std::rc::Rc;

fn machine() -> Machine {
    engine(b"test").machine
}

fn engine(code: &[u8]) -> Engine {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rl-scene-{}-{seq}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("Seen.txt");
    std::fs::write(
        &file,
        archive::build(&[(1, scenario::build(code, &[], &[]))]),
    )
    .unwrap();
    let ini = dir.join("Gameexe.ini");
    std::fs::write(&ini, b"#SEEN_START=1\n").unwrap();
    let mut options = EngineOptions::headless(&dir);
    options.fonts = false;
    options.save_dir = Some(dir.join("qa"));
    let engine = Engine::open(options).unwrap();
    std::fs::remove_file(ini).unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    engine
}

fn command(m: &mut Machine, ty: u8, module: u8, opcode: u16, ints: &[i32]) {
    let command = Command {
        op: Opcode::new(ty, module, opcode, 0),
        argc: ints.len() as u16,
        params: ints
            .iter()
            .map(|&i| Param {
                raw: vec![],
                value: Expr::Int(i),
            })
            .collect(),
        kind: CommandKind::Plain,
    };
    modules::dispatch(m, &command).unwrap();
}

fn capture(m: &mut Machine, slot: i32, colour: [u8; 4]) {
    let mut frame = Surface::new(12, 8);
    frame.fill(frame.rect(), colour, 255);
    m.sys.gfx.thumbnail = Some(Rc::new(frame));
    save::save_slot(m, slot).unwrap();
    m.sys.gfx.thumbnail = None;
}

#[test]
fn thumbnails_are_snapshots_even_when_the_same_slot_is_reused() {
    let mut m = machine();
    let red = [213, 20, 10, 255];
    let blue = [14, 23, 201, 255];
    capture(&mut m, 4, red);
    let fg = ObjectRef::fg(3);
    m.sys.gfx.object_mut(fg).unwrap().params.visible = true;
    command(&mut m, 1, 71, 1005, &[3, 4]);
    capture(&mut m, 4, blue);
    command(&mut m, 2, 72, 1005, &[8, 5, 4]);
    command(&mut m, 1, 30, 70, &[4, 1, 7, 9]);
    let dc = m.sys.gfx.dc(1).unwrap();
    assert_eq!(dc.pixel(7, 9), blue);
    assert_eq!(dc.pixel(9, 10), blue);
    assert_ne!(dc.pixel(10, 10), blue);
    m.mark_savepoint();
    save::save_slot(&mut m, 6).unwrap();
    save::delete_slot(&mut m, 4).unwrap();
    m.sys.gfx.reset();
    save::load_slot(&mut m, 6).unwrap();
    let bg = ObjectRef {
        bg: true,
        buf: 8,
        child: Some(5),
    };
    for (r, colour) in [(fg, red), (bg, blue)] {
        let image = m
            .sys
            .gfx
            .object(r)
            .unwrap()
            .image()
            .expect("restored thumbnail");
        assert_eq!((image.width(), image.height()), (3, 2));
        assert_eq!(image.surface.pixel(0, 0), colour);
    }
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0), red);
}

#[test]
fn save_menu_and_script_queries_share_in_memory_slots() {
    let mut m = machine();
    m.sys.title = "雨".into();
    m.memory.local.ints[0][1] = 47;
    m.mark_savepoint();
    capture(&mut m, 2, [1, 2, 3, 255]);
    save::copy_slot(&mut m, 2, 3, false).unwrap();
    assert_eq!(save::slot_header(&m, 3).unwrap().title, "雨");
    assert_eq!(save::slot_memory(&m, 3).unwrap().ints[0][1], 47);
    save::delete_slot(&mut m, 3).unwrap();
    assert!(save::slot_header(&m, 3).is_none());
}

#[test]
fn drift_moves_while_the_vm_is_idle_and_stops_requesting_redraw_when_disabled() {
    let mut m = machine();
    let colour = [255, 128, 1, 255];
    let mut surface = Surface::new(1, 1);
    surface.fill(surface.rect(), colour, 255);
    let o = m
        .sys
        .gfx
        .set_object(
            ObjectRef::fg(2),
            ObjectData::Drift {
                name: "flake".into(),
                image: Rc::new(Image::from_surface(surface)),
            },
        )
        .unwrap();
    o.params.visible = true;
    command(
        &mut m,
        1,
        81,
        1031,
        &[2, 1, 0, 0, 0, 0, 1000, 0, 0, 0, 0, 0, 4, 5, 4, 24],
    );
    let before = screen::compose_scene(&mut m.sys);
    m.sys.gfx.dirty = false;
    m.sys.clock.advance(500);
    m.sys.gfx.update(m.sys.clock.now());
    assert!(m.sys.gfx.dirty);
    let after = screen::compose_scene(&mut m.sys);
    let row = |frame: &Surface| (5..25).find(|&y| frame.pixel(4, y) == colour).unwrap();
    assert_eq!((row(&after) - row(&before)).abs(), 10);
    command(&mut m, 1, 81, 1057, &[2, 0]);
    m.sys.gfx.dirty = false;
    m.sys.gfx.update(600);
    assert!(!m.sys.gfx.dirty);
}

#[test]
fn area_fades_respect_corners_dimensions_and_palette() {
    let mut m = machine();
    m.sys.gfx.colours = vec![[80, 90, 100]];
    for (opcode, args, rgb) in [
        (403, vec![3, 4, 5, 5, 0], [80, 90, 100, 255]),
        (1403, vec![3, 4, 3, 2, 22, 33, 44, 0], [22, 33, 44, 255]),
    ] {
        m.sys.gfx.set_dc(0, Surface::new(8, 8)).unwrap();
        command(&mut m, 1, 33, opcode, &args);
        let dc = m.sys.gfx.dc(0).unwrap();
        for y in 0..8 {
            for x in 0..8 {
                let inside = (3..=5).contains(&x) && (4..=5).contains(&y);
                assert_eq!(dc.pixel(x, y), if inside { rgb } else { [0, 0, 0, 255] });
            }
        }
    }
}

#[test]
fn choice_cursor_stays_on_the_visible_enabled_choice() {
    use reallive::bytecode::{Select, SelectCondition, SelectOption, select_effect::*};
    let mut m = machine();
    let option = |effects: &[u8]| SelectOption {
        text: Expr::Str(b"item".to_vec()),
        line: 1,
        conditions: effects
            .iter()
            .map(|effect| SelectCondition {
                condition: None,
                effect: *effect,
                argument: None,
            })
            .collect(),
    };
    let choices = Select {
        window: None,
        options: vec![
            option(&[HIDE]),
            option(&[CURSOR]),
            option(&[CURSOR, TITLE]),
            option(&[BLANK, CURSOR]),
            option(&[CURSOR, HIDE]),
        ],
    };
    let (items, cursor) = reallive::select::evaluate(&mut m, &choices).unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(cursor, Some(0));
    assert_eq!(items[0].index, 1);
    assert!(!items[1].enabled && items[2].blank);
    let unknown = Select {
        window: None,
        options: vec![option(b"?")],
    };
    m.halt_on_error = true;
    assert!(reallive::select::window_select(&mut m, &unknown, false).is_err());
    assert!(m.sys.selection.is_none());
}

#[test]
fn invalid_attachment_is_rejected_before_reset() {
    let mut m = machine();
    let mut slot = save::serialize_slot(&m);
    let mut w = reallive::serial::Writer::new();
    w.section("object-thumbnails-v1", |w| {
        w.bool(false);
        w.i32(5);
        w.i32(-1);
        w.i32(1);
        w.i32(i32::MAX);
        w.i32(i32::MAX);
        w.bytes(&[1, 2, 3, 4]);
    });
    slot.extend(w.bytes);
    m.sys.title = "unchanged".into();
    m.memory.local.ints[1][5] = 87;
    assert!(save::restore(&mut m, &slot).is_err());
    assert_eq!(m.sys.title, "unchanged");
    assert_eq!(m.memory.local.ints[1][5], 87);
}

#[test]
fn strict_vm_stops_at_an_unknown_opcode_or_failed_wait() {
    use reallive::machine::LongOp;
    #[derive(Debug)]
    struct BadWait;
    impl LongOp for BadWait {
        fn name(&self) -> &'static str {
            "BadWait"
        }
        fn step(&mut self, _: &mut Machine) -> anyhow::Result<bool> {
            anyhow::bail!("test failure")
        }
    }
    let mut m = machine();
    m.halt_on_error = true;
    let cmd = Command {
        op: Opcode::new(1, 33, 65535, 0),
        argc: 0,
        params: vec![],
        kind: CommandKind::Plain,
    };
    assert!(modules::dispatch(&mut m, &cmd).is_err());
    assert_eq!(m.diagnostics.unimplemented.len(), 1);
    m.push_long_op(Box::new(BadWait));
    let ip = m.frame().ip;
    m.run();
    assert!(m.halted);
    assert_eq!(m.frame().ip, ip);
    assert!(m.diagnostics.errors[0].contains("BadWait"));
}

#[test]
fn windows_code_pages_use_the_corresponding_scanner_and_codec() {
    for (label, nls, sample) in [
        ("windows-31j", Nls::Sjis, "星"),
        ("Windows-936", Nls::Gbk, "简体"),
        ("950", Nls::Big5, "繁體"),
        ("cp65001", Nls::Utf8, "🌕"),
        ("Windows-1252", Nls::Western, "café"),
        ("949", Nls::Korean, "안녕"),
    ] {
        let parsed = label.parse::<Nls>().unwrap();
        assert_eq!(parsed, nls);
        let bytes = nls.encode(sample);
        assert_eq!(parsed.decode_strict(&bytes).as_deref(), Some(sample));
        assert_eq!(
            parsed.char_len(bytes[0]),
            parsed
                .encode(&sample.chars().next().unwrap().to_string())
                .len()
        );
    }
    assert!("utf-16le".parse::<Nls>().is_err());
    assert!("unknown".parse::<Nls>().is_err());
}

#[test]
fn seen_script_waits_for_the_area_fade_and_keeps_the_surroundings() {
    use reallive::{bytecode::asm, expr::encode::int};
    let args = [10, 11, 12, 13, 200, 80, 40, 100].map(int);
    let mut code = asm::command(Opcode::new(1, 33, 403, 0), 8, &args);
    code.extend(asm::line(47));
    let mut game = engine(&code);
    game.machine.halt_on_error = true;
    game.tick(0);
    assert_eq!(game.render().pixel(11, 12), [0, 0, 0, 255]);
    game.tick(50);
    let mid = game.render();
    assert!((98..=102).contains(&mid.pixel(11, 12)[0]));
    assert_eq!(mid.pixel(9, 12), [0, 0, 0, 255]);
    assert_ne!(game.machine.line, 47);
    game.tick(50);
    assert_eq!(game.machine.line, 47);
    assert_eq!(game.render().pixel(11, 12), [200, 80, 40, 255]);
    assert!(game.machine.diagnostics.errors.is_empty());
}

#[test]
fn strict_dispatch_keeps_the_faulting_pc_and_default_mode_records_the_miss() {
    use reallive::bytecode::asm;
    let mut code = asm::command(Opcode::new(1, 33, 65535, 0), 0, &[]);
    code.extend(asm::line(73));
    let mut strict = engine(&code);
    strict.machine.halt_on_error = true;
    strict.tick(1);
    assert!(strict.machine.halted);
    assert_eq!(strict.machine.frame().ip, 0);
    assert_ne!(strict.machine.line, 73);
    assert_eq!(strict.machine.diagnostics.errors.len(), 1);
    let mut normal = engine(&code);
    normal.tick(1);
    assert_eq!(normal.machine.line, 73);
    assert_eq!(normal.machine.diagnostics.unimplemented.len(), 1);
}

#[test]
fn legacy_slot_without_a_picture_section_does_not_pick_up_newer_slot_pixels() {
    use reallive::serial::{Reader, Writer};
    let mut m = machine();
    capture(&mut m, 7, [123, 14, 68, 255]);
    command(&mut m, 1, 71, 1005, &[5, 7]);
    m.mark_savepoint();
    let saved = save::serialize_slot(&m);
    let mut legacy = Writer::new();
    legacy.bytes.extend_from_slice(b"RLRSSAV1");
    for (name, body) in Reader::new(&saved[8..]).sections().unwrap() {
        if name != "object-thumbnails-v1" {
            legacy.str(&name);
            legacy.bytes(body);
        }
    }
    capture(&mut m, 7, [1, 2, 3, 255]);
    save::restore(&mut m, &legacy.bytes).unwrap();
    assert_eq!(
        m.sys
            .gfx
            .object(ObjectRef::fg(5))
            .unwrap()
            .image()
            .unwrap()
            .surface
            .pixel(0, 0),
        [0; 4]
    );
    assert!(m.sys.gfx.thumbnail.is_none());
}

fn audio_machine() -> (Machine, std::path::PathBuf) {
    let mut m = machine();
    let dir = m.sys.resources.root().to_owned();
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("tone.wav");
    let pcm = reallive::sound::Pcm {
        rate: 8000,
        channels: 1,
        samples: vec![20; 8000],
        loop_start: None,
    };
    std::fs::write(&file, pcm.to_wav()).unwrap();
    (m, file)
}

fn named_command(m: &mut Machine, module: u8, opcode: u16, args: Vec<Expr>) {
    let c = Command {
        op: Opcode::new(1, module, opcode, 0),
        argc: args.len() as u16,
        params: args
            .into_iter()
            .map(|value| Param { raw: vec![], value })
            .collect(),
        kind: CommandKind::Plain,
    };
    modules::dispatch(m, &c).unwrap();
}

#[test]
fn explicitly_loaded_pcm_is_shared_until_last_free_and_voices_are_independent() {
    let (mut m, file) = audio_machine();
    for slot in [3, 4] {
        named_command(
            &mut m,
            21,
            1000,
            vec![Expr::Int(slot), Expr::Str(b"tone".to_vec())],
        );
    }
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(file.parent().unwrap()).unwrap();
    command(&mut m, 1, 21, 1001, &[3]);
    named_command(
        &mut m,
        21,
        0,
        vec![Expr::Str(b"TONE".to_vec()), Expr::Int(1)],
    );
    assert!(m.sys.sound.wav_playing(1, 50));
    command(&mut m, 1, 21, 1002, &[]);
    assert!(m.sys.sound.wav_playing(1, 500));
    let s = &mut m.sys;
    assert!(
        s.sound
            .wav_play(&s.resources, &s.settings, 500, "tone", Some(2), false, 0)
            .is_err()
    );
}

#[test]
fn track_clock_excludes_pause_survives_loop_toggle_and_resets_on_rewind() {
    let (mut m, file) = audio_machine();
    let s = &mut m.sys;
    s.sound
        .bgm_play(&s.resources, &s.settings, 0, "tone", true, 0, 0)
        .unwrap();
    s.clock.advance(1250);
    command(&mut m, 1, 20, 9, &[]);
    m.sys.clock.advance(800);
    command(&mut m, 1, 20, 200, &[]);
    assert_eq!(m.store, 1250);
    command(&mut m, 1, 20, 10, &[]);
    command(&mut m, 1, 20, 16, &[]);
    m.sys.clock.advance(200);
    command(&mut m, 1, 20, 200, &[]);
    assert_eq!(m.store, 1450);
    command(&mut m, 1, 20, 8, &[]);
    m.sys.clock.advance(32);
    command(&mut m, 1, 20, 200, &[]);
    assert_eq!(m.store, 32);
    m.sys.clock.advance(1000);
    command(&mut m, 1, 20, 200, &[]);
    assert_eq!(m.store, 0);
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_dir(file.parent().unwrap()).unwrap();
}

use reallive::input::{Button, InputEvent, Key};
use reallive::settings::syscom;

#[test]
fn edit_controls_render_take_ime_and_latch_control_ids_until_mouseclear() {
    let mut e = engine(b"test");
    for i in [1, 2] {
        command(
            &mut e.machine,
            1,
            4,
            1700,
            &[i, 12, i * 30, 100, 18, 14, 9, 30, 73, 255, 255, 255],
        );
    }
    e.machine.sys.input.mouse = (18, 38);
    e.input(InputEvent::Press(Button::Left));
    e.input(InputEvent::Release(Button::Left));
    let frame = e.render();
    assert_eq!(frame.pixel(12, 30), [255, 220, 120, 255]);
    assert_eq!(frame.pixel(40, 31), [9, 30, 73, 255]);
    e.input(InputEvent::Text("春夏秋".into()));
    e.input(InputEvent::KeyDown(Key::Left));
    e.input(InputEvent::KeyDown(Key::Backspace));
    e.input(InputEvent::Text("雪\n".into()));
    assert_eq!(e.machine.sys.ui.inputs[&1].text, "春雪秋");
    e.input(InputEvent::KeyDown(Key::Enter));
    e.input(InputEvent::KeyDown(Key::Tab));
    e.input(InputEvent::KeyDown(Key::Escape));
    assert!(e.machine.sys.input.events.is_empty());
    assert_eq!(e.machine.sys.ui.focused_input, Some(2));
    for (op, id) in [(1712, 1), (1713, 2), (1714, 2), (1715, 1)] {
        for _ in 0..2 {
            command(&mut e.machine, 1, 4, op, &[]);
            assert_eq!(e.machine.store, id, "{op}");
        }
    }
    command(&mut e.machine, 1, 4, 130, &[]);
    for op in 1712..=1715 {
        command(&mut e.machine, 1, 4, op, &[]);
        assert_eq!(e.machine.store, -1);
    }
    command(&mut e.machine, 1, 4, 1701, &[2]);
    assert_eq!(e.machine.sys.ui.focused_input, None);
    command(&mut e.machine, 1, 4, 1715, &[]);
    assert_eq!(e.machine.store, -1);
    e.input(InputEvent::KeyDown(Key::Enter));
    assert!(e.machine.sys.input.take_press(Button::Left));
}

#[test]
fn settings_hold_script_preview_volume_restore_or_commit() {
    let mut e = engine(b"test");
    let ip = e.machine.stack.last().unwrap().ip;
    modules::menu::invoke_syscom(&mut e.machine, syscom::VOLUME_SETTINGS, None).unwrap();
    e.tick(1);
    e.input(InputEvent::KeyDown(Key::Left));
    e.tick(1);
    assert_eq!(e.machine.stack.last().unwrap().ip, ip);
    assert_eq!(e.machine.sys.settings.volume[0], 250);
    e.render();
    let (_, x, y, w, h) = e.machine.sys.ui.overlay.as_ref().unwrap().hit_rects[1];
    e.machine.sys.input.mouse = (x + w / 4, y + h / 2);
    e.input(InputEvent::Press(Button::Left));
    e.tick(1);
    assert_eq!(e.machine.sys.settings.volume[1], 250);
    e.input(InputEvent::KeyDown(Key::Escape));
    e.tick(1);
    assert_eq!(e.machine.sys.settings.volume, [255; 4]);
    assert!(e.machine.sys.ui.overlay.is_none());
    assert!(!e.machine.sys.in_menu);
    let mut e = engine(b"test");
    modules::menu::invoke_syscom(&mut e.machine, syscom::MESSAGE_SPEED, None).unwrap();
    for key in [Key::Right, Key::Down, Key::Down, Key::Enter] {
        e.input(InputEvent::KeyDown(key));
    }
    e.tick(1);
    assert_eq!(e.machine.sys.settings.message_speed, 35);
    assert!(e.machine.sys.ui.overlay.is_none());
}

#[test]
fn sysbtn_hit_uses_drawn_rect_and_ccom_switches_do_not_alias_quake_buffers() {
    let mut e = engine(b"test");
    let (w, h) = (e.machine.sys.gfx.width, e.machine.sys.gfx.height);
    e.machine.sys.gfx.dc_mut(0).unwrap().fill(
        reallive::surface::Rect::new(0, 0, w, h),
        [200; 4],
        255,
    );
    command(&mut e.machine, 0, 3, 400, &[]);
    command(&mut e.machine, 0, 4, 1207, &[]);
    let p = (w - 8, h - 8);
    assert!(e.render().pixel(p.0, p.1)[0] < 200);
    command(&mut e.machine, 0, 4, 1211, &[]);
    assert_eq!(e.render().pixel(p.0, p.1)[0], 200);
    command(&mut e.machine, 0, 4, 1210, &[]);
    e.machine.sys.input.mouse = p;
    e.input(InputEvent::Press(Button::Left));
    e.input(InputEvent::Release(Button::Left));
    e.tick(1);
    assert_eq!(e.machine.current_long_op().unwrap().name(), "settings");
    assert!(e.machine.sys.ui.overlay.is_some());
}

#[test]
fn alt_menu_obeys_script_switch_and_key_mouse_routes_only_outside_dialogs() {
    let mut e = engine(b"test");
    command(&mut e.machine, 1, 4, 200, &[]);
    e.input(InputEvent::KeyDown(Key::Right));
    assert_eq!(e.machine.sys.warp_cursor.take(), Some((8, 0)));
    command(&mut e.machine, 1, 4, 171, &[]);
    e.alt_menu();
    assert!(e.machine.sys.ui.requests.is_empty());
    command(&mut e.machine, 1, 4, 170, &[]);
    e.alt_menu();
    e.tick(1);
    e.input(InputEvent::KeyDown(Key::Down));
    e.tick(1);
    assert_eq!(e.machine.sys.ui.overlay.as_ref().unwrap().selected, 1);
    assert_eq!(e.machine.sys.warp_cursor.take(), None);
    e.alt_menu();
    e.tick(1);
    assert!(e.machine.sys.ui.overlay.is_none());
}

fn literal_block(data: &[u8], pack: bool) -> Vec<u8> {
    let mut out = if pack {
        b"PACK\0\0\0\0\0\0\0\0\0\0\0\0".to_vec()
    } else {
        vec![0; 8]
    };
    for chunk in data.chunks(8) {
        out.push(255);
        out.extend(chunk);
    }
    let (size, end) = if pack { (8, 12) } else { (4, 0) };
    let len = out.len() as u32;
    out[end..end + 4].copy_from_slice(&len.to_le_bytes());
    out[size..size + 4].copy_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

#[test]
fn ard_get_samples_half_size_map_and_wait_needs_matching_press_and_release() {
    for pack in [false, true] {
        let mut m = machine();
        command(&mut m, 1, 4, 1610, &[]);
        assert_eq!(m.store, -3);
        let mut map = vec![0; 288];
        map[8] = 2;
        map[12] = 2;
        map.extend([3, 7, 9, 13]);
        let dir = m.sys.resources.root().to_owned();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("zones.ard"), literal_block(&map, pack)).unwrap();
        named_command(&mut m, 4, 1600, vec![Expr::Str(b"zones".to_vec())]);
        std::fs::remove_file(dir.join("zones.ard")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        m.sys.input.mouse = (3, 3);
        command(&mut m, 1, 4, 1610, &[]);
        assert_eq!(m.store, 13);
        command(&mut m, 1, 4, 1603, &[]);
        command(&mut m, 1, 4, 1610, &[]);
        assert_eq!(m.store, -2);
        command(&mut m, 1, 4, 1610, &[3, 0]);
        assert_eq!(m.store, 7);
        command(&mut m, 1, 4, 1610, &[-1, 0]);
        assert_eq!(m.store, -1);
        command(&mut m, 1, 4, 1620, &[]);
        let (_, mut wait) = m.long_ops.pop().unwrap();
        m.sys.input.push(InputEvent::Press(Button::Left));
        assert!(!wait.step(&mut m).unwrap());
        m.sys.input.mouse = (0, 2);
        m.sys.input.push(InputEvent::Release(Button::Left));
        assert!(!wait.step(&mut m).unwrap());
        m.sys.input.push(InputEvent::Press(Button::Left));
        m.sys.input.push(InputEvent::Release(Button::Left));
        assert!(wait.step(&mut m).unwrap());
        assert_eq!(m.store, 9);
        command(&mut m, 1, 4, 1601, &[]);
        command(&mut m, 1, 4, 1610, &[]);
        assert_eq!(m.store, -3);
    }
}

fn coloured_object(m: &mut Machine, r: ObjectRef) {
    let mut image = Image::new(2, 1);
    image.surface.rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
    let obj = m
        .sys
        .gfx
        .set_object(
            r,
            ObjectData::File {
                name: "rgb".into(),
                image: Rc::new(image),
            },
        )
        .unwrap();
    obj.params.visible = true;
}

#[test]
fn quake_opt_out_is_independent_of_object_events_and_sampling_changes_pixels() {
    let mut m = machine();
    coloured_object(&mut m, ObjectRef::fg(1));
    let draw = |m: &mut Machine| {
        let mut frame = Surface::new(20, 8);
        m.sys
            .gfx
            .draw_objects_offset(&mut frame, 0, Default::default(), (3, 0));
        frame
    };
    let shifted = draw(&mut m);
    assert_eq!(shifted.pixel(3, 0)[0], 255);
    command(&mut m, 1, 81, 1073, &[1, 1]);
    assert_eq!(draw(&mut m), shifted);
    command(&mut m, 1, 81, 1074, &[1, 0]);
    assert_eq!(draw(&mut m).pixel(0, 0)[0], 255);
    command(&mut m, 1, 81, 1047, &[1, 200]);
    command(&mut m, 1, 81, 1060, &[1, 0]);
    let nearest = draw(&mut m);
    command(&mut m, 1, 81, 1060, &[1, 9]);
    let filtered = draw(&mut m);
    assert_ne!(nearest, filtered);
    for (op, expect) in [(1060, 1), (1073, 1), (1074, 0)] {
        command(&mut m, 1, 84, op, &[1]);
        assert_eq!(m.store, expect);
    }
}

#[test]
fn keep_does_not_overwrite_an_earlier_animation_and_pause_defers_clear() {
    let mut m = machine();
    let child = ObjectRef {
        bg: true,
        buf: 5,
        child: Some(4),
    };
    coloured_object(&mut m, child);
    command(&mut m, 2, 74, 1001, &[5, 4, 32]);
    command(&mut m, 2, 74, 105, &[5]);
    command(&mut m, 2, 74, 1003, &[5, 4, 17]);
    command(&mut m, 2, 74, 5, &[5, 4]);
    m.sys.clock.advance(18);
    command(&mut m, 2, 74, 106, &[5]);
    let anim = m.sys.gfx.object(child).unwrap().animation.as_ref().unwrap();
    assert_eq!((anim.start, anim.parameter), (18, 32));
    command(&mut m, 2, 74, 1005, &[5, 4, 50]);
    command(&mut m, 2, 74, 6, &[5, 4]);
    command(&mut m, 2, 74, 1, &[5, 4]);
    m.sys.clock.advance(500);
    m.sys.gfx.update(518);
    assert!(m.sys.gfx.object(child).unwrap().data.is_some());
    command(&mut m, 2, 74, 102, &[5]);
    m.sys.gfx.update(569);
    assert!(m.sys.gfx.object(child).unwrap().data.is_none());
}

#[test]
fn savechild_range_filters_the_snapshot_only_and_keeps_other_layer() {
    let mut m = machine();
    let child = |bg, buf| ObjectRef {
        bg,
        buf,
        child: Some(9),
    };
    for r in [child(false, 3), child(false, 4), child(true, 4)] {
        m.sys.gfx.object_mut(r).unwrap().params.x = 85;
    }
    command(&mut m, 1, 61, 7, &[3, 4]);
    command(&mut m, 1, 61, 6, &[3]);
    m.mark_savepoint();
    command(&mut m, 1, 61, 6, &[4]);
    save::save_slot(&mut m, 1).unwrap();
    assert!(m.sys.gfx.object(child(false, 4)).is_some());
    save::load_slot(&mut m, 1).unwrap();
    assert!(m.sys.gfx.object(child(false, 4)).is_none());
    for r in [child(false, 3), child(true, 4)] {
        assert_eq!(m.sys.gfx.object(r).unwrap().params.x, 85);
    }
    assert!(
        !m.sys
            .gfx
            .object(ObjectRef::fg(4))
            .unwrap()
            .params
            .save_children
    );
}

#[test]
fn native_v10002_queries_parse_real_layout_without_overwriting_or_resuming_it() {
    fn word(buf: &mut [u8], at: usize, value: u32) {
        buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    let mut m = machine();
    let mut raw = vec![0; 568];
    word(&mut raw, 0, 568);
    word(&mut raw, 4, 10002);
    for (i, t) in [2005u16, 8, 1, 22, 7, 8, 9, 765].into_iter().enumerate() {
        raw[8 + i * 2..10 + i * 2].copy_from_slice(&t.to_le_bytes());
    }
    raw[152..156].copy_from_slice(&Nls::Sjis.encode("夏空"));
    raw[280..284].copy_from_slice(b"memo");
    let picture = literal_block(&[7, 8, 9, 0], false);
    let mut body = vec![0; 1_100_152];
    word(&mut body, 4724 + 5 * 8000 + 1999 * 4, (-62i32) as u32);
    body[52724..52727].copy_from_slice(b"Aki");
    body[76119..76122].copy_from_slice(b"abc");
    body[76123..76126].copy_from_slice(b"xyz");
    word(&mut body, 90504, 37);
    word(&mut body, 0xf64718 - 0xf49a50, 222);
    let packed = literal_block(&body, false);
    for (i, value) in [
        568,
        1,
        1,
        4,
        picture.len(),
        568 + picture.len(),
        body.len(),
        packed.len(),
    ]
    .into_iter()
    .enumerate()
    {
        word(&mut raw, 536 + 4 * i, value as u32);
    }
    raw.extend(picture);
    raw.extend(packed);
    m.saved_in_memory.insert(4, raw.clone());
    let h = save::slot_header(&m, 4).unwrap();
    assert_eq!(h.date, [2005, 8, 22, 1, 7, 8, 9, 765]);
    assert_eq!((h.title.as_str(), h.scene, h.line), ("夏空", 37, 222));
    assert_eq!(save::slot_extra(&m, 4).unwrap().comments[0], "memo");
    assert_eq!(
        save::slot_thumbnail(&m, 4).unwrap().pixel(0, 0),
        [9, 8, 7, 255]
    );
    let mem = save::slot_memory(&m, 4).unwrap();
    assert_eq!(mem.ints[5][1999], -62);
    assert_eq!(mem.local_names[0], "Aki");
    assert_eq!(&mem.str_s[..2], ["abc", "xyz"]);
    assert!(save::load_slot(&mut m, 4).is_err());
    assert!(save::save_slot(&mut m, 4).is_err());
    assert!(save::delete_slot(&mut m, 4).is_err());
    assert_eq!(m.saved_in_memory[&4], raw);
    word(&mut raw, 556, u32::MAX);
    m.saved_in_memory.insert(4, raw);
    assert!(save::slot_header(&m, 4).is_none());
    assert!(!save::slot_exists(&m, 4));
    assert!(save::slot_memory(&m, 4).is_none());
}

#[test]
fn drift_speed_moves_with_no_sine_and_wraps_in_the_configured_area() {
    let mut m = machine();
    let colour = [235, 80, 70, 255];
    let mut surface = Surface::new(1, 1);
    surface.fill(surface.rect(), colour, 255);
    m.sys
        .gfx
        .set_object(
            ObjectRef::fg(0),
            ObjectData::Drift {
                name: "flake".into(),
                image: Rc::new(Image::from_surface(surface)),
            },
        )
        .unwrap()
        .params
        .visible = true;
    command(
        &mut m,
        1,
        81,
        1031,
        &[0, 1, 0, 0, 0, 0, 20000, 0, 0, 1, 0, 1000, 10, 8, 29, 8],
    );
    let pos = |m: &mut Machine| {
        let f = screen::compose_scene(&mut m.sys);
        (10..30).find(|&x| f.pixel(x, 8) == colour).unwrap()
    };
    let start = pos(&mut m);
    m.sys.clock.advance(250);
    assert_eq!((start - pos(&mut m) + 20) % 20, 5);
    m.sys.clock.advance(750);
    assert_eq!(pos(&mut m), start);
}

#[test]
fn string_positions_count_sjis_characters_and_reject_empty_patterns() {
    let mut m = machine();
    for (op, key, expected) in [
        (30, "a", 1),
        (31, "a", 3),
        (31, "夏", 2),
        (30, "", -1),
        (31, "", -1),
        (30, "a夏", 1),
    ] {
        named_command(
            &mut m,
            10,
            op,
            vec![
                Expr::Str(Nls::Sjis.encode("夏a夏a")),
                Expr::Str(Nls::Sjis.encode(key)),
            ],
        );
        assert_eq!(m.store, expected);
    }
}

#[test]
fn paused_and_kept_child_commands_survive_save_load_and_rebase() {
    let mut m = machine();
    capture(&mut m, 4, [44, 22, 7, 255]);
    let r = ObjectRef {
        bg: true,
        buf: 8,
        child: Some(5),
    };
    command(&mut m, 2, 72, 1005, &[8, 5, 4]);
    command(&mut m, 2, 74, 1001, &[8, 5, 32]);
    command(&mut m, 2, 74, 5, &[8, 5]);
    command(&mut m, 2, 74, 1005, &[8, 5, 50]);
    m.sys.clock.advance(20);
    command(&mut m, 2, 74, 1, &[8, 5]);
    m.mark_savepoint();
    save::save_slot(&mut m, 7).unwrap();
    m.sys.clock.advance(200);
    save::load_slot(&mut m, 7).unwrap();
    m.sys.clock.advance(300);
    m.sys.gfx.update(520);
    assert!(m.sys.gfx.object(r).unwrap().data.is_some());
    command(&mut m, 2, 74, 2, &[8, 5]);
    assert_eq!(
        m.sys
            .gfx
            .object(r)
            .unwrap()
            .animation
            .as_ref()
            .unwrap()
            .start,
        500
    );
    command(&mut m, 2, 74, 6, &[8, 5]);
    let a = m.sys.gfx.object(r).unwrap().animation.as_ref().unwrap();
    assert_eq!((a.parameter, a.start), (32, 520));
}

#[test]
fn get_input_limits_encoded_bytes_and_focus_wraps() {
    let mut m = machine();
    command(&mut m, 1, 4, 1700, &[16, 0, 0, 8, 8, 8]);
    assert!(m.sys.ui.inputs.is_empty());
    command(&mut m, 1, 4, 1700, &[1, 0, 0, 8, 8, 8]);
    command(&mut m, 1, 4, 1703, &[15]);
    assert_eq!(m.sys.ui.focused_input, Some(1));
    let value = format!("A{}", "夏".repeat(17));
    named_command(
        &mut m,
        4,
        1710,
        vec![Expr::Int(1), Expr::Str(Nls::Sjis.encode(&value))],
    );
    let dest = Expr::Mem {
        bank: reallive::expr::bank::STR_S,
        index: Box::new(Expr::Int(1)),
    };
    named_command(&mut m, 4, 1711, vec![Expr::Int(1), dest]);
    assert_eq!(m.memory.local.str_s[1], format!("A{}", "夏".repeat(15)));
}

#[test]
fn voice_groups_and_sparse_window_styles_use_the_games_own_ids() {
    let mut e = engine(b"test");
    let wait = reallive::longop::Wait::for_ms(&e.machine, 1000);
    e.machine.push_long_op(Box::new(wait));
    let ini = Rc::new(reallive::gameexe::Gameexe::parse(
        "#KOEONOFF.007.(002,005).OFF=\"Aki\"\n#WAKU.000.000.NAME=\"plain\"\n#WAKU.000.003.NAME=\"dark\"\n",
    ));
    e.machine.gameexe = ini.clone();
    e.machine.sys.gameexe = ini.clone();
    e.machine.sys.settings = reallive::settings::Settings::from_gameexe(&ini);
    e.machine.sys.sound = reallive::sound::Sound::new(&ini, false);
    e.machine.sys.text.windows[0].waku_setno = 0;
    let enabled = |e: &Engine, id| {
        e.machine
            .sys
            .sound
            .character_enabled(&e.machine.sys.settings, id)
    };
    assert!(!enabled(&e, 2) && !enabled(&e, 5) && enabled(&e, 7));
    modules::menu::invoke_syscom(&mut e.machine, syscom::USE_KOE, None).unwrap();
    e.input(InputEvent::KeyDown(Key::Right));
    e.tick(1);
    assert!(enabled(&e, 2) && enabled(&e, 5));
    assert!(
        e.machine.sys.ui.overlay.as_ref().unwrap().rows[0]
            .text
            .contains("Aki")
    );
    e.input(InputEvent::KeyDown(Key::Escape));
    e.tick(1);
    assert!(!enabled(&e, 2) && !enabled(&e, 5));
    modules::menu::invoke_syscom(&mut e.machine, syscom::WINDOW_DECORATION_STYLE, None).unwrap();
    e.input(InputEvent::KeyDown(Key::Right));
    e.tick(1);
    assert!(!e.finished());
    assert_eq!(e.machine.sys.settings.waku_all, 3);
    e.input(InputEvent::KeyDown(Key::Escape));
    e.tick(1);
    assert_eq!(e.machine.sys.settings.waku_all, 0);
}

#[test]
fn modal_click_including_its_later_release_never_reaches_object_buttons() {
    let mut e = engine(b"test");
    let wait = reallive::longop::Wait::for_ms(&e.machine, 1000);
    e.machine.push_long_op(Box::new(wait));
    command(&mut e.machine, 1, 4, 1218, &[]);
    e.tick(1);
    e.render();
    let (_, x, y, _, _) = e.machine.sys.ui.overlay.as_ref().unwrap().hit_rects[1];
    let r = ObjectRef::fg(4);
    coloured_object(&mut e.machine, r);
    let p = &mut e.machine.sys.gfx.object_mut(r).unwrap().params;
    p.x = x;
    p.y = y;
    p.button.is_button = 1;
    p.button.group = 2;
    p.button.number = 47;
    e.machine.sys.input.mouse = (x, y);
    command(&mut e.machine, 0, 2, 22, &[2]);
    command(&mut e.machine, 0, 2, 30, &[]);
    assert_eq!(e.machine.store, 47);
    e.input(InputEvent::Press(Button::Left));
    e.tick(1);
    assert!(e.machine.sys.ui.overlay.is_none());
    e.input(InputEvent::Release(Button::Left));
    e.tick(1);
    command(&mut e.machine, 0, 2, 32, &[]);
    assert_eq!(e.machine.store, -1);
    assert_eq!(e.machine.sys.input.button_state, [0, 0]);
    assert!(!e.finished());
    e.input(InputEvent::Press(Button::Left));
    e.input(InputEvent::Release(Button::Left));
    e.tick(1);
    command(&mut e.machine, 0, 2, 32, &[]);
    assert_eq!(e.machine.store, 47);
}

#[test]
fn return_wait_is_separate_from_auto_mode_and_from_the_cursor_banks() {
    use reallive::bytecode::asm;
    let mut code = asm::command(Opcode::new(0, 3, 15, 0), 0, &[]);
    code.extend(asm::line(38));
    let mut e = engine(&code);
    let m = &mut e.machine;
    command(m, 1, 4, 364, &[7]);
    command(m, 1, 4, 366, &[9]);
    command(m, 1, 4, 364, &[32]);
    command(m, 1, 4, 363, &[]);
    assert_eq!(m.store, 7);
    command(m, 1, 4, 365, &[]);
    assert_eq!(m.store, 9);
    command(m, 1, 4, 362, &[]);
    command(m, 1, 4, 360, &[]);
    assert_eq!(m.store, 0);
    command(m, 1, 4, 361, &[]);
    command(m, 1, 4, 360, &[]);
    assert_eq!(m.store, 1);
    command(m, 1, 4, 341, &[-4]);
    command(m, 1, 4, 340, &[]);
    assert_eq!(m.store, 0);
    command(m, 1, 4, 341, &[125]);
    command(m, 1, 4, 342, &[]);
    assert_eq!(m.store, 0);
    command(m, 1, 4, 343, &[]);
    command(m, 1, 4, 342, &[]);
    assert_eq!(m.store, 1);
    e.tick(0);
    e.tick(124);
    assert!(e.waiting_for_input());
    e.tick(1);
    assert_eq!(e.machine.line, 38);
    for (op, ms) in [(344, 125), (343, 60000)] {
        let mut e = engine(&code);
        command(&mut e.machine, 1, 4, 341, &[ms]);
        command(&mut e.machine, 1, 4, op, &[]);
        e.tick(0);
        e.tick(61_000);
        assert!(e.waiting_for_input());
        e.input(InputEvent::KeyDown(Key::Enter));
        e.tick(1);
        assert_eq!(e.machine.line, 38);
    }
}

fn choice_game(op: u16) -> Engine {
    use reallive::bytecode::asm;
    let mut code = asm::command(Opcode::new(0, 2, op, 0), 2, &[]);
    code.extend_from_slice(b"{\"one\"");
    code.extend(asm::line(3));
    code.extend_from_slice(b"\"two\"");
    code.extend(asm::line(4));
    code.push(b'}');
    code.extend(asm::line(82));
    let mut e = engine(&code);
    e.machine.halt_on_error = true;
    e
}

#[test]
fn all_four_cancelable_choice_forms_parse_and_return_minus_one() {
    for op in 10..=13 {
        let mut e = choice_game(op);
        e.tick(0);
        assert!(e.machine.sys.selection.is_some(), "{op}");
        e.input(InputEvent::KeyDown(Key::Escape));
        e.tick(1);
        assert!(e.machine.sys.selection.is_none());
        assert!(e.machine.sys.ui.requests.is_empty());
        assert_eq!((e.machine.store, e.machine.line), (-1, 82));
        assert!(e.machine.diagnostics.unimplemented.is_empty());
    }
}

#[test]
fn selection_pointer_wait_and_flashing_follow_virtual_time() {
    let mut e = choice_game(0);
    let ini = Rc::new(reallive::gameexe::Gameexe::parse(
        "#SEL_WAIT=150\n#SEL_FLUSH_CNT=1\n",
    ));
    e.machine.gameexe = ini.clone();
    e.machine.sys.gameexe = ini;
    for op in [220, 222, 224, 227] {
        command(&mut e.machine, 1, 4, op, &[]);
    }
    e.tick(0);
    assert_eq!(e.machine.sys.warp_cursor, Some(e.machine.sys.input.mouse));
    e.input(InputEvent::KeyDown(Key::Enter));
    e.tick(149);
    assert_ne!(e.machine.line, 82);
    e.input(InputEvent::KeyDown(Key::Down));
    e.input(InputEvent::KeyDown(Key::Enter));
    e.tick(1);
    assert_eq!(e.machine.store, 1);
    let selected = |e: &Engine| e.machine.sys.selection.as_ref().unwrap().highlighted;
    assert_eq!(selected(&e), Some(1));
    e.tick(49);
    assert_eq!(selected(&e), Some(1));
    e.tick(1);
    assert_eq!(selected(&e), None);
    e.tick(50);
    assert_eq!(selected(&e), Some(1));
    e.tick(50);
    assert_eq!(e.machine.line, 82);
    assert!(e.machine.sys.text.states[0].visible);
}

#[test]
fn packed_ard_lookup_is_case_insensitive_and_loose_files_override_it() {
    for loose in [false, true] {
        let mut m = machine();
        let dir = m.sys.resources.root().to_owned();
        std::fs::create_dir(&dir).unwrap();
        let mut map = vec![0; 289];
        map[8] = 1;
        map[12] = 1;
        map[288] = 23;
        let block = literal_block(&map, true);
        let mut pak = vec![0; 4 + 72 + 9];
        pak[0] = 72;
        pak[8] = 1;
        pak[16..24].copy_from_slice(b"Menu.Ard");
        pak[56..60].copy_from_slice(&(block.len() as u32).to_le_bytes());
        pak[60] = 13;
        pak.extend(block);
        std::fs::write(dir.join("ARD.PAK"), pak).unwrap();
        if loose {
            map[288] = 78;
            std::fs::write(dir.join("menu.ard"), literal_block(&map, false)).unwrap();
        }
        named_command(&mut m, 4, 1600, vec![Expr::Str(b"menu".to_vec())]);
        command(&mut m, 1, 4, 1610, &[0, 0]);
        assert_eq!(m.store, if loose { 78 } else { 23 });
        if loose {
            std::fs::remove_file(dir.join("menu.ard")).unwrap();
        }
        std::fs::remove_file(dir.join("ARD.PAK")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

fn var(bank: u8, index: i32) -> Expr {
    Expr::Mem {
        bank,
        index: Box::new(Expr::Int(index)),
    }
}

#[test]
fn max_strfind_reads_inclusive_references_without_modifying_either_endpoint() {
    use reallive::expr::bank::{STR_K, STR_M, STR_S};
    let mut m = machine();
    m.halt_on_error = true;
    for bank in [STR_S, STR_M, STR_K] {
        for (at, s) in [(0, "a夏"), (2, "A夏"), (4, "a夏")] {
            m.memory
                .set_string(bank, at, s.into(), &mut m.stack[0].vars)
                .unwrap();
        }
        for (op, s, lo, hi, want) in [
            (32, "a夏", 4, 1, 2),
            (33, "a夏", 1, 4, 4),
            (33, "a夏", 1, 3, -1),
            (32, "Ａ夏", 1, 4, -1),
            (32, "A夏", 0, 0, 0),
            (33, "", 0, 4, -1),
        ] {
            named_command(
                &mut m,
                10,
                op,
                vec![Expr::Str(Nls::Sjis.encode(s)), var(bank, lo), var(bank, hi)],
            );
            assert_eq!(m.store, want);
        }
        assert_eq!(m.memory.string(bank, 4, &m.frame().vars).unwrap(), "a夏");
    }
    named_command(
        &mut m,
        10,
        32,
        vec![
            Expr::Str(Nls::Sjis.encode("a夏")),
            var(STR_S, 0),
            var(STR_M, 4),
        ],
    );
    assert_eq!(m.store, -1);
}

#[test]
fn max_string_buffers_use_all_payload_bytes_without_splitting_sjis() {
    use reallive::expr::bank::STR_S;
    let mut m = machine();
    named_command(
        &mut m,
        10,
        40,
        vec![
            var(STR_S, 1),
            Expr::Str(Nls::Sjis.encode("A夏冬")),
            Expr::Int(3),
        ],
    );
    assert_eq!(m.memory.local.str_s[1], "A夏");
    named_command(&mut m, 10, 41, vec![var(STR_S, 1), Expr::Int(2)]);
    assert_eq!(m.memory.local.str_s[1], "A");
}

#[test]
fn max_dynamic_bank_wire_ids_are_distinct_and_freezes_end_only_after_last_free() {
    use reallive::memory::IntRef;
    let mut m = machine();
    m.memory.local.ints[0][0] = 7;
    m.mark_savepoint();
    m.memory.local.ints[0][0] = 23;
    for (i, letter) in ['H', 'I', 'J'].into_iter().enumerate() {
        let op = 3600 + i as u16 * 10;
        let word = IntRef::named(&letter.to_string(), 1).unwrap();
        assert!(m.read_int(word).is_err());
        command(&mut m, 1, 4, op, &[2]);
        assert_eq!(m.read_int(word).unwrap(), 0);
        for (width, bits) in [32, 1, 2, 4, 8].into_iter().enumerate() {
            let last = 64 / bits - 1;
            let wire = 7 + i as u8 + width as u8 * 26;
            let r = IntRef::from_bytecode(wire, last).unwrap();
            assert_eq!(r.to_bytecode(), wire);
            assert_eq!(r.bank, word.bank);
            m.write_int(word, 0).unwrap();
            m.write_int(r, 1).unwrap();
            assert_eq!(m.read_int(word).unwrap(), 1i32 << (32 - bits));
            assert!(
                m.write_int(
                    IntRef {
                        index: last + 1,
                        ..r
                    },
                    0
                )
                .is_err()
            );
        }
        m.write_int(word, op as i32).unwrap();
    }
    for (i, op) in [3601, 3611, 3621].into_iter().enumerate() {
        m.mark_savepoint();
        assert_eq!(m.memory.savepoint.ints[0][0], 7);
        let word = IntRef::from_bytecode(7 + i as u8, 1).unwrap();
        assert_eq!(m.read_int(word).unwrap(), op - 1);
        command(&mut m, 1, 4, op as u16, &[]);
        assert!(m.read_int(word).is_err());
    }
    m.mark_savepoint();
    assert_eq!(m.memory.savepoint.ints[0][0], 23);
}

#[test]
fn max_dynamic_flag_script_runs_and_resize_discards_previous_data() {
    use reallive::{
        bytecode::asm,
        expr::encode::{binary, int, mem},
        memory::IntRef,
    };
    let mut code = asm::command(Opcode::new(1, 4, 3600, 0), 1, &[int(2)]);
    code.extend(binary(&mem(111, 7), 30, &int(42)));
    code.extend(binary(&mem(0, 0), 30, &mem(7, 1)));
    code.extend(asm::command(Opcode::new(1, 4, 3600, 0), 1, &[int(1)]));
    code.extend(asm::line(25));
    let mut e = engine(&code);
    e.machine.halt_on_error = true;
    e.tick(0);
    assert_eq!(e.machine.line, 25);
    assert_eq!(e.machine.memory.local.ints[0][0], 42 << 24);
    assert_eq!(
        e.machine.read_int(IntRef::named("H", 0).unwrap()).unwrap(),
        0
    );
    assert!(e.machine.read_int(IntRef::named("H", 1).unwrap()).is_err());
}

#[test]
fn max_input_limits_depend_on_destination_and_text_precedes_brush() {
    use reallive::expr::bank::{STR_K, STR_M, STR_S};
    let mut e = engine(b"test");
    e.machine.profile = reallive::engine::Profile::Max;
    command(
        &mut e.machine,
        1,
        4,
        1700,
        &[0, 10, 15, 120, 20, 14, 1, 2, 3, 4, 5, 6],
    );
    let field = &e.machine.sys.ui.inputs[&0];
    assert_eq!(field.foreground, [1, 2, 3]);
    assert_eq!(field.background, [4, 5, 6]);
    command(&mut e.machine, 1, 4, 1703, &[0]);
    e.input(InputEvent::Text(format!("A{}", "夏".repeat(150))));
    e.input(InputEvent::KeyDown(Key::Enter));
    command(&mut e.machine, 1, 4, 1712, &[]);
    assert_eq!(e.machine.store, 0);
    for (bank, n) in [(STR_S, 127), (STR_M, 127), (STR_K, 30)] {
        named_command(&mut e.machine, 4, 1711, vec![Expr::Int(0), var(bank, 1)]);
        assert_eq!(
            e.machine
                .memory
                .string(bank, 1, &e.machine.frame().vars)
                .unwrap(),
            format!("A{}", "夏".repeat(n))
        );
    }
}

#[test]
fn max_switch_forms_control_the_same_selection_and_mouse_state() {
    let mut e = engine(b"test");
    for (setter, on) in [
        (240, 220),
        (242, 222),
        (244, 224),
        (246, 226),
        (248, 230),
        (251, 200),
        (253, 204),
    ] {
        let getter = if setter >= 250 {
            setter - 1
        } else {
            setter + 1
        };
        command(&mut e.machine, 1, 4, on + 1, &[]);
        command(&mut e.machine, 1, 4, getter, &[]);
        assert_eq!(e.machine.store, 0);
        command(&mut e.machine, 1, 4, setter, &[1]);
        command(&mut e.machine, 1, 4, getter, &[]);
        assert_eq!(e.machine.store, 1);
        command(&mut e.machine, 1, 4, setter, &[0]);
        command(&mut e.machine, 1, 4, on, &[]);
        command(&mut e.machine, 1, 4, getter, &[]);
        assert_eq!(e.machine.store, 1);
    }
    assert!(e.cursor_visible());
    e.input(InputEvent::KeyDown(Key::Right));
    assert_eq!(e.machine.sys.warp_cursor, Some((8, 0)));
}

#[test]
fn max_owner_wait_credits_elapsed_text_time_and_retains_minimum() {
    use reallive::bytecode::asm;
    let mut e = engine(&asm::line(83));
    e.machine.halt_on_error = true;
    for (set, get, n, want) in [
        (191, 196, 700, 500),
        (192, 197, 12000, 10000),
        (191, 196, 39, 30),
        (192, 197, 299, 200),
    ] {
        command(&mut e.machine, 1, 4, set, &[n]);
        command(&mut e.machine, 1, 4, get, &[]);
        assert_eq!(e.machine.store, want);
    }
    assert!(!e.machine.sys.settings.auto_mode);
    assert!(reallive::textout::place_char(
        &mut e.machine.sys,
        0,
        '春',
        &[]
    ));
    e.machine.sys.clock.advance(50);
    command(&mut e.machine, 1, 4, 180, &[]);
    e.tick(359);
    assert_ne!(e.machine.line, 83);
    e.tick(1);
    assert_eq!(e.machine.line, 83);
}

#[test]
fn max_choice_pieces_are_evaluated_at_display_time_across_empty_lines() {
    use reallive::{
        bytecode::{Element, asm},
        expr::encode,
        memory::IntRef,
    };
    let mut code = asm::command(Opcode::new(0, 2, 0, 0), 2, &[]);
    code.push(b'{');
    code.extend(asm::line(1));
    code.extend(asm::line(2));
    code.extend_from_slice(b"\"slot \"");
    code.extend(Nls::Sjis.encode("番号"));
    code.extend_from_slice(b"###PRINT(");
    code.extend(encode::int_a(1));
    code.extend_from_slice(b")\"!\"");
    code.extend(asm::line(3));
    code.extend(asm::line(4));
    code.extend_from_slice(b"\"cancel\"");
    code.extend(asm::line(5));
    code.push(b'}');
    let mut m = engine(&code).machine;
    let scene = m.scenario().clone();
    let Element::Command(c) = &scene.script.elements[0] else {
        panic!()
    };
    let CommandKind::Select(sel) = &c.kind else {
        panic!()
    };
    for value in [27, -15] {
        m.write_int(IntRef::named("A", 1).unwrap(), value).unwrap();
        let (choices, _) = reallive::select::evaluate(&mut m, sel).unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].text, format!("slot 番号{value}!"));
        assert_eq!(choices[1].text, "cancel");
    }
}

#[test]
fn read_jump_continue_arms_separately_and_resumes_at_already_read_text() {
    let mut m = engine(b"@\x01\x00@\x02\x00@\x01\x00@\x01\x00").machine;
    m.memory.record_kidoku(1, 1);
    command(&mut m, 1, 4, 2280, &[1]);
    assert!(!m.sys.syscom.skip_mode);
    m.step();
    assert!(m.sys.syscom.skip_mode);
    m.step();
    assert!(!m.sys.syscom.skip_mode);
    command(&mut m, 1, 4, 2380, &[]);
    assert_eq!(m.store, 1);
    m.sys.syscom.skip_mode_allowed = false;
    m.step();
    assert!(!m.sys.syscom.skip_mode);
    m.sys.syscom.skip_mode_allowed = true;
    m.step();
    assert!(m.sys.syscom.skip_mode);
    command(&mut m, 1, 4, 2280, &[0]);
    assert!(m.sys.syscom.skip_mode);
    assert_eq!(modules::sys::read_syscom(&m, 27), 0);
}

#[test]
fn max_control_gain_is_indexed_and_voice_speed_round_trips_in_settings() {
    use reallive::{
        serial::{Reader, Writer},
        settings_io,
    };
    let mut m = machine();
    for (id, vol) in [(0, -1), (63, 74), (64, 33), (-1, 99), (12, 400)] {
        command(&mut m, 1, 4, 2239, &[id, vol]);
    }
    for (id, want) in [(0, 0), (63, 74), (64, 255), (-1, 255), (12, 255), (1, 255)] {
        command(&mut m, 1, 4, 2339, &[id]);
        assert_eq!(m.store, want);
    }
    for (id, v) in [(2281, 1), (2282, 0), (2283, 1), (2284, 450)] {
        command(&mut m, 1, 4, id, &[v]);
    }
    let mut w = Writer::new();
    settings_io::write(&mut w, &m.sys);
    let mut loaded = machine();
    settings_io::read(&mut Reader::new(&w.bytes), &mut loaded.sys).unwrap();
    for (op, want) in [(2381, 1), (2382, 0), (2383, 1), (2384, 300), (2643, 200)] {
        command(&mut loaded, 1, 4, op, &[]);
        assert_eq!(loaded.store, want, "op {op}");
    }
    assert_eq!(loaded.sys.settings.koe_control_volume[63], 74);
    let mut legacy = machine();
    settings_io::read(
        &mut Reader::new(&w.bytes[..w.bytes.len() - 77]),
        &mut legacy.sys,
    )
    .unwrap();
    assert_eq!(legacy.sys.settings.koe_control_volume, [255; 64]);
    assert_eq!(legacy.sys.settings.koe_speed_enabled, [false; 3]);
    assert_eq!(legacy.sys.settings.koe_speed_percent, 200);
}

#[test]
fn max_voice_waits_use_the_resulting_pcm_and_replay_does_not_write_history() {
    let (mut m, file) = audio_machine();
    let voice = file.with_file_name("z000000042.wav");
    std::fs::rename(&file, &voice).unwrap();
    m.profile = reallive::engine::Profile::Max;
    command(&mut m, 1, 4, 2281, &[1]);
    command(&mut m, 1, 4, 2225, &[1]);
    command(&mut m, 1, 23, 0, &[42, 3]);
    assert!(!m.sys.sound.koe_playing(1));
    command(&mut m, 1, 23, 8, &[42, 4]);
    assert!(m.sys.sound.koe_playing(499));
    assert!(!m.sys.sound.koe_playing(500));
    assert_eq!(m.sys.last_koe, (42, 4));
    command(&mut m, 1, 4, 795, &[]);
    assert!(m.sys.sound.koe_playing(999));
    assert!(!m.sys.sound.koe_playing(1000));
    command(&mut m, 1, 4, 2225, &[2]);
    for op in 15..=20 {
        command(&mut m, 1, 23, op, &[42, 7]);
        assert!(m.current_long_op().is_none());
        assert!(m.sys.sound.koe_playing(499));
        assert!(!m.sys.sound.koe_playing(500));
    }
    assert_eq!(m.sys.last_koe, (42, 7));
    assert_eq!(m.sys.text.current_page.voices, vec![42, 42]);
    command(&mut m, 1, 23, 101, &[]);
    assert!(m.sys.text.states[0].koe_markers.is_empty());
    assert!(m.sys.last_koe.0 < 0);
    command(&mut m, 1, 23, 1, &[42]);
    assert!(m.current_long_op().is_some());
    std::fs::remove_file(&voice).unwrap();
    std::fs::remove_dir(voice.parent().unwrap()).unwrap();
}

fn max_menu_machine() -> Machine {
    let mut m = machine();
    m.profile = reallive::engine::Profile::Max;
    m.gameexe = Rc::new(reallive::Gameexe::parse(
        "#CANCELCALL_MOD=1\n#CANCELCALL=1,0\n",
    ));
    m.sys.gameexe = m.gameexe.clone();
    m
}

#[test]
fn max_special_copy_updates_caller_savepoint_and_selection_independently() {
    use reallive::expr::bank::STR_S;
    let mut m = max_menu_machine();
    m.mark_savepoint();
    save::remember_selection(&mut m);
    m.memory.local.ints[0][0] = 1;
    m.mark_savepoint();
    m.memory.local.ints[0][0] = 2;
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    m.memory.local.ints[0][..4].copy_from_slice(&[99, 11, 22, 33]);
    m.memory.local.ints[1][0] = 0b111111;
    // SEEN8000 +0x203 and +0x224 in the SDK sample.
    m.memory.local.ints[3].fill(87);
    m.memory.local.ints[0][1999] = 93;
    for i in 0..4 {
        m.memory.local.local_names[i] = format!("name{i}");
        m.memory.local.str_s[i] = format!("台詞{i}");
    }
    let mut copy = |opcode, overload, args: Vec<Expr>| {
        let c = Command {
            op: Opcode::new(0, 4, opcode, overload),
            argc: args.len() as u16,
            kind: CommandKind::Plain,
            params: args
                .into_iter()
                .map(|value| Param { raw: vec![], value })
                .collect(),
        };
        modules::dispatch(&mut m, &c).unwrap();
    };
    copy(2000, 2, vec![var(3, 0), var(3, 1999)]);
    copy(2000, 0, vec![var(0, 1999)]);
    copy(2000, 0, vec![var(0, 1)]);
    copy(2002, 0, vec![var(0, 2)]);
    copy(2004, 0, vec![var(0, 3)]);
    copy(2000, 2, vec![var(27, 4), var(27, 1)]);
    copy(2000, 3, vec![var(STR_S, 2), var(STR_S, 0)]);
    copy(2004, 1, vec![var(STR_S, 3)]);
    copy(2001, 1, vec![Expr::Int(1), Expr::Int(0)]);
    copy(2003, 0, vec![Expr::Int(2)]);
    copy(2005, 0, vec![Expr::Int(3)]);
    m.mark_savepoint();
    save::remember_selection(&mut m);
    assert_eq!(m.memory.local.ints[0][0], 99);
    command(&mut m, 0, 4, 301, &[]);
    assert_eq!(&m.memory.local.ints[0][..4], &[2, 11, 22, 33]);
    assert_eq!(m.memory.local.ints[1][0], 0b011110);
    assert_eq!(
        &m.memory.local.local_names[..4],
        &["name0", "name1", "name2", "name3"]
    );
    assert_eq!(&m.memory.savepoint.ints[0][..4], &[1, 11, 0, 33]);
    assert_eq!(
        &m.memory.savepoint.local_names[..4],
        &["name0", "name1", "", "name3"]
    );
    assert_eq!(
        &m.memory.savepoint.str_s[..4],
        &["台詞0", "台詞1", "台詞2", "台詞3"]
    );
    assert!(save::return_to_previous_selection(&mut m).unwrap());
    assert_eq!(&m.memory.local.ints[0][..4], &[0, 11, 0, 0]);
    assert_eq!(m.memory.local.ints[3], vec![87; 2000]);
    assert_eq!(m.memory.local.ints[0][1999], 93);
    assert_eq!(m.memory.local.ints[1][0], 0b011110);
    assert_eq!(
        &m.memory.local.local_names[..4],
        &["name0", "name1", "", ""]
    );
    assert_eq!(&m.memory.local.str_s[..4], &["台詞0", "台詞1", "台詞2", ""]);
}

#[test]
fn max_ready_commands_take_effect_only_after_special_return() {
    let mut m = max_menu_machine();
    m.sys.syscom.skip_mode = true;
    m.sys.text.backlog.push(Default::default());
    m.sys.text.windows[0].msgbk_use = true;
    m.sys.text.states[0].visible = true;
    m.sys.text.set_kidoku_read(true);
    command(&mut m, 0, 4, 200, &[]);
    assert_eq!(m.stack[0].ip, 1);
    assert!(!m.sys.syscom.skip_mode);
    command(&mut m, 0, 4, 1101, &[]);
    command(&mut m, 0, 4, 1102, &[]);
    assert_eq!(m.store, 1);
    command(&mut m, 0, 4, 1010, &[]);
    assert!(m.sys.text.backlog_view.is_none());
    command(&mut m, 0, 4, 301, &[]);
    assert!(!m.sys.syscom.skip_mode);
    assert_eq!(m.sys.text.backlog_view, Some(0));
    m.sys.text.backlog_view = None;
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    command(&mut m, 0, 4, 1100, &[]);
    command(&mut m, 0, 4, 1000, &[]);
    assert!(!m.sys.text.hidden_temporarily && !m.sys.syscom.skip_mode);
    command(&mut m, 0, 4, 301, &[]);
    assert!(m.sys.syscom.skip_mode);
    assert!(m.sys.text.hidden_temporarily);
    assert_eq!(m.current_long_op().unwrap().name(), "show background");
}

fn voice_query(m: &mut Machine, op: u16, args: &[i32]) -> (i32, i32, i32) {
    let mut values = vec![var(0, 0), var(0, 1)];
    values.extend(args.iter().copied().map(Expr::Int));
    let c = Command {
        op: Opcode::new(1, 4, op, args.len() as u8),
        argc: values.len() as u16,
        kind: CommandKind::Plain,
        params: values
            .into_iter()
            .map(|value| Param { raw: vec![], value })
            .collect(),
    };
    modules::dispatch(m, &c).unwrap();
    (
        m.store,
        m.memory.local.ints[0][0],
        m.memory.local.ints[0][1],
    )
}

#[test]
fn max_voice_command_filters_are_independent_of_replay_and_the_mixer() {
    let mut m = max_menu_machine();
    m.sys.settings.enabled[reallive::settings::channel::KOE] = false;
    command(&mut m, 1, 23, 0, &[21, 3]);
    command(&mut m, 1, 23, 8, &[22, 4]);
    command(&mut m, 1, 23, 15, &[23, 5]);
    assert_eq!(voice_query(&mut m, 780, &[]), (1, 22, 4));
    assert_eq!(voice_query(&mut m, 780, &[1]), (1, 21, 3));
    assert_eq!(voice_query(&mut m, 780, &[2]), (1, 22, 4));
    assert_eq!(voice_query(&mut m, 797, &[]), (1, 23, 5));
    command(&mut m, 1, 4, 796, &[]);
    assert_eq!(m.store, 1);
    command(&mut m, 1, 23, 4, &[]);
    assert_eq!(m.store, 0);
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    command(&mut m, 1, 23, 0, &[24, 6]);
    assert_eq!(voice_query(&mut m, 780, &[1, 0]), (1, 21, 3));
    assert_eq!(voice_query(&mut m, 780, &[1, 1]), (1, 24, 6));
    assert_eq!(voice_query(&mut m, 797, &[]), (1, 23, 5));
    command(&mut m, 0, 4, 301, &[]);
    command(&mut m, 1, 4, 781, &[55, 7, -1, -1]);
    for scope in 0..2 {
        for kind in 0..3 {
            assert_eq!(voice_query(&mut m, 780, &[kind, scope]), (1, 55, 7));
        }
    }
    assert_eq!(voice_query(&mut m, 797, &[]), (1, 23, 5));
    command(&mut m, 1, 23, 101, &[]);
    assert_eq!(voice_query(&mut m, 797, &[]), (0, -1, -1));
    assert_eq!(voice_query(&mut m, 780, &[]), (1, 55, 7));
}

#[test]
fn max_voice_filename_modes_select_different_audio_and_replay_keeps_the_original_mode() {
    let (mut m, file) = audio_machine();
    m.profile = reallive::engine::Profile::Max;
    let dir = file.parent().unwrap();
    for (name, len) in [
        ("z0100042.wav", 800),
        ("z00100042.wav", 1600),
        ("z000100042.wav", 2400),
    ] {
        let pcm = reallive::sound::Pcm {
            rate: 8000,
            channels: 1,
            samples: vec![100; len],
            loop_start: None,
        };
        std::fs::write(dir.join(name), pcm.to_wav()).unwrap();
    }
    for (mode, ms) in [(0, 100), (1, 200), (2, 300)] {
        command(&mut m, 1, 23, 100, &[mode]);
        command(&mut m, 1, 23, 0, &[100042]);
        assert!(
            m.sys.sound.koe_playing(ms - 1),
            "{:?}",
            m.diagnostics.errors
        );
        assert!(!m.sys.sound.koe_playing(ms));
    }
    command(&mut m, 1, 23, 100, &[0]);
    command(&mut m, 1, 4, 795, &[]);
    assert!(m.sys.sound.koe_playing(299));
    command(&mut m, 1, 23, 101, &[]);
    assert!(m.sys.sound.koe_playing(299));
    command(&mut m, 1, 4, 795, &[]);
    assert!(!m.sys.sound.koe_playing(1));
    command(&mut m, 1, 23, 100, &[]);
    command(&mut m, 1, 23, 0, &[100042]);
    assert!(m.sys.sound.koe_playing(299));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn max_action_checks_report_menu_availability_before_entry_and_while_suspended() {
    let mut m = max_menu_machine();
    for (op, want) in [(746, 2), (751, 2), (756, 0)] {
        command(&mut m, 1, 4, op, &[]);
        assert_eq!(m.store, want);
    }
    m.sys.text.states[0].visible = true;
    m.sys.text.set_kidoku_read(true);
    m.sys.text.windows[0].msgbk_use = true;
    m.sys.text.backlog.push(Default::default());
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    m.sys.text.states[0].visible = false;
    m.sys.text.set_kidoku_read(false);
    for op in [746, 751, 756] {
        command(&mut m, 1, 4, op, &[]);
        assert_eq!(m.store, 1);
    }
    command(&mut m, 0, 4, 301, &[]);
    command(&mut m, 1, 4, 1212, &[25]);
    command(&mut m, 1, 4, 746, &[]);
    assert_eq!(m.store, 0);
}

#[test]
fn max_voice_respects_both_individual_and_group_switches() {
    let (mut m, file) = audio_machine();
    let voice = file.with_file_name("z000000042.wav");
    std::fs::rename(&file, &voice).unwrap();
    let ini = reallive::Gameexe::parse(
        "#KOEONOFF.002.002.OFF=\"Actor\"\n#KOEONOFF.008.(002,003).ON=\"Group\"\n",
    );
    m.sys.settings = reallive::settings::Settings::from_gameexe(&ini);
    m.sys.sound = reallive::sound::Sound::new(&ini, false);
    m.profile = reallive::engine::Profile::Max;
    for (individual, group, want) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        m.sys.settings.use_koe.insert(2, individual);
        m.sys.settings.use_koe.insert(8, group);
        command(&mut m, 1, 23, 0, &[42, 2]);
        assert_eq!(m.sys.sound.koe_playing(25), want);
        command(&mut m, 1, 23, 5, &[]);
        command(&mut m, 1, 23, 8, &[42, 2]);
        assert!(m.sys.sound.koe_playing(25));
        command(&mut m, 1, 23, 5, &[]);
    }
    std::fs::remove_file(&voice).unwrap();
    std::fs::remove_dir(voice.parent().unwrap()).unwrap();
}

#[test]
fn max_effective_jump_is_distinct_from_skip_selection_and_temporary_gates() {
    let mut m = max_menu_machine();
    m.sys.text.set_kidoku_read(true);
    let query = |m: &mut Machine, op| {
        command(m, 1, 4, op, &[]);
        m.store
    };
    command(&mut m, 1, 4, 333, &[]);
    assert_eq!(query(&mut m, 355), 1);
    command(&mut m, 1, 4, 357, &[]);
    assert_eq!(query(&mut m, 332), 1);
    assert_eq!(query(&mut m, 355), 0);
    m.sys.input.ctrl = true;
    assert_eq!(query(&mut m, 355), 1);
    command(&mut m, 1, 4, 359, &[]);
    assert_eq!(query(&mut m, 355), 0);
    assert_eq!(query(&mut m, 350), 1);
    assert_eq!(query(&mut m, 353), 1);
    command(&mut m, 1, 4, 356, &[]);
    m.sys.input.ctrl = false;
    assert_eq!(query(&mut m, 355), 0);
    command(&mut m, 1, 4, 358, &[]);
    assert_eq!(query(&mut m, 355), 1);
    command(&mut m, 1, 4, 331, &[]);
    command(&mut m, 1, 4, 333, &[]);
    assert_eq!(query(&mut m, 332), 0);
    command(&mut m, 1, 4, 330, &[]);
    command(&mut m, 1, 4, 333, &[]);
    command(&mut m, 1, 4, 352, &[]);
    assert_eq!(query(&mut m, 332), 0);
    assert_eq!(query(&mut m, 350), 0);
}

fn invoke(m: &mut Machine, op: Opcode, args: Vec<Expr>) -> anyhow::Result<reallive::machine::Next> {
    modules::dispatch(
        m,
        &Command {
            op,
            argc: args.len() as u16,
            params: args
                .into_iter()
                .map(|value| Param { raw: vec![], value })
                .collect(),
            kind: CommandKind::Plain,
        },
    )
}

#[test]
fn synthetic_probes_have_no_ui_or_filesystem_dependency() {
    for mut m in [machine(), max_menu_machine()] {
        m.halt_on_error = true;
        m.store = -1;
        named_command(
            &mut m,
            5,
            114,
            vec![
                Expr::Str(b"missing/file".to_vec()),
                Expr::Str(b"key".to_vec()),
                Expr::Int(55),
            ],
        );
        assert_eq!(m.store, 1);
        m.store = 42;
        command(&mut m, 1, 5, 120, &[]);
        assert_eq!(m.store, 1);
        assert!(m.current_long_op().is_none());
        assert!(m.diagnostics.unimplemented.is_empty());
        assert!(invoke(&mut m, Opcode::new(1, 5, 119, 0), vec![]).is_err());
    }
}

#[test]
fn max_flagindex_and_invalid_object_opcodes() {
    let mut m = max_menu_machine();
    m.halt_on_error = true;
    m.memory.local.ints[0][4] = 500;
    m.memory.local.ints[5][500] = 73;
    invoke(
        &mut m,
        Opcode::new(0, 3, 2000, 0),
        vec![Expr::Mem {
            bank: 5,
            index: Box::new(var(0, 4)),
        }],
    )
    .unwrap();
    assert_eq!(m.store, 500);
    invoke(
        &mut m,
        Opcode::new(0, 3, 2000, 1),
        vec![var(reallive::expr::bank::STR_S, 12)],
    )
    .unwrap();
    assert_eq!(m.store, 12);
    for ty in [1, 2] {
        for op in [115, 116] {
            assert!(invoke(&mut m, Opcode::new(ty, 61, op, 0), vec![Expr::Int(1)]).is_err());
        }
    }
}

#[test]
fn retail_debug_dialogs_leave_inputs_alone_and_timers_use_32_bit_elapsed_time() {
    let mut m = max_menu_machine();
    m.memory.local.ints[0][3] = 123;
    m.memory.local.str_s[4] = "keep".into();
    m.store = 91;
    for (op, target) in [(30, var(reallive::expr::bank::STR_S, 4)), (31, var(0, 3))] {
        named_command(&mut m, 255, op, vec![Expr::Str(b"?".to_vec()), target]);
    }
    assert_eq!(m.store, 91);
    assert_eq!(m.memory.local.ints[0][3], 123);
    assert_eq!(m.memory.local.str_s[4], "keep");
    for op in 1..=3 {
        m.store = 72;
        command(&mut m, 1, 255, op, &[0]);
        assert_eq!(m.store, 0);
    }
    m.sys.clock.advance(u32::MAX as u64 - 10);
    command(&mut m, 1, 255, 40, &[31]);
    m.sys.clock.advance(5);
    invoke(&mut m, Opcode::new(1, 255, 40, 1), vec![]).unwrap();
    m.sys.clock.advance(12);
    command(&mut m, 1, 255, 41, &[31]);
    assert_eq!(m.store, 17);
    invoke(&mut m, Opcode::new(1, 255, 41, 1), vec![]).unwrap();
    assert_eq!(m.store, 12);
    command(&mut m, 1, 255, 41, &[32]);
    assert_eq!(m.store, 0);
}

#[test]
fn max_mmx_filters_pixels_only_when_all_four_gates_allow_it() {
    use reallive::{
        serial::{Reader, Writer},
        settings_io,
    };
    let mut m = max_menu_machine();
    let setup = |m: &mut Machine| {
        coloured_object(m, ObjectRef::fg(1));
        command(m, 1, 81, 1047, &[1, 200]);
    };
    setup(&mut m);
    let draw = |m: &mut Machine| screen::compose_scene(&mut m.sys).pixel(1, 0);
    let filtered = draw(&mut m);
    command(&mut m, 1, 4, 381, &[]);
    assert_eq!(m.store, 1);
    command(&mut m, 1, 4, 380, &[0]);
    let nearest = draw(&mut m);
    assert_ne!(nearest, filtered);
    command(&mut m, 1, 4, 380, &[-3]);
    assert_eq!(draw(&mut m), filtered);
    command(&mut m, 1, 81, 1073, &[1, 0]);
    assert_eq!(draw(&mut m), nearest);
    command(&mut m, 1, 81, 1073, &[1, 1]);
    m.sys.settings.mmx = false;
    assert_eq!(draw(&mut m), nearest);
    let mut w = Writer::new();
    settings_io::write(&mut w, &m.sys);
    let mut copy = machine();
    settings_io::read(
        &mut Reader::new(&w.bytes[..w.bytes.len() - 6]),
        &mut copy.sys,
    )
    .unwrap();
    assert!(copy.sys.settings.mmx);
    settings_io::read(&mut Reader::new(&w.bytes), &mut copy.sys).unwrap();
    assert!(!copy.sys.settings.mmx);
    m.sys.settings.mmx = true;
    m.sys.gfx = reallive::graphics::Graphics::new(
        &reallive::Gameexe::parse("#MMX_ENABLE=0\n"),
        reallive::font::FontSet::empty(),
    );
    setup(&mut m);
    assert_eq!(draw(&mut m), nearest);
    command(&mut m, 1, 4, 381, &[]);
    assert_eq!(m.store, 1);
}

#[test]
fn haikei_wait_tracks_chain_without_rendering_and_holds_terminal_pixel() {
    use reallive::hik::{Animation, Frame, HikRenderer, HikScript, Layer};
    let clip = |mode, red| {
        let mut image = Image::new(1, 1);
        image.surface.rgba = vec![red, 0, 0, 255];
        Animation {
            multiframe: true,
            next_mode: mode,
            total_ms: 10,
            frames: vec![Frame {
                length_ms: 10,
                opacity: 255,
                pattern: 0,
                image: Rc::new(image),
            }],
            ..Default::default()
        }
    };
    let mut m = max_menu_machine();
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 0);
    let script = HikScript {
        layers: vec![Layer {
            animations: vec![clip(3, 20), clip(2, 90), clip(0, 180)],
            ..Default::default()
        }],
        ..Default::default()
    };
    m.sys.gfx.hik = Some(HikRenderer::new("test", Rc::new(script), m.sys.now()));
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 1);
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0)[0], 20);
    command(&mut m, 1, 40, 1001, &[]);
    let (_, mut wait) = m.long_ops.pop().unwrap();
    m.sys.clock.advance(19);
    assert!(!wait.step(&mut m).unwrap());
    m.sys.clock.advance(1);
    assert!(wait.step(&mut m).unwrap());
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 0);
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0)[0], 90);
    command(&mut m, 1, 40, 1000, &[]);
    m.sys.clock.advance(1_000_000_000);
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 0);
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0)[0], 180);
}

#[test]
fn max_push_flattens_banks_and_pop_resumes_clocks_without_rewinding_globals() {
    use reallive::{
        clock::{FrameCounter, FrameKind},
        object::{Mutator, Property},
    };
    let mut m = max_menu_machine();
    m.halt_on_error = true;
    coloured_object(&mut m, ObjectRef::fg(1));
    m.sys
        .gfx
        .object_mut(ObjectRef::fg(1))
        .unwrap()
        .mutators
        .push(Mutator {
            id: 1,
            repno: 0,
            targets: vec![(Property::X, 0, 100)],
            start: 0,
            duration: 100,
            delay: 0,
            curve: 0,
        });
    m.sys.gfx.stack.push("story".into());
    m.sys.text.active = 2;
    m.sys.text.states[2].visible = true;
    m.sys.timers.set(1, 5, 0, 10);
    m.sys
        .frames
        .set(0, 3, FrameCounter::new(FrameKind::Simple, 0, 100, 100, 0));
    m.sys.clock.advance(20);
    m.sys.gfx.update(20);
    m.memory.local.ints[0][0] = 7;
    m.interrupt = Some((1, 0));
    command(&mut m, 1, 4, 380, &[0]);
    command(&mut m, 0, 4, 100, &[0]);
    assert!(!modules::menu::invoke_cancel_call(&mut m).unwrap());
    assert!(invoke(&mut m, Opcode::new(0, 4, 100, 0), vec![Expr::Int(0)]).is_err());
    assert!(m.sys.gfx.stack.is_empty() && m.interrupt_suspended);
    assert!(!m.sys.text.states[2].visible);
    assert_eq!(m.sys.text.active, 0);
    assert!(m.sys.gfx.mmx);
    assert!(m.sys.gfx.object(ObjectRef::fg(1)).is_none());
    for i in [0, 1] {
        assert_eq!(m.sys.gfx.dc(i).unwrap().pixel(20, 0)[0], 255);
    }
    m.sys.gfx.dc_mut(0).unwrap().rgba[80] = 0;
    assert_eq!(m.sys.gfx.dc(1).unwrap().pixel(20, 0)[0], 255);
    m.sys.clock.advance(1000);
    m.memory.local.ints[0][0] = 9;
    m.memory.global.int_g[0] = 13;
    m.sys.settings.message_speed = 43;
    m.sys.timers.set(1, 5, 1020, 999);
    command(&mut m, 0, 4, 101, &[0, 0]);
    assert_eq!(m.sys.gfx.stack, ["story"]);
    assert_eq!(m.memory.local.ints[0][0], 7);
    assert_eq!(m.memory.global.int_g[0], 13);
    assert_eq!(m.sys.settings.message_speed, 43);
    assert_eq!(m.interrupt, Some((1, 0)));
    assert!(!m.interrupt_suspended && !m.sys.in_menu && !m.sys.gfx.mmx);
    assert!(m.sys.text.states[2].visible);
    assert_eq!(m.sys.text.active, 2);
    assert_eq!(m.sys.timers.read(1, 5, 1020), 30);
    assert_eq!(m.sys.frames.read(0, 3, 1020), 20);
    m.sys.clock.advance(10);
    m.sys.gfx.update(1030);
    assert_eq!(m.sys.gfx.object(ObjectRef::fg(1)).unwrap().params.x, 30);
    assert!(
        invoke(
            &mut m,
            Opcode::new(0, 4, 101, 0),
            vec![Expr::Int(0), Expr::Int(0)]
        )
        .is_err()
    );
}

#[test]
fn max_call_buffer_lifetime_is_separate_from_callback_and_sel_wipe() {
    let mut m = max_menu_machine();
    m.gameexe = Rc::new(reallive::Gameexe::parse(
        "#CANCELCALL_MOD=1\n#CANCELCALL=1,0\n#SEL.004=0,0,639,479,0,0,100,0,0,0,0,0,0,0,255,0\n",
    ));
    m.sys.gameexe = m.gameexe.clone();
    m.sys.text.states[0].visible = true;
    m.sys.text.windows[0].close_anm_time = 20;
    m.sys.text.windows[0].open_anm_time = 30;
    m.memory.local.ints[1][2] = 5;
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].copy_from_slice(&[200, 0, 0, 255]);
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    assert!(!modules::menu::invoke_cancel_call(&mut m).unwrap());
    command(&mut m, 0, 4, 100, &[1]);
    let (_, mut close) = m.long_ops.pop().unwrap();
    assert!(!close.step(&mut m).unwrap());
    m.sys.clock.advance(20);
    assert!(close.step(&mut m).unwrap());
    m.memory.local.ints[1][2] = 9;
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].copy_from_slice(&[0, 0, 200, 255]);
    command(&mut m, 0, 4, 101, &[1, 4]);
    assert_eq!(m.memory.local.ints[1][2], 9);
    assert!(m.sys.in_menu);
    let (_, mut wipe) = m.long_ops.pop().unwrap();
    m.sys.clock.advance(50);
    assert!(!wipe.step(&mut m).unwrap());
    let pixel = screen::compose(&mut m.sys).pixel(0, 0);
    assert!(pixel[0] > 0 && pixel[2] > 0, "{pixel:?}");
    m.sys.clock.advance(50);
    assert!(wipe.step(&mut m).unwrap());
    let (_, mut open) = m.long_ops.pop().unwrap();
    assert!(!open.step(&mut m).unwrap());
    m.sys.clock.advance(30);
    assert!(open.step(&mut m).unwrap());
    command(&mut m, 0, 4, 301, &[]);
    assert_eq!(m.memory.local.ints[1][2], 5);
    assert!(!m.sys.in_menu);
    assert_eq!(m.sys.gfx.dc(0).unwrap().pixel(0, 0), [200, 0, 0, 255]);
}

#[test]
fn max_push_pop_execute_from_bytecode_and_reset_drops_the_pending_menu() {
    use reallive::{
        bytecode::asm,
        expr::encode::{binary, int, mem},
    };
    let mut code = binary(&mem(0, 0), 30, &int(77));
    code.extend(asm::command(Opcode::new(0, 4, 100, 0), 1, &[int(0)]));
    code.extend(binary(&mem(0, 0), 30, &int(3)));
    code.extend(asm::command(
        Opcode::new(0, 4, 101, 0),
        2,
        &[int(0), int(0)],
    ));
    code.extend(asm::line(81));
    let mut e = engine(&code);
    e.machine.profile = reallive::engine::Profile::Max;
    e.machine.halt_on_error = true;
    e.tick(0);
    assert_eq!(e.machine.line, 81);
    assert_eq!(e.machine.memory.local.ints[0][0], 77);
    let mut m = max_menu_machine();
    command(&mut m, 0, 4, 100, &[0]);
    m.reset_for_load();
    assert!(!m.interrupt_suspended);
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
}

#[test]
fn mmx_dialog_allows_preview_cancel_and_commit() {
    use reallive::input::{InputEvent, Key};
    let mut m = max_menu_machine();
    for cancel in [true, false] {
        command(&mut m, 1, 4, 1260, &[]);
        let (_, mut dialog) = m.long_ops.pop().unwrap();
        m.sys.input.events.push(InputEvent::KeyDown(Key::Right));
        assert!(!dialog.step(&mut m).unwrap());
        assert!(!m.sys.settings.mmx);
        if cancel {
            m.sys.input.events.push(InputEvent::KeyDown(Key::Escape));
        } else {
            m.sys.input.events.push(InputEvent::KeyDown(Key::Down));
            m.sys.input.events.push(InputEvent::KeyDown(Key::Enter));
        }
        assert!(dialog.step(&mut m).unwrap());
        assert_eq!(m.sys.settings.mmx, cancel);
        assert!(m.sys.gfx.mmx && !m.sys.in_menu);
    }
}

#[test]
fn max_button_decisions_stay_in_their_group_until_init() {
    let mut m = max_menu_machine();
    let button = ObjectRef::fg(1);
    coloured_object(&mut m, button);
    let b = &mut m.sys.gfx.object_mut(button).unwrap().params.button;
    b.is_button = 1;
    b.number = 17;
    b.group = 2;
    m.sys.input.mouse = (0, 0);
    command(&mut m, 0, 2, 122, &[2]);
    let poll = |m: &mut Machine, event| {
        m.sys.input.events.push(event);
        let mut p = m.sys.polled_buttons.take().unwrap();
        p.update(&mut m.sys);
        m.sys.polled_buttons = Some(p);
    };
    poll(&mut m, InputEvent::Press(Button::Right));
    for (op, want) in [(31, -1), (33, -1), (35, 17), (32, -2), (36, -2)] {
        command(&mut m, 0, 2, op, &[]);
        assert_eq!(m.store, want, "{op}");
    }
    poll(&mut m, InputEvent::Release(Button::Right));
    for (op, want) in [(32, -2), (36, 17), (36, 17)] {
        command(&mut m, 0, 2, op, &[]);
        assert_eq!(m.store, want);
    }
    command(&mut m, 0, 2, 23, &[]);
    command(&mut m, 0, 2, 20, &[0]);
    assert_eq!(m.sys.gfx.object(button).unwrap().params.button.state, 2);
    command(&mut m, 0, 2, 122, &[2]);
    command(&mut m, 0, 2, 36, &[]);
    assert_eq!(m.store, 17);
    command(&mut m, 0, 2, 20, &[2]);
    assert_eq!(m.sys.gfx.object(button).unwrap().params.button.state, 0);
    command(&mut m, 0, 2, 36, &[]);
    assert_eq!(m.store, -2);
    command(&mut m, 0, 2, 22, &[2]);
    poll(&mut m, InputEvent::Press(Button::Right));
    command(&mut m, 0, 2, 32, &[]);
    assert_eq!(m.store, -1);
    command(&mut m, 0, 2, 21, &[]);
    command(&mut m, 0, 2, 32, &[]);
    assert_eq!(m.store, -2);
}

#[test]
fn max_selection_press_release_and_manual_reset() {
    let mut m = max_menu_machine();
    let r = ObjectRef::fg(2);
    coloured_object(&mut m, r);
    let b = &mut m.sys.gfx.object_mut(r).unwrap().params.button;
    b.is_button = 1;
    b.number = 42;
    m.sys.input.mouse = (1, 0);
    command(&mut m, 0, 2, 4, &[0]);
    let (_, mut selection) = m.long_ops.pop().unwrap();
    m.sys.input.events.push(InputEvent::Release(Button::Left));
    assert!(!selection.step(&mut m).unwrap());
    m.sys.input.events.extend([
        InputEvent::Press(Button::Left),
        InputEvent::Release(Button::Left),
    ]);
    assert!(selection.step(&mut m).unwrap());
    assert_eq!(m.store, 42);
    assert_eq!(m.sys.gfx.object(r).unwrap().params.button.state, 2);
    command(&mut m, 0, 2, 20, &[]);
    assert_eq!(m.sys.gfx.object(r).unwrap().params.button.state, 0);
}

#[test]
fn max_keep_restores_the_saved_bank_and_stack_and_composes_from_kept_pixels() {
    let mut m = max_menu_machine();
    let original = [93, 42, 51, 255];
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].copy_from_slice(&original);
    command(&mut m, 1, 33, 10, &[]);
    let kept = m.sys.gfx.stack.len();
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].fill(0);
    m.sys.gfx.stack.push("extra".into());
    let mut img = Image::new(1, 1);
    img.surface.rgba = vec![9, 17, 31, 255];
    m.sys.gfx.images.insert("piece".into(), Rc::new(img));
    let piece = Expr::Special {
        tag: 3,
        pieces: vec![
            Expr::Str(b"piece".to_vec()),
            Expr::Int(0),
            Expr::Int(0),
            Expr::Int(0),
            Expr::Int(0),
            Expr::Int(2),
            Expr::Int(0),
        ],
    };
    named_command(&mut m, 33, 88, vec![Expr::Int(0), Expr::Int(40), piece]);
    let (_, mut wipe) = m.long_ops.pop().unwrap();
    assert!(!wipe.step(&mut m).unwrap());
    m.sys.clock.advance(40);
    assert!(wipe.step(&mut m).unwrap());
    let composed = m.sys.gfx.dc(0).unwrap();
    assert_eq!(composed.pixel(0, 0), original);
    assert_eq!(composed.pixel(2, 0), [9, 17, 31, 255]);
    m.mark_savepoint();
    save::save_slot(&mut m, 1).unwrap();
    command(&mut m, 1, 30, 0, &[]);
    save::load_slot(&mut m, 1).unwrap();
    command(&mut m, 1, 33, 11, &[0]);
    for i in [0, 1] {
        let bank = m.sys.gfx.dc(i).unwrap();
        assert_eq!(bank.pixel(0, 0), original);
        assert_eq!(bank.pixel(2, 0)[0], 0);
    }
    assert_eq!(m.sys.gfx.stack.len(), kept);
    command(&mut m, 1, 30, 0, &[]);
    m.sys.gfx.dc_mut(0).unwrap().rgba[0] = 123;
    command(&mut m, 1, 33, 11, &[0]);
    assert_eq!(m.sys.gfx.dc(0).unwrap().pixel(0, 0)[0], 123);
}

#[test]
fn max_waip_captures_at_the_next_wipe_and_display_modes_use_physical_bounds() {
    let mut m = max_menu_machine();
    m.sys.display_size = Some((960, 720));
    for (mode, want) in [(0, 0), (1, 1), (2, 1), (3, 1), (4, 1), (5, 0)] {
        command(&mut m, 1, 4, 2700, &[mode]);
        assert_eq!(m.store, want, "mode {mode}");
    }
    m.sys.display_size = Some((1280, 959));
    assert_eq!(m.sys.window_mode(5), 4);
    m.sys.display_size = Some((1280, 960));
    command(&mut m, 1, 4, 2700, &[5]);
    assert_eq!(m.store, 1);
    m.sys.text.states[0].visible = true;
    command(&mut m, 1, 30, 40, &[]);
    assert!(m.sys.text.states[0].visible);
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].copy_from_slice(&[5, 4, 3, 255]);
    let displayed = screen::compose_scene(&mut m.sys).pixel(0, 0);
    assert_ne!(displayed, [5, 4, 3, 255]);
    assert_ne!(displayed[0], 0);
    command(&mut m, 1, 33, 72, &[1, 0, 1, 1, 4, 4, 1, 1]);
    assert!(!m.sys.text.states[0].visible);
    assert_eq!(m.sys.gfx.dc(0).unwrap().pixel(0, 0), displayed);
    m.sys.text.states[0].visible = true;
    m.sys.grp_closes_windows = false;
    command(&mut m, 1, 33, 72, &[1, 0]);
    assert!(m.sys.text.states[0].visible);
}

#[test]
fn max_keep_rect_copies_only_the_explicit_source_pixel_to_its_destination() {
    let mut m = max_menu_machine();
    let red = [220, 15, 15, 255];
    let blue = [10, 10, 210, 255];
    m.sys.gfx.dc_mut(0).unwrap().rgba[..4].copy_from_slice(&red);
    command(&mut m, 1, 33, 10, &[]);
    let frame = m.sys.gfx.dc_mut(0).unwrap();
    frame.fill(frame.rect(), blue, 255);
    command(&mut m, 1, 33, 78, &[0, 0, 0, 0, 0, 9, 7, 255]);
    let result = m.sys.gfx.dc(0).unwrap();
    assert_eq!(result.pixel(9, 7), red);
    assert_eq!(result.pixel(0, 0), blue);
    assert_eq!(result.pixel(10, 7), blue);
}

#[test]
fn max_haikei_skip_stays_finished_and_does_not_block_on_a_loop() {
    use reallive::hik::{Animation, Frame, HikRenderer, HikScript, Layer};
    let frame = |red| {
        let mut image = Image::new(1, 1);
        image.surface.rgba = vec![red, 0, 0, 255];
        Frame {
            length_ms: 25,
            opacity: 255,
            pattern: 0,
            image: Rc::new(image),
        }
    };
    let first = Animation {
        multiframe: true,
        next_mode: 2,
        frames: vec![frame(21), frame(92)],
        total_ms: 50,
        ..Default::default()
    };
    let repeating = Animation {
        next_mode: 0,
        ..first.clone()
    };
    let script = HikScript {
        layers: vec![Layer {
            animations: vec![first, repeating],
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut m = max_menu_machine();
    m.sys.gfx.hik = Some(HikRenderer::new("test", Rc::new(script), 0));
    m.sys.fast_forward = true;
    command(&mut m, 1, 40, 1001, &[]);
    let (_, mut wait) = m.long_ops.pop().unwrap();
    assert!(wait.step(&mut m).unwrap());
    m.sys.fast_forward = false;
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 0);
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0)[0], 92);
    command(&mut m, 1, 40, 1000, &[]);
    command(&mut m, 1, 40, 1002, &[]);
    assert_eq!(m.store, 0);
    assert_eq!(screen::compose_scene(&mut m.sys).pixel(0, 0)[0], 21);
}

#[test]
fn max_unread_preference_respects_the_project_and_keeps_real_read_history() {
    for (mode, pref, allowed) in [(0, 0, true), (1, 1, false), (2, 0, false), (2, 1, true)] {
        let mut m = engine(b"@\x01\x00@\x01\x00").machine;
        m.profile = reallive::engine::Profile::Max;
        m.gameexe = Rc::new(reallive::Gameexe::parse(&format!(
            "#READJUMP_SYSTEM_USE={mode}\n"
        )));
        m.sys.gameexe = m.gameexe.clone();
        command(&mut m, 1, 4, 2060, &[pref]);
        command(&mut m, 1, 4, 333, &[]);
        m.step();
        assert!(!m.sys.text.kidoku_read());
        assert!(m.memory.has_been_read(1, 1));
        assert_eq!(m.sys.syscom.skip_mode, allowed);
        assert_eq!(m.sys.should_fast_forward(), allowed);
        command(&mut m, 1, 4, 746, &[]);
        assert_eq!(m.store, if allowed { 1 } else { 2 });
        command(&mut m, 1, 4, 2280, &[1]);
        m.step();
        assert!(m.sys.text.kidoku_read());
        assert!(m.sys.should_fast_forward());
        command(&mut m, 1, 4, 359, &[]);
        assert!(!m.sys.should_fast_forward());
    }
}

#[test]
fn max_wipe_needs_a_complete_click_and_both_gates() {
    use reallive::{effects::Transition, longop::TransitionOp, machine::LongOp};
    let mut m = max_menu_machine();
    let mut op = TransitionOp::new(
        &m,
        Transition {
            time: 1000,
            ..Default::default()
        },
        Surface::new(4, 4),
        Surface::new(4, 4),
    );
    let click = |m: &mut Machine, op: &mut TransitionOp| {
        m.sys.input.push(InputEvent::Press(Button::Left));
        assert!(!op.step(m).unwrap());
        assert!(m.sys.gfx.transition_frame.is_some());
        m.sys.input.end_frame();
        m.sys.input.push(InputEvent::Release(Button::Left));
        let done = op.step(m).unwrap();
        assert!(!m.sys.input.has_pending());
        done
    };
    assert!(!click(&mut m, &mut op));
    command(&mut m, 1, 4, 2056, &[1]);
    command(&mut m, 1, 4, 2503, &[]);
    assert!(!click(&mut m, &mut op));
    command(&mut m, 1, 4, 2403, &[]);
    command(&mut m, 1, 4, 359, &[]);
    assert!(!click(&mut m, &mut op));
    command(&mut m, 1, 4, 358, &[]);
    m.sys.input.push(InputEvent::Release(Button::Left));
    assert!(!op.step(&mut m).unwrap());
    assert!(click(&mut m, &mut op));
    assert!(m.sys.gfx.transition_frame.is_none());
    command(&mut m, 1, 4, 2051, &[1]);
    command(&mut m, 1, 4, 2502, &[]);
    assert!(!op.step(&mut m).unwrap());
    command(&mut m, 1, 4, 2402, &[]);
    assert!(op.step(&mut m).unwrap());
}

#[test]
fn max_hide_slides_fades_and_restores_the_actual_button_hit_target() {
    let mut e = engine(b"test");
    e.machine.halt();
    let m = &mut e.machine;
    m.profile = reallive::engine::Profile::Max;
    m.gameexe = Rc::new(reallive::Gameexe::parse(
        "#SYSBTN_HIDE_USE=2\n#SYSBTN.000.HIDE_PARAM=100,0,12,0\n#SYSBTN.001.HIDE_PARAM=0,0,0,0\n",
    ));
    m.sys.gameexe = m.gameexe.clone();
    let (w, h) = (m.sys.gfx.width, m.sys.gfx.height);
    m.sys.gfx.dc_mut(0).unwrap().fill(
        reallive::surface::Rect::new(0, 0, w, h),
        [200, 200, 200, 255],
        255,
    );
    command(m, 0, 3, 400, &[]);
    command(m, 1, 4, 2061, &[1]);
    let y = h - (h / 16).clamp(20, 42);
    let before = e.render().pixel(w - 2, h - 2)[0];
    e.tick(50);
    let mid = e.render();
    assert_eq!(mid.pixel(w - 2, y + 4)[0], 200);
    assert!((before + 1..200).contains(&mid.pixel(w - 2, h - 2)[0]));
    e.tick(50);
    assert_eq!(e.render().pixel(w - 2, h - 2)[0], 200);
    e.machine.sys.input.mouse = (w - 2, h - 2);
    e.input(InputEvent::Press(Button::Left));
    assert!(e.machine.sys.ui.requests.is_empty());
    e.input(InputEvent::Release(Button::Left));
    e.tick(50);
    assert!(e.render().pixel(w - 2, h - 2)[0] < 200);
    e.machine.sys.input.mouse = (0, 0);
    command(&mut e.machine, 1, 4, 2504, &[]);
    e.tick(50);
    assert_eq!(e.render().pixel(w - 2, y + 4)[0], before);
    command(&mut e.machine, 0, 3, 405, &[1]);
    command(&mut e.machine, 0, 3, 408, &[]);
    command(&mut e.machine, 1, 4, 2404, &[]);
    e.tick(1);
    assert_eq!(e.render().pixel(w - 2, h - 2)[0], 200);
    e.machine.sys.input.mouse = (w - 2, h - 2);
    e.tick(1);
    e.input(InputEvent::Press(Button::Left));
    assert_eq!(e.machine.sys.ui.requests.len(), 1);
}

#[test]
fn max_settings_round_trip_and_special_call_preserves_only_script_gates() {
    use reallive::{
        serial::{Reader, Writer},
        settings_io,
    };
    let mut m = max_menu_machine();
    for op in [2502, 2503, 2504] {
        command(&mut m, 1, 4, op, &[]);
    }
    assert!(modules::menu::invoke_cancel_call(&mut m).unwrap());
    assert!(m.sys.system_menu_animation);
    for key in [2403, 2404] {
        assert!(!m.sys.remembered.contains_key(&key));
    }
    for op in [2055, 2056, 2057, 2060, 2061] {
        command(&mut m, 1, 4, op, &[7]);
    }
    command(&mut m, 0, 4, 301, &[]);
    assert!(!m.sys.system_menu_animation);
    for key in [2403, 2404] {
        assert_eq!(m.sys.remembered.get(&key), Some(&0));
    }
    let mut w = Writer::new();
    settings_io::write(&mut w, &m.sys);
    let mut copy = max_menu_machine();
    settings_io::read(
        &mut Reader::new(&w.bytes[..w.bytes.len() - 5]),
        &mut copy.sys,
    )
    .unwrap();
    assert!(
        !copy.sys.settings.skip_unread
            && !copy.sys.settings.hide_system_buttons
            && !copy.sys.settings.click_skips_wipe
    );
    settings_io::read(&mut Reader::new(&w.bytes), &mut copy.sys).unwrap();
    for op in [2005, 2006, 2007, 2010, 2011] {
        command(&mut copy, 1, 4, op, &[]);
        assert_eq!(copy.store, 1);
    }
    for op in [2661, 2665, 2667, 2668, 2670, 2671] {
        copy.store = -1;
        command(&mut copy, 1, 4, op, &[]);
        assert_eq!(copy.store, 0);
    }
}

#[test]
fn select_0x10_is_not_the_decimal_cancelable_select() {
    use reallive::bytecode::{Element, Script, asm};
    let mut code = asm::command(Opcode::new(0, 2, 0x10, 0), 0, &[]);
    code.extend(asm::command(Opcode::new(1, 4, 332, 0), 0, &[]));
    let script = Script::parse(&code, &[], Nls::Sjis).unwrap();
    assert_eq!(script.elements.len(), 2);
    let Element::Command(c) = &script.elements[0] else {
        panic!()
    };
    assert!(matches!(c.kind, CommandKind::Plain));
    assert_eq!(reallive::opcodes::name(c.op), None);
    assert_eq!(
        reallive::opcodes::name(Opcode::new(0, 2, 10, 0)),
        Some("SELCANCEL")
    );
    for mut m in [machine(), max_menu_machine()] {
        m.halt_on_error = true;
        assert!(modules::dispatch(&mut m, c).is_err());
        assert!(m.sys.selection.is_none() && m.long_ops.is_empty());
    }
}

#[test]
fn max_misc_dialog_obeys_project_modes_and_reverts_previews() {
    use reallive::settings::syscom::MISCELLANEOUS_SETTINGS;
    for (read, hide) in [(1, 0), (2, 1), (0, 2)] {
        let mut m = max_menu_machine();
        m.gameexe = Rc::new(reallive::Gameexe::parse(&format!(
            "#READJUMP_SYSTEM_USE={read}\n#SYSBTN_HIDE_USE={hide}\n"
        )));
        m.sys.gameexe = m.gameexe.clone();
        modules::menu::invoke_syscom(&mut m, MISCELLANEOUS_SETTINGS, None).unwrap();
        let (_, mut dialog) = m.long_ops.pop().unwrap();
        assert!(!dialog.step(&mut m).unwrap());
        let rows = &m.sys.ui.overlay.as_ref().unwrap().rows;
        assert_eq!(rows.iter().any(|r| r.text.contains("未読")), read == 2);
        assert_eq!(
            rows.iter().any(|r| r.text.contains("システムボタン")),
            hide == 1
        );
        let pos = rows
            .iter()
            .position(|r| r.text.contains("マウスクリック"))
            .unwrap();
        for _ in 0..pos {
            m.sys.input.push(InputEvent::KeyDown(Key::Down));
        }
        m.sys.input.push(InputEvent::KeyDown(Key::Right));
        assert!(!dialog.step(&mut m).unwrap());
        assert!(m.sys.settings.click_skips_wipe);
        m.sys.input.push(InputEvent::KeyDown(Key::Escape));
        assert!(dialog.step(&mut m).unwrap());
        assert!(!m.sys.settings.click_skips_wipe);
    }
}

#[test]
fn max_wheel_advances_only_when_enabled_and_voice_tail_is_not_restarted() {
    use reallive::{
        machine::LongOp,
        textout::{PauseKind, PauseOp},
    };
    let (mut m, file) = audio_machine();
    let voice = file.with_file_name("z000000042.wav");
    std::fs::rename(&file, &voice).unwrap();
    m.profile = reallive::engine::Profile::Max;
    command(&mut m, 1, 23, 0, &[42]);
    let advance = |m: &mut Machine, event| {
        let mut wait = PauseOp::new(m, PauseKind::Pause);
        m.sys.input.push(event);
        wait.step(m).unwrap()
    };
    let wheel = InputEvent::Press(Button::WheelDown);
    assert!(!advance(&mut m, wheel.clone()));
    assert!(m.sys.sound.koe_playing(999));
    command(&mut m, 1, 4, 2055, &[1]);
    assert!(advance(&mut m, wheel));
    assert!(m.sys.sound.koe_playing(99));
    m.sys.clock.advance(40);
    assert!(advance(&mut m, InputEvent::KeyDown(Key::Enter)));
    assert!(!m.sys.sound.koe_playing(100));
    command(&mut m, 1, 4, 2057, &[1]);
    command(&mut m, 1, 23, 0, &[42]);
    assert!(advance(&mut m, InputEvent::Press(Button::Left)));
    assert!(m.sys.sound.koe_playing(1039));
    m.sys.input.push(InputEvent::KeyDown(Key::Ctrl));
    assert!(PauseOp::new(&m, PauseKind::Pause).step(&mut m).unwrap());
    assert!(m.sys.sound.koe_playing(139));
    assert!(!m.sys.sound.koe_playing(140));
    std::fs::remove_file(&voice).unwrap();
    std::fs::remove_dir(voice.parent().unwrap()).unwrap();
}

#[test]
fn unknown_system_holes_fault_before_setting_a_flag_or_changing_the_store() {
    use reallive::{bytecode::asm, engine::Profile, expr::encode::int};
    for profile in [Profile::Classic, Profile::Max] {
        for (op, args) in [(2008, vec![]), (2058, vec![int(1)]), (2058, vec![])] {
            let mut code = asm::command(Opcode::new(1, 4, op, 0), args.len() as u16, &args);
            code.extend(asm::line(21));
            let mut e = engine(&code);
            let m = &mut e.machine;
            m.profile = profile;
            m.store = 99;
            m.halt_on_error = true;
            m.run();
            assert!(m.halted);
            assert_eq!(m.frame().ip, 0);
            assert_eq!(m.store, 99);
            assert!(m.sys.misc_flags.is_empty());
            assert!(m.diagnostics.errors[0].contains("unknown system command"));
        }
    }
}

#[test]
fn system_dialog_previews_the_script_flags_and_can_cancel_them_together() {
    for profile in [
        reallive::engine::Profile::Classic,
        reallive::engine::Profile::Max,
    ] {
        let mut e = engine(b"test");
        e.machine.profile = profile;
        for (op, value) in [(2050, 0), (2052, 0), (2054, 0), (2059, 5)] {
            command(&mut e.machine, 1, 4, op, &[value]);
        }
        modules::menu::invoke_syscom(&mut e.machine, syscom::MISCELLANEOUS_SETTINGS, None).unwrap();
        e.tick(1);
        let press = |e: &mut Engine, key| {
            e.input(InputEvent::KeyDown(key));
            e.tick(1);
            e.input(InputEvent::KeyUp(key));
        };
        for _ in 0..6 {
            press(&mut e, Key::Down);
        }
        for op in [2000, 2002, 2004, 2009] {
            press(&mut e, Key::Right);
            command(&mut e.machine, 1, 4, op, &[]);
            assert_eq!(e.machine.store, if op == 2009 { 6 } else { 1 });
            if op != 2009 {
                press(&mut e, Key::Down);
            }
        }
        let overlay = e.machine.sys.ui.overlay.as_ref().unwrap();
        assert!(
            overlay.rows[overlay.selected]
                .text
                .contains("48000 Hz / 8 bit")
        );
        press(&mut e, Key::Escape);
        assert!(e.machine.sys.ui.overlay.is_none());
        for op in [2000, 2002, 2004, 2009] {
            command(&mut e.machine, 1, 4, op, &[]);
            assert_eq!(e.machine.store, if op == 2009 { 5 } else { 0 });
        }
    }
}

#[test]
fn wait_yields_only_a_real_time_host_and_rate_rejects_invalid_modes() {
    use reallive::{Gameexe, clock::Clock, settings::Settings};
    use std::time::Duration;
    let mut e = engine(b"test");
    command(&mut e.machine, 1, 4, 2052, &[1]);
    command(&mut e.machine, 1, 4, 2002, &[]);
    assert_eq!(e.machine.store, 1);
    assert_eq!(e.host_frame_wait(), Duration::ZERO);
    e.machine.sys.clock = Clock::default();
    assert_eq!(e.host_frame_wait(), Duration::from_millis(5));
    e.machine.profile = reallive::engine::Profile::Max;
    assert_eq!(e.host_frame_wait(), Duration::from_millis(1));
    command(&mut e.machine, 1, 4, 2052, &[0]);
    assert_eq!(e.host_frame_wait(), Duration::ZERO);
    let m = &mut e.machine;
    m.sys.settings = Settings::from_gameexe(&Gameexe::parse("#SOUND_DEFAULT=003\n"));
    m.sys.defaults = m.sys.settings.clone();
    command(m, 1, 4, 2009, &[]);
    assert_eq!(m.store, 3);
    for mode in 0..=7 {
        command(m, 1, 4, 2059, &[mode]);
        for bad in [-1, 8, 999] {
            command(m, 1, 4, 2059, &[bad]);
            command(m, 1, 4, 2009, &[]);
            assert_eq!(m.store, mode);
        }
    }
    command(m, 1, 4, 2666, &[]);
    assert_eq!(m.store, 3);
}

fn pointer_engine(image: Image) -> Engine {
    let mut e = engine(b"test");
    let s = &mut e.machine.sys;
    s.gameexe = Rc::new(reallive::Gameexe::parse(
        "#MOUSE_CURSOR.000.NAME=\"pointer\"\n#MOUSE_CURSOR.000.CONT=2\n#MOUSE_CURSOR.000.SPEED=200\n",
    ));
    s.gfx.images.insert("pointer".into(), Rc::new(image));
    s.gfx.draw_mode = reallive::graphics::DrawMode::Manual;
    s.input.mouse = (50, 50);
    e
}

#[test]
fn cursor_hotspot_mask_and_luma_follow_manual_frames_without_trails() {
    let mut img = Image::new(72, 80);
    let mut set = |x: usize, y: usize, p: [u8; 4]| {
        let i = (y * 72 + x) * 4;
        img.surface.rgba[i..i + 4].copy_from_slice(&p);
    };
    set(0, 0, [0, 0, 255, 255]);
    set(10, 51, [85, 85, 85, 255]);
    set(8, 8, [255, 0, 0, 255]);
    set(9, 8, [0, 255, 0, 127]);
    set(10, 8, [0, 0, 255, 255]);
    set(11, 8, [127, 127, 127, 255]);
    set(40, 8, [0, 255, 0, 255]);
    let mut e = pointer_engine(img);
    let f = e.render();
    assert!(!e.cursor_visible());
    assert_eq!(f.pixel(48, 47), [255, 0, 0, 255]);
    assert_eq!(f.pixel(49, 47), [0, 0, 0, 255]);
    assert_eq!(f.pixel(50, 47), [0, 0, 0, 255]);
    command(&mut e.machine, 1, 4, 2050, &[1]);
    let f = e.render();
    assert_eq!(f.pixel(48, 47), [0, 0, 0, 255]);
    assert_eq!(f.pixel(51, 47), [255; 4]);
    e.machine.sys.clock.advance(100);
    e.machine.sys.input.mouse = (12, 14);
    let f = e.render();
    assert_eq!(f.pixel(10, 11), [255; 4]);
    assert_eq!(f.pixel(51, 47), [0, 0, 0, 255]);
    command(&mut e.machine, 1, 4, 205, &[]);
    assert_eq!(e.render().pixel(10, 11), [0, 0, 0, 255]);
    assert!(!e.cursor_visible());
    command(&mut e.machine, 1, 4, 204, &[]);
    command(&mut e.machine, 1, 4, 207, &[-1]);
    e.render();
    assert!(e.cursor_visible());
}

#[test]
#[ignore = "requires REALLIVE_SDK_MCUR00 pointing at the SDK's _mcur00.g00"]
fn sdk_cursor_has_distinct_colour_mono_and_animation_frames() {
    let path = std::env::var_os("REALLIVE_SDK_MCUR00").expect("SDK cursor path");
    let img = reallive::image::decode(&std::fs::read(path).unwrap()).unwrap();
    let mut e = pointer_engine(img);
    let colour = e.render();
    assert!(!e.cursor_visible());
    command(&mut e.machine, 1, 4, 2050, &[1]);
    let mono = e.render();
    assert!(colour.rgba != mono.rgba);
    let white = mono
        .rgba
        .chunks_exact(4)
        .filter(|p| p[..3] == [255; 3])
        .count();
    assert!(white > 0 && white <= 1024);
    assert!(
        mono.rgba
            .chunks_exact(4)
            .all(|p| p[..3] == [0; 3] || p[..3] == [255; 3])
    );
    command(&mut e.machine, 1, 4, 2050, &[0]);
    e.machine.sys.clock.advance(100);
    let second = e.render();
    assert!(colour.rgba != second.rgba);
    e.machine.sys.clock.advance(100);
    assert!(colour.rgba == e.render().rgba);
}
