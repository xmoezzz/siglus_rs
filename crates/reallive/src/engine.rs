//! Frame-by-frame driver shared by the player and headless tools.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result};

use crate::archive::Archive;
use crate::gameexe::Gameexe;
use crate::input::{Button, InputEvent, Key};
use crate::machine::{Frame, FrameKind, Machine};
use crate::nls::Nls;
use crate::surface::Surface;
use crate::system::{System, SystemOptions};
use crate::ui::Request;

/// Seen.txt compiler version 10002 occurs in both player families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Classic,
    Max,
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub root: PathBuf,
    /// Text encoding; `None` uses the one RLdev recorded, else Shift-JIS.
    pub nls: Option<Nls>,
    pub virtual_clock: bool,
    pub audio: bool,
    pub persist: bool,
    pub save_dir: Option<PathBuf>,
    pub fonts: bool,
    /// Start here instead of `#SEEN_START`.
    pub start_scene: Option<i32>,
}

impl EngineOptions {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            nls: None,
            virtual_clock: false,
            audio: true,
            persist: true,
            save_dir: None,
            fonts: true,
            start_scene: None,
        }
    }

    /// Deterministic, silent and without side effects on disk.
    pub fn headless(root: impl Into<PathBuf>) -> Self {
        Self {
            virtual_clock: true,
            audio: false,
            persist: false,
            ..Self::new(root)
        }
    }
}

/// A file in `dir` by case-insensitive name.
fn find_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    let wanted = name.to_ascii_lowercase();
    game_fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase() == wanted)
        .map(|entry| entry.path())
}

/// `SEEN.TXT`: `#FOLDNAME.TXT` names its folder and file; the game root is
/// the usual fallback.
fn find_archive(root: &Path, gameexe: &Gameexe) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(entry) = gameexe.get("FOLDNAME.TXT") {
        let strs = entry.strs();
        let folder = strs.first().copied().unwrap_or("");
        let file = strs.get(1).copied().unwrap_or("SEEN.TXT");
        if let Some(dir) = find_case_insensitive(root, folder) {
            candidates.push((dir, file.to_owned()));
        }
        candidates.push((root.to_path_buf(), file.to_owned()));
    }
    candidates.push((root.to_path_buf(), "SEEN.TXT".to_owned()));
    candidates
        .into_iter()
        .find_map(|(dir, file)| find_case_insensitive(&dir, &file))
}

pub struct Engine {
    pub machine: Machine,
    /// The last frame shown (manual drawing mode repeats it).
    shown: Option<Surface>,
    pointer: crate::mouse_cursor::Pointer,
    /// Game files the script asked to open (`shell`, e.g. its manual);
    /// the host decides what to do with them.
    pub files_to_open: Vec<PathBuf>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("machine", &self.machine)
            .finish()
    }
}

impl Engine {
    pub fn open(options: EngineOptions) -> Result<Self> {
        let profile = if find_case_insensitive(&options.root, "RealLiveMax.exe").is_some() {
            Profile::Max
        } else {
            Profile::Classic
        };
        Self::open_with_profile(options, profile)
    }

    /// For exports where the original player was renamed or omitted.
    pub fn open_with_profile(options: EngineOptions, profile: Profile) -> Result<Self> {
        let root = options.root.clone();
        let ini = find_case_insensitive(&root, "Gameexe.ini")
            .with_context(|| format!("reallive: no Gameexe.ini in {}", root.display()))?;
        let configured = options.nls.unwrap_or_default();
        let gameexe = Gameexe::open(&ini, configured)?;
        let seen = find_archive(&root, &gameexe)
            .with_context(|| format!("reallive: no SEEN.TXT under {}", root.display()))?;
        let regname = gameexe.str("REGNAME").unwrap_or("").to_owned();
        let mut archive = Archive::open(&seen, &regname, configured)?;
        let nls = match options.nls {
            Some(nls) => nls,
            None => archive.probable_encoding().unwrap_or(configured),
        };
        let gameexe = if nls != configured {
            archive = Archive::open(&seen, &regname, nls)?;
            Gameexe::open(&ini, nls)?
        } else {
            gameexe
        };
        let gameexe = Rc::new(gameexe);
        let sys = System::new(
            gameexe.clone(),
            root,
            SystemOptions {
                virtual_clock: options.virtual_clock,
                audio: options.audio,
                persist: options.persist,
                save_dir: options.save_dir,
                nls,
                fonts: options.fonts,
            },
        );
        let mut machine = Machine::new(Rc::new(archive), gameexe, sys)?;
        machine.profile = profile;
        if let Some(scene) = options.start_scene {
            machine.jump(scene, 0)?;
        }
        Ok(Self {
            machine,
            shown: None,
            pointer: Default::default(),
            files_to_open: Vec::new(),
        })
    }

