//! Max 20111129 special calls (475290, 4770E0). A script menu runs
//! against a temporary copy of local flags. CCOM exposes the suspended
//! caller, the savepoint and the previous selection as distinct targets.

use anyhow::{Result, bail, ensure};

use crate::bytecode::Command;
use crate::machine::{Frame, FrameKind, IntTarget, Machine};
use crate::memory::{IntRef, LocalMemory};
use crate::settings::syscom;

// 475290 resets the five gates without resetting the user's preferences.
const MENU_GATES: [u16; 4] = [2400, 2401, 2403, 2404];

pub(crate) struct Suspended {
    depth: usize,
    standalone: bool,
    presentation: Option<Box<Presentation>>,
    windows: Option<Windows>,
    interrupt: Option<(i32, i32)>,
    interrupt_suspended: bool,
    in_menu: bool,
    mmx: bool,
    ctrl_skip: bool,
    animation: bool,
    menu_gates: [Option<i32>; 4],
    wipe_closes: bool,
    grp_closes: bool,
    cg_enabled: bool,
    default_grp: String,
    default_bgr: String,
    debug: crate::system::DebugControls,
    local: LocalMemory,
    previous_skip: bool,
    jump_enabled: bool,
    ctrl_enabled: bool,
    replay: ((i32, i32), u8),
    file_mode: u8,
    requested_skip: Option<bool>,
    availability: Availability,
    backlog: bool,
    erase: bool,
}

/// The *_CHECK commands inspect what was available before the callback,
/// independently of what is currently being displayed by the menu.
#[derive(Clone, Copy)]
struct Availability {
    skip: i32,
    erase: i32,
    backlog: bool,
}

impl Availability {
    fn capture(sys: &crate::system::System) -> Self {
        let state = |index, ready: bool| match sys.syscom.state(index) {
            1 if !ready => 2,
            value => value,
        };
        let text = &sys.text;
        let visible = text
            .states
            .iter()
            .enumerate()
            .any(|(i, w)| w.visible && !text.display_off[i]);
        Self {
            skip: state(syscom::SET_SKIP_MODE, sys.can_read_jump()),
            erase: state(syscom::SHOW_BACKGROUND, visible && !text.hidden_temporarily),
            backlog: !text.backlog.is_empty()
                && text.windows.get(text.active).is_none_or(|w| w.msgbk_use),
        }
    }
}

pub(crate) fn menu_state(m: &Machine, index: i32) -> i32 {
    let configured = m.sys.syscom.state(index);
    if configured == 0 || m.profile != crate::engine::Profile::Max {
        return configured;
    }
    let state = m
        .special
        .as_ref()
        .map_or_else(|| Availability::capture(&m.sys), |call| call.availability);
    match index {
        syscom::SET_SKIP_MODE => state.skip,
        syscom::SHOW_BACKGROUND => state.erase,
        _ => configured,
    }
}

pub(crate) fn can_open_backlog(m: &Machine) -> bool {
    m.special.as_ref().map_or_else(
        || Availability::capture(&m.sys).backlog,
        |call| call.availability.backlog,
    )
}

/// The SDK describes two lifetimes. A special call saves local flags
/// and window state until return. CALL_PUSH separately suspends graphics
/// and counters until CALL_POP. Neither owns global flags, settings or audio.
struct Presentation {
    gfx: crate::graphics::Graphics,
    timers: crate::clock::Timers,
    frames: crate::clock::FrameCounters,
    paused: u64,
}

struct Windows {
    text: crate::text::TextSystem,
    selection: Option<crate::select::Selection>,
    buttons: Option<crate::select::PolledButtons>,
    groups: [Option<crate::select::PolledButtons>; 10],
    area: crate::cursor_area::Area,
    owner_start: Option<u64>,
    owner_count: u32,
    at: u64,
}

impl Windows {
    fn take(sys: &mut crate::system::System) -> Self {
        let mut fresh = crate::text::TextSystem::new(&sys.gameexe);
        std::mem::swap(&mut fresh.log, &mut sys.text.log);
        Self {
            at: sys.now(),
            text: std::mem::replace(&mut sys.text, fresh),
            selection: sys.selection.take(),
            buttons: sys.polled_buttons.take(),
            groups: std::mem::take(&mut sys.button_groups),
            area: std::mem::take(&mut sys.ui.area),
            owner_start: sys.owner_text_start.take(),
            owner_count: std::mem::take(&mut sys.owner_text_count),
        }
    }

    fn restore(mut self, sys: &mut crate::system::System) {
        let elapsed = sys.now().saturating_sub(self.at);
        for state in &mut self.text.states {
            if let Some((start, _)) = &mut state.animation {
                *start = start.saturating_add(elapsed);
            }
        }
        self.text.waiting_since = self.text.waiting_since.map(|t| t.saturating_add(elapsed));
        self.text.log = std::mem::take(&mut sys.text.log);
        sys.text = self.text;
        sys.selection = self.selection;
        sys.polled_buttons = self.buttons;
        sys.button_groups = self.groups;
        sys.ui.area = self.area;
        sys.owner_text_start = self.owner_start.map(|t| t.saturating_add(elapsed));
        sys.owner_text_count = self.owner_count;
    }
}

fn suspend(m: &mut Machine, standalone: bool) {
    let sys = &mut m.sys;
    let availability = Availability::capture(sys);
    let debug = std::mem::replace(
        &mut sys.debug_controls,
        crate::system::DebugControls {
            rewrite: true,
            ..Default::default()
        },
    );
    m.special = Some(Suspended {
        depth: m.stack.len(),
        standalone,
        presentation: None,
        windows: Some(Windows::take(sys)),
        local: m.memory.local.clone(),
        previous_skip: std::mem::take(&mut sys.syscom.skip_mode),
        jump_enabled: std::mem::replace(&mut sys.jump_enabled, true),
        ctrl_enabled: std::mem::replace(&mut sys.ctrl_enabled, true),
        ctrl_skip: std::mem::replace(&mut sys.ctrl_key_skip, true),
        animation: std::mem::replace(&mut sys.system_menu_animation, true),
        menu_gates: MENU_GATES.map(|key| sys.remembered.remove(&key)),
        wipe_closes: std::mem::replace(&mut sys.wipe_closes_windows, true),
        grp_closes: std::mem::replace(&mut sys.grp_closes_windows, true),
        cg_enabled: std::mem::replace(&mut sys.cg_table_enabled, true),
        default_grp: std::mem::take(&mut sys.default_grp),
        default_bgr: std::mem::take(&mut sys.default_bgr),
        mmx: std::mem::replace(&mut sys.gfx.mmx, true),
        debug,
        interrupt: m.interrupt.take(),
        interrupt_suspended: std::mem::replace(&mut m.interrupt_suspended, true),
        in_menu: std::mem::replace(&mut sys.in_menu, true),
        replay: (sys.last_koe, sys.replay_mode),
        file_mode: std::mem::replace(
            &mut sys.sound.koe_file_mode,
            m.gameexe.int_or("KOEFILE_MOD", 2) as u8,
        ),
        requested_skip: None,
        availability,
        backlog: false,
        erase: false,
    });
}

pub(crate) fn enter(m: &mut Machine, scene: i32, entry: i32) -> Result<()> {
    let scenario = m.archive.scenario(scene)?;
    let ip = scenario.entrypoint(entry).unwrap_or(0);
    if m.profile == crate::engine::Profile::Max {
        ensure!(m.special.is_none(), "reallive: nested special call");
        suspend(m, false);
    }
    m.stack.push(Frame::new(scenario, ip, FrameKind::Farcall));
    m.sys.in_menu = true;
    Ok(())
}

fn window_time(text: &crate::text::TextSystem, opening: bool) -> i32 {
    text.windows
        .iter()
        .zip(&text.states)
        .filter(|(_, state)| state.visible)
        .map(|(cfg, _)| {
            if opening {
                cfg.open_anm_time
            } else {
                cfg.close_anm_time
            }
        })
        .max()
        .unwrap_or(0)
        .max(0)
}