    /// Called on release of an unmodified Alt key, never for Alt+Enter.
    pub fn alt_menu(&mut self) {
        let sys = &mut self.machine.sys;
        if sys.remembered.get(&170) == Some(&0) || !sys.syscom.menu_enabled {
            return;
        }
        if self
            .machine
            .current_long_op()
            .is_some_and(|op| op.name() == "system menu")
        {
            self.input(InputEvent::KeyDown(Key::Escape));
        } else if !self.machine.sys.in_menu && self.machine.sys.ui.overlay.is_none() {
            self.machine.sys.ui.request(Request::SyscomMenu);
        }
    }

    /// Whether the host should display its own pointer after render().
    pub fn cursor_visible(&self) -> bool {
        self.pointer.uses_host_arrow(&self.machine.sys)
    }

    /// WAIT in an ordinary real-time iteration, independent of script waits.
    /// Classic 408080 records the current tick immediately before 408580
    /// computes ((9 - delta) >> 1) + 1, so delta is zero. Max 4C8F10
    /// yields one millisecond without consulting the tick.
    pub fn host_frame_wait(&self) -> std::time::Duration {
        if self.machine.sys.settings.low_priority
            && matches!(self.machine.sys.clock, crate::clock::Clock::Real(_))
        {
            std::time::Duration::from_millis(match self.machine.profile {
                Profile::Classic => 5,
                Profile::Max => 1,
            })
        } else {
            std::time::Duration::ZERO
        }
    }