pub(crate) fn push(m: &mut Machine, command: &Command) -> Result<()> {
    ensure!(
        m.special.as_ref().is_none_or(|s| s.presentation.is_none()),
        "reallive: CALL_PUSH buffer occupied"
    );
    let animate = m.int_param(command, 0)? != 0 && !m.sys.skip_animations();
    if m.special.is_none() {
        suspend(m, true);
    }
    let call = m.special.as_mut().unwrap();
    let sys = &mut m.sys;
    let windows = call.windows.get_or_insert_with(|| Windows::take(sys));
    let time = if animate {
        window_time(&windows.text, false)
    } else {
        0
    };
    let before = (time > 0).then(|| {
        std::mem::swap(&mut sys.text, &mut windows.text);
        std::mem::swap(&mut sys.selection, &mut windows.selection);
        let frame = crate::screen::compose_scene(sys);
        std::mem::swap(&mut sys.selection, &mut windows.selection);
        std::mem::swap(&mut sys.text, &mut windows.text);
        frame
    });
    let frame = std::rc::Rc::new(crate::screen::compose_layers(sys, false));
    // The first write to either bank detaches its copy. Fonts, image
    // cache and savepoint belong to the session and remain accessible.
    let mut menu = crate::graphics::Graphics::new(&m.gameexe, crate::font::FontSet::empty());
    menu.dcs[0] = Some(frame.clone());
    menu.dcs[1] = Some(frame.clone());
    menu.tone_curves = sys.gfx.tone_curves.clone();
    swap_shared(&mut menu, &mut sys.gfx);
    call.presentation = Some(Box::new(Presentation {
        paused: sys.now(),
        gfx: std::mem::replace(&mut sys.gfx, menu),
        timers: std::mem::take(&mut sys.timers),
        frames: std::mem::take(&mut sys.frames),
    }));
    m.interrupt_suspended = true;
    if let Some(before) = before {
        let op = crate::longop::TransitionOp {
            transition: crate::effects::Transition {
                time,
                ..crate::effects::Transition::instant()
            },
            before: std::rc::Rc::new(before),
            after: frame,
            pressed: false,
            start: sys.now(),
        };
        m.push_long_op(Box::new(op));
    }
    Ok(())
}

fn swap_shared(a: &mut crate::graphics::Graphics, b: &mut crate::graphics::Graphics) {
    std::mem::swap(&mut a.fonts, &mut b.fonts);
    std::mem::swap(&mut a.images, &mut b.images);
    std::mem::swap(&mut a.loaded_images, &mut b.loaded_images);
    std::mem::swap(&mut a.snapshot, &mut b.snapshot);
}

fn restore_presentation(call: &mut Suspended, sys: &mut crate::system::System) {
    if let Some(saved) = call.presentation.take() {
        let mut saved = *saved;
        let elapsed = sys.now().saturating_sub(saved.paused);
        saved.gfx.resume_after(elapsed);
        saved.frames.resume_after(elapsed);
        saved.timers.resume_after(elapsed);
        swap_shared(&mut saved.gfx, &mut sys.gfx);
        sys.gfx = saved.gfx;
        sys.timers = saved.timers;
        sys.frames = saved.frames;
    }
    if let Some(windows) = call.windows.take() {
        windows.restore(sys);
    }
}

pub(crate) fn pop(m: &mut Machine, command: &Command) -> Result<()> {
    ensure!(
        m.special.as_ref().is_some_and(|s| s.presentation.is_some()),
        "reallive: CALL_POP without CALL_PUSH"
    );
    let animate = m.int_param(command, 0)? != 0;
    let sel = m.int_param(command, 1)?;
    let wipe = crate::effects::Transition::from_sel(&super::grp::sel_values(m, sel, false));
    let show = !m.sys.skip_animations() && !m.sys.should_fast_forward();
    let wipe_time = if show && wipe.style != 1 {
        wipe.time.max(0) as u64
    } else {
        0
    };
    let before = (wipe_time > 0).then(|| crate::screen::compose_scene(&mut m.sys));
    let call = m.special.as_mut().unwrap();
    restore_presentation(call, &mut m.sys);
    if call.standalone {
        finish(m)?;
    }
    let time = if animate && show {
        window_time(&m.sys.text, true)
    } else {
        0
    };
    if before.is_some() || time > 0 {
        let scene = std::rc::Rc::new(crate::screen::compose_layers(&mut m.sys, time == 0));
        let start = m.sys.now();
        // Long operations are LIFO. Restore the scene first, then fade
        // the message windows in over the restored scene.
        if time > 0 {
            let after = std::rc::Rc::new(crate::screen::compose_scene(&mut m.sys));
            m.push_long_op(Box::new(crate::longop::TransitionOp {
                transition: crate::effects::Transition {
                    time,
                    ..crate::effects::Transition::instant()
                },
                before: scene.clone(),
                after,
                start: start.saturating_add(wipe_time),
                pressed: false,
            }));
        }
        if let Some(before) = before {
            m.push_long_op(Box::new(crate::longop::TransitionOp {
                transition: wipe,
                before: std::rc::Rc::new(before),
                after: scene,
                pressed: false,
                start,
            }));
        }
    }
    Ok(())
}

pub(crate) fn after_pop(m: &mut Machine) -> Result<()> {
    if m.special
        .as_ref()
        .is_some_and(|call| !call.standalone && call.depth == m.stack.len())
    {
        finish(m)?;
    }
    Ok(())
}

// Loading a slot can discard an active callback. Unwind its transient
// gates without applying pending menu requests to the incoming scene.
pub(crate) fn discard(m: &mut Machine) {
    if let Some(call) = m.special.take() {
        restore_caller(m, call);
    }
}

fn restore_caller(m: &mut Machine, mut call: Suspended) {
    restore_presentation(&mut call, &mut m.sys);
    m.memory.local = call.local;
    m.interrupt = call.interrupt;
    m.interrupt_suspended = call.interrupt_suspended;
    m.sys.debug_controls = call.debug;
    m.sys.ctrl_key_skip = call.ctrl_skip;
    m.sys.system_menu_animation = call.animation;
    for (key, value) in MENU_GATES.into_iter().zip(call.menu_gates) {
        m.sys.remembered.remove(&key);
        if let Some(value) = value {
            m.sys.remembered.insert(key, value);
        }
    }
    m.sys.wipe_closes_windows = call.wipe_closes;
    m.sys.grp_closes_windows = call.grp_closes;
    m.sys.cg_table_enabled = call.cg_enabled;
    m.sys.default_grp = call.default_grp;
    m.sys.default_bgr = call.default_bgr;
    m.sys.gfx.mmx = call.mmx;
    m.sys.gfx.dirty = true;
    (m.sys.last_koe, m.sys.replay_mode) = call.replay;
    m.sys.sound.koe_file_mode = call.file_mode;
    m.sys.jump_enabled = call.jump_enabled;
    m.sys.ctrl_enabled = call.ctrl_enabled;
    m.sys.in_menu = call.in_menu;
}

fn finish(m: &mut Machine) -> Result<()> {
    let call = m.special.take().unwrap();
    let (erase, backlog) = (call.erase, call.backlog);
    let skip = call.requested_skip.unwrap_or(call.previous_skip);
    restore_caller(m, call);
    if erase {
        super::msg::show_background(m)?;
    }
    if backlog {
        crate::backlog::open(&mut m.sys);
    }
    m.sys.syscom.skip_mode = skip;
    Ok(())
}

pub(crate) fn replay_source(m: &Machine) -> ((i32, i32), u8) {
    m.special
        .as_ref()
        .map_or((m.sys.last_koe, m.sys.replay_mode), |call| call.replay)
}