    pub fn yield_after_frame(&self) {
        #[cfg(not(any(target_arch = "wasm32", target_os = "horizon")))]
        {
            let wait = self.host_frame_wait();
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
    }

    pub fn input(&mut self, event: InputEvent) {
        let modal = self.machine.current_long_op().is_some_and(|op| op.modal())
            || self.machine.sys.ui.overlay.is_some();
        let sys = &mut self.machine.sys;
        if sys.ui.modal_event(&event, modal) {
            return;
        }
        if modal {
            // Do not latch mouse presses or keyboard triggers in the VM.
            // Still clear any key/button that was held when the dialog opened.
            if matches!(event, InputEvent::KeyUp(_) | InputEvent::Release(_)) {
                sys.input.push(event);
            } else {
                sys.input.events.push(event);
            }
            return;
        }
        if sys.ui.edit(&event, sys.input.mouse, sys.input.shift) {
            sys.gfx.refresh_requested = true;
            return;
        }
        if sys.ui.overlay.is_none() && sys.text.backlog_view.is_none() {
            if matches!(event, InputEvent::Press(Button::Left))
                && let Some((cmd, _, _)) = crate::ui_render::system_buttons(sys)
                    .into_iter()
                    .find(|(_, rect, _)| rect.contains(sys.input.mouse.0, sys.input.mouse.1))
            {
                if sys.syscom.state(cmd) == 1
                    && (cmd != crate::settings::syscom::SET_SKIP_MODE || sys.can_read_jump())
                {
                    sys.ui.request(Request::Command(cmd));
                }
                sys.ui.capture_click();
                return;
            }
            if sys.input.key_mouse
                && sys.selection.is_none()
                && let InputEvent::KeyDown(key @ (Key::Up | Key::Down | Key::Left | Key::Right)) =
                    event
            {
                let (dx, dy) = match key {
                    Key::Up => (0, -1),
                    Key::Down => (0, 1),
                    Key::Left => (-1, 0),
                    _ => (1, 0),
                };
                let step = if sys.input.shift { 1 } else { 8 };
                let (x, y) = sys.input.mouse;
                sys.input.mouse = (
                    x.saturating_add(dx * step)
                        .clamp(0, (sys.gfx.width - 1).max(0)),
                    y.saturating_add(dy * step)
                        .clamp(0, (sys.gfx.height - 1).max(0)),
                );
                sys.warp_cursor = Some(sys.input.mouse);
                return;
            }
        }
        sys.input.push(event);
    }

    /// Advances one frame. `elapsed` is only used by the virtual clock.
    pub fn tick(&mut self, elapsed_ms: u64) {
        let machine = &mut self.machine;
        machine.sys.clock.advance(elapsed_ms);
        machine.sys.input.now = machine.sys.clock.now();
        if let Some((x1, y1, x2, y2)) = machine.sys.mouse_area {
            let (x, y) = machine.sys.input.mouse;
            let clamped = (x.clamp(x1, x2.max(x1)), y.clamp(y1, y2.max(y1)));
            if clamped != (x, y) {
                machine.sys.input.mouse = clamped;
                machine.sys.warp_cursor = Some(clamped);
            }
        }
        for request in std::mem::take(&mut machine.sys.ui.requests) {
            match request {
                Request::SyscomMenu => {
                    machine.sys.in_menu = true;
                    let menu = crate::ui::SyscomMenu::new(machine);
                    machine.push_long_op(Box::new(menu));
                }
                Request::Command(index) => {
                    if let Err(err) = crate::modules::menu::invoke_syscom(machine, index, None) {
                        machine.report(err.to_string());
                        if machine.halt_on_error {
                            machine.halted = true;
                        }
                    }
                }
                Request::SettingsDialog(index) => {
                    if let Err(err) = crate::ui::settings_dialog::open(machine, index) {
                        machine.report(err.to_string());
                        if machine.halt_on_error {
                            machine.halted = true;
                        }
                    }
                }
                Request::OpenFile(path) => self.files_to_open.push(path),
            }
        }
        if !machine.current_long_op().is_some_and(|op| op.modal())
            && machine.sys.ui.overlay.is_none()
        {
            if let Some(mut polled) = machine.sys.polled_buttons.take() {
                polled.update(&mut machine.sys);
                machine.sys.polled_buttons = Some(polled);
            }
            self.call_interrupt();
        }
        let machine = &mut self.machine;
        machine.run();
        let now = machine.sys.now();
        let sys = &mut machine.sys;
        sys.update_movie();
        crate::pcm_event::update_all(sys);
        sys.sound.update(&sys.resources, &sys.settings, now);
        sys.gfx.update(now);
        crate::ui_render::advance_buttons(sys, elapsed_ms);
        sys.input.end_frame();
    }

    /// `SetInterrupt`: the handler runs at the start of every frame and
    /// returns with `yield`.
    fn call_interrupt(&mut self) {
        let machine = &mut self.machine;
        let Some((scene, entrypoint)) = machine.interrupt else {
            return;
        };
        if machine.in_interrupt || machine.interrupt_suspended || machine.halted {
            return;
        }
        match machine.archive.scenario(scene) {
            Ok(scenario) => {
                let ip = scenario.entrypoint(entrypoint).unwrap_or(0);
                machine
                    .stack
                    .push(Frame::new(scenario, ip, FrameKind::Farcall));
                machine.in_interrupt = true;
            }
            Err(error) => {
                machine.report(format!("interrupt handler: {error:#}"));
                machine.interrupt = None;
            }
        }
    }

    pub fn render(&mut self) -> Surface {
        let gfx = &mut self.machine.sys.gfx;
        let manual = gfx.draw_mode == crate::graphics::DrawMode::Manual;
        let refresh = std::mem::take(&mut gfx.refresh_requested);
        let mut frame = if manual
            && !refresh
            && gfx.transition_frame.is_none()
            && let Some(frame) = &self.shown
        {
            frame.clone()
        } else {
            let fresh = crate::screen::compose(&mut self.machine.sys);
            self.shown = Some(fresh.clone());
            fresh
        };
        self.pointer.draw(&mut self.machine.sys, &mut frame);
        frame
    }

    pub fn finished(&self) -> bool {
        self.machine.halted || self.machine.sys.quit_requested
    }

    /// Whether the game is waiting for the player (text or a choice).
    pub fn waiting_for_input(&self) -> bool {
        self.machine.current_long_op().is_some_and(|op| {
            op.modal()
                || matches!(
                    op.name(),
                    "pause" | "select" | "select_objbtn" | "cursor area"
                )
        })
    }
}