/// 511700 queues these effects until return. 1102 always reads the
/// pre-call flag, even after a start/stop request.
pub(crate) fn ready(m: &mut Machine, op: u16) {
    if op == 1102 {
        m.store = i32::from(m.special.as_ref().is_some_and(|call| call.previous_skip));
        return;
    }
    if let Some(call) = &mut m.special {
        match op {
            1000 if call.availability.erase == 1 => call.erase = true,
            1010 if call.availability.backlog => call.backlog = true,
            1100 | 1101 if call.availability.skip == 1 => call.requested_skip = Some(op == 1100),
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Bank {
    Integer(IntRef),
    String,
    Name,
}

/// 432E20 and 44C2A0 sort the endpoints and validate the whole range
/// before writing. Packed references copy fields, not adjacent bits.
pub(crate) fn copy_local(m: &mut Machine, c: &Command) -> Result<()> {
    let op = c.op.opcode;
    ensure!(
        (1..=2).contains(&c.params.len()),
        "reallive: invalid EXCOPY arity"
    );
    let last = c.params.len() - 1;
    if m.profile == crate::engine::Profile::Max {
        let expected = if op % 2 == 1 {
            last
        } else {
            2 * last + usize::from(c.params[0].value.is_string())
        };
        ensure!(
            usize::from(c.op.overload) == expected,
            "reallive: invalid EXCOPY overload"
        );
    }
    let (bank, a, b, capacity) = if op % 2 == 1 {
        let a = m.int_param(c, 0)?;
        let b = if last == 0 { a } else { m.int_param(c, last)? };
        (Bank::Name, a, b, m.memory.local.local_names.len())
    } else if c.params[0].value.is_string() {
        let a = m.str_target_param(c, 0)?;
        let b = if last == 0 {
            a
        } else {
            m.str_target_param(c, last)?
        };
        ensure!(
            a.bank == crate::expr::bank::STR_S && b.bank == a.bank,
            "reallive: EXCOPY expects strS"
        );
        (Bank::String, a.index, b.index, m.memory.local.str_s.len())
    } else {
        let IntTarget::Mem(a) = m.int_target_param(c, 0)? else {
            bail!("reallive: EXCOPY expects a local flag")
        };
        let IntTarget::Mem(b) = (if last == 0 {
            IntTarget::Mem(a)
        } else {
            m.int_target_param(c, last)?
        }) else {
            bail!("reallive: EXCOPY expects a local flag")
        };
        ensure!(
            a.bank < 6 && a.bank == b.bank && a.width == b.width,
            "reallive: EXCOPY requires the same local flag type"
        );
        (
            Bank::Integer(a),
            a.index,
            b.index,
            a.capacity(m.memory.local.ints[a.bank as usize].len()),
        )
    };
    let lo = a.min(b);
    let hi = a.max(b);
    ensure!(
        lo >= 0 && (hi as usize) < capacity,
        "reallive: EXCOPY range outside bank"
    );
    let src = &m.memory.local;
    let copy = |dst: &mut LocalMemory| -> Result<()> {
        let range = lo as usize..=hi as usize;
        match bank {
            Bank::Name => dst.local_names[range.clone()].clone_from_slice(&src.local_names[range]),
            Bank::String => dst.str_s[range.clone()].clone_from_slice(&src.str_s[range]),
            Bank::Integer(first) => {
                let bank = usize::from(first.bank);
                for index in lo..=hi {
                    let r = IntRef { index, ..first };
                    r.write(&mut dst.ints[bank], r.read(&src.ints[bank])?)?;
                }
            }
        }
        Ok(())
    };
    // Base: all three. NOW: suspended caller alone. SAVEPOINT: caller
    // and savepoint, leaving the earlier selection untouched.
    if op <= 2001 {
        if let Some(bytes) = &mut m.previous_selection {
            crate::save::edit_selection_memory(bytes, copy)?;
        }
    }
    if !matches!(op, 2002 | 2003) && !m.savepoint_stack.is_empty() {
        copy(&mut m.memory.savepoint)?;
    }
    if let Some(call) = &mut m.special {
        copy(&mut call.local)?;
    }
    Ok(())
}
