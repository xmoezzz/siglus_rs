//! Host-driven Siglus runtime entry points shared by desktop pump and mobile FFI.
//!
//! This module deliberately keeps platform event-loop code out of the VM.  A host owns
//! the native event loop or view/surface and calls into this driver for one frame at a
//! time.  The VM semantics are the same proc-stack loop used by the desktop winit
//! shell: script execution runs until an original-engine boundary asks to present a
//! frame, wait for input, or wait for runtime work.

use crate::platform_time::Instant;
use std::cell::{RefCell, RefMut};
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context, Result};
use siglus_assets::gameexe::{GameexeConfig, GameexeDecodeOptions, decode_gameexe_dat_bytes};
use siglus_assets::scene_pck::{ScenePck, ScenePckDecodeOptions};

use crate::render::Renderer;
use crate::runtime::forms::syscom as syscom_form;
use crate::runtime::globals::{
    SyscomPendingProc, SyscomPendingProcKind, SystemMessageBoxButton, SystemMessageBoxModalState,
    WipeState,
};
use crate::runtime::input::{VmKey, VmMouseButton};
use crate::runtime::wait::VmWait;
use crate::runtime::{BacklogWipe, CommandContext, FrameCaptureBackendRef, ProcKind, native_ui};
use crate::scene_stream::SceneStream;
use crate::vm::{SceneVm, VmConfig};

const FRAME_INTERVAL_MS: u32 = 16;

// The Switch shell can persist these markers even when a startup abort occurs
// before Rust's normal stderr is usable. Keep the instrumentation out of every
// other target and at the actual fallible/allocation boundaries.
#[cfg(target_os = "horizon")]
macro_rules! switch_startup_marker {
    ($message:expr) => {
        crate::switch_host::report_switch_marker($message)
    };
}
#[cfg(target_os = "vita")]
unsafe extern "C" {
    fn siglus_vita_log_marker(message: *const u8);
}
#[cfg(target_os = "vita")]
macro_rules! switch_startup_marker {
    ($message:expr) => {
        unsafe { siglus_vita_log_marker($message.as_ptr()) }
    };
}
#[cfg(not(any(target_os = "horizon", target_os = "vita")))]
macro_rules! switch_startup_marker {
    ($message:expr) => {};
}

#[derive(Debug, Clone)]
pub struct SiglusHostConfig {
    pub project_dir: PathBuf,
    pub scene_name: Option<String>,
    pub scene_id: Option<usize>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl SiglusHostConfig {
    pub fn new(project_dir: PathBuf) -> Self {
        Self {
            project_dir,
            scene_name: None,
            scene_id: None,
            width: None,
            height: None,
        }
    }
}

#[derive(Debug, Clone)]
struct BootConfig {
    start_scene: String,
    start_z: i32,
    menu_scene: String,
    menu_z: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcType {
    Script,
    StartWarning,
    SyscomWarning,
    MsgBack,
    BacklogLoad([u16; 7]),
    BacklogWipe(BacklogWipe),
    ReturnToMenu,
    GameEndWipe,
    Disp,
    EndGame,
    GameTimerStart,
    TimeWait,
}

#[derive(Debug, Clone)]
struct ProcFrame {
    ty: ProcType,
    option: i32,
    deadline_frame: Option<u32>,
}

#[derive(Debug, Default)]
struct ProcFlow {
    stack: Vec<ProcFrame>,
    booted_menu: bool,
    pending_syscom_proc: Option<SyscomPendingProc>,
}

impl ProcFlow {
    fn push(&mut self, ty: ProcType, option: i32) {
        self.stack.push(ProcFrame {
            ty,
            option,
            deadline_frame: None,
        });
    }

    fn pop(&mut self) {
        let _ = self.stack.pop();
    }

    fn top(&self) -> Option<&ProcFrame> {
        self.stack.last()
    }

    fn top_mut(&mut self) -> Option<&mut ProcFrame> {
        self.stack.last_mut()
    }
}

/// Button values follow SYSTEM.MESSAGEBOX_* VM semantics.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiglusNativeMessageBoxKind {
    Ok = 0,
    OkCancel = 1,
    YesNo = 2,
    YesNoCancel = 3,
}

impl From<native_ui::NativeMessageBoxKind> for SiglusNativeMessageBoxKind {
    fn from(value: native_ui::NativeMessageBoxKind) -> Self {
        match value {
            native_ui::NativeMessageBoxKind::Ok => Self::Ok,
            native_ui::NativeMessageBoxKind::OkCancel => Self::OkCancel,
            native_ui::NativeMessageBoxKind::YesNo => Self::YesNo,
            native_ui::NativeMessageBoxKind::YesNoCancel => Self::YesNoCancel,
        }
    }
}

/// Callback used by mobile hosts to show a native dialog on the platform UI thread.
///
/// All string pointers are valid only for the duration of the callback.  The host must
/// copy them before returning if it needs to keep them.  The selected button must be
/// delivered later with the platform-specific `siglus_*_submit_messagebox_result` ABI.
pub type SiglusNativeMessageBoxCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    request_id: u64,
    kind: i32,
    title_utf8: *const c_char,
    message_utf8: *const c_char,
);

struct CNativeUiBackend {
    callback: SiglusNativeMessageBoxCallback,
    user_data: usize,
}

unsafe impl Send for CNativeUiBackend {}
unsafe impl Sync for CNativeUiBackend {}

impl native_ui::NativeUiBackend for CNativeUiBackend {
    fn show_system_messagebox(&self, request: native_ui::NativeMessageBoxRequest) {
        let title = CString::new(request.title).unwrap_or_else(|_| CString::new("Siglus").unwrap());
        let message = CString::new(request.message).unwrap_or_else(|_| CString::new("").unwrap());
        let kind: SiglusNativeMessageBoxKind = request.kind.into();
        unsafe {
            (self.callback)(
                self.user_data as *mut c_void,
                request.request_id,
                kind as i32,
                title.as_ptr(),
                message.as_ptr(),
            );
        }
    }
}

pub struct SiglusHost {
    config: SiglusHostConfig,
    boot: BootConfig,
    flow: ProcFlow,
    renderer: Rc<RefCell<Renderer>>,
    vm: SceneVm<'static>,
    redraw_count: u32,
    script_needs_pump: bool,
    script_resume_after_redraw: bool,
    suppress_render_once: bool,
    syscom_suspended_waits: Vec<(usize, VmWait, String)>,
    pending_exit: bool,
    #[cfg(feature = "embedded")]
    elapsed_ms: Option<u64>,
    last_step: Option<Instant>,
    #[cfg(any(feature="nfs", feature="smb", feature = "host-storage"))]
    network_mount:Option<game_network::fs::Mount>,
}

fn find_scene_pck_for_host(project_dir: &Path) -> Result<PathBuf> {
    crate::resource::find_scene_pck_path(project_dir)
}

fn load_key_toml_config(
    project_dir: &Path,
) -> Result<Option<siglus_assets::key_toml::KeyTomlConfig>> {
    crate::resource::load_project_key_toml(project_dir)
}

fn load_gameexe_decode_options(project_dir: &Path) -> Result<GameexeDecodeOptions> {
    crate::resource::load_gameexe_decode_options(project_dir)
}

fn load_scene_pck_decode_options(project_dir: &Path) -> Result<ScenePckDecodeOptions> {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        let cfg = load_key_toml_config(project_dir)?;
        let exe = cfg
            .as_ref()
            .and_then(|cfg| cfg.exe_key16)
            .map(|v| v.to_vec());
        let string_encryption_override = cfg
            .map(|cfg| cfg.override_string_encryption)
            .unwrap_or_default();
        Ok(ScenePckDecodeOptions {
            exe_angou_element: exe,
            easy_angou_code: Some(siglus_assets::keys::SCENE_KEY.to_vec()),
            string_encryption_override,
        })
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    {
        crate::resource::load_scene_pck_decode_options(project_dir)
    }
}

impl SiglusHost {
    /// The caller owns bootstrap scheduling and local user data. Network
    /// archive/audio/movie reads remain random-access and read-only.
    #[cfg(any(feature="nfs", feature="smb", feature = "host-storage"))]
    pub fn new_network(config:SiglusHostConfig,renderer:Renderer,url:&str,user_root:&Path)->Result<Self> {
        Self::new_with_resources(config,renderer, game_network::Directory::connect(url)?,user_root)
    }
    /// Mount a host resource provider with a private local save directory.
    #[cfg(any(feature="nfs",feature="smb", feature = "host-storage"))]
    pub fn new_with_resources(mut config:SiglusHostConfig,renderer:Renderer, source:game_network::Directory,user_root:&std::path::Path)->anyhow::Result<Self> {
        let mount=game_network::fs::Mount::from_directory(source,user_root)?;
        config.project_dir=mount.path().to_owned();
        let mut host=Self::new_with_renderer_sync(config,renderer)?;
        host.network_mount=Some(mount);
        Ok(host)
    }

    pub async fn new_with_renderer(config: SiglusHostConfig, renderer: Renderer) -> Result<Self> {
        Self::new_with_renderer_sync(config, renderer)
    }

    /// Synchronous constructor for native hosts which own their event loop and
    /// do not use a desktop async executor (Horizon/libnx in particular).
    pub fn new_with_renderer_sync(config: SiglusHostConfig, renderer: Renderer) -> Result<Self> {
        #[cfg(any(feature="nfs",feature="smb", feature = "host-storage"))]
        if game_network::fs::is_remote(config.project_dir.as_path()) {
            game_network::fs::user_root(config.project_dir.as_path())?.ok_or_else(||anyhow::anyhow!("network runtime requires an explicit local user root"))?;
        }

        switch_startup_marker!(b"siglus_switch: host initial-size begin\n\0");
        let initial_size = Self::resolve_initial_size(&config);
        switch_startup_marker!(b"siglus_switch: host initial-size complete\n\0");
        switch_startup_marker!(b"siglus_switch: host boot-config begin\n\0");
        let boot = Self::resolve_boot_config(&config);
        switch_startup_marker!(b"siglus_switch: host boot-config complete\n\0");
        let mut flow = ProcFlow::default();
        flow.push(ProcType::Script, 0);
        flow.push(ProcType::StartWarning, 0);
        let chihaya_display_adapter_name = renderer.adapter_name();
        let renderer = Rc::new(RefCell::new(renderer));
        switch_startup_marker!(b"siglus_switch: host vm-init begin\n\0");
        #[cfg(not(any(target_os = "vita", target_os = "horizon")))]
        let host_pcm = renderer.borrow().surface.is_none();
        #[cfg(any(target_os = "vita", target_os = "horizon"))]
        let host_pcm = false;
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(host_pcm.then_some(0));
        let mut vm = Self::init_vm(&config, &boot, initial_size, host_pcm)?;
        switch_startup_marker!(b"siglus_switch: host vm-init complete\n\0");
        vm.ctx.globals.system.chihaya_display_adapter_name = chihaya_display_adapter_name;
        let capture_backend: FrameCaptureBackendRef = renderer.clone();
        vm.ctx.set_frame_capture_backend(Some(capture_backend));
        Ok(Self {
            #[cfg(any(feature="nfs", feature="smb", feature = "host-storage"))]
            network_mount:None,
            config,
            boot,
            flow,
            renderer,
            vm,
            redraw_count: 0,
            script_needs_pump: true,
            script_resume_after_redraw: false,
            suppress_render_once: false,
            syscom_suspended_waits: Vec::new(),
            pending_exit: false,
            #[cfg(feature = "embedded")]
            elapsed_ms: host_pcm.then_some(0),
            last_step: None,
        })
    }

    pub fn set_native_messagebox_callback(
        &mut self,
        callback: Option<SiglusNativeMessageBoxCallback>,
        user_data: *mut c_void,
    ) {
        let backend = callback.map(|cb| {
            Arc::new(CNativeUiBackend {
                callback: cb,
                user_data: user_data as usize,
            }) as Arc<dyn native_ui::NativeUiBackend>
        });
        self.vm.ctx.set_native_ui_backend(backend);
    }

    pub fn submit_native_messagebox_result(&mut self, request_id: u64, value: i64) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        self.vm
            .ctx
            .submit_native_messagebox_result(request_id, value);
        self.script_needs_pump = true;
    }

    pub fn resize(&mut self, width: u32, height: u32, scale_factor: f32) {
        self.renderer
            .borrow_mut()
            .resize_with_scale(width, height, scale_factor.max(1.0));
        let logical_w = ((width as f32) / scale_factor.max(1.0)).max(1.0).round() as u32;
        let logical_h = ((height as f32) / scale_factor.max(1.0)).max(1.0).round() as u32;
        self.vm.ctx.set_screen_size(logical_w, logical_h);
        self.script_needs_pump = true;
    }

    pub fn resize_with_logical_viewport(
        &mut self,
        surface_width: u32,
        surface_height: u32,
        scale_factor: f32,
        logical_width: u32,
        logical_height: u32,
        viewport_x: u32,
        viewport_y: u32,
        viewport_width: u32,
        viewport_height: u32,
    ) {
        self.renderer.borrow_mut().resize_with_logical_viewport(
            surface_width,
            surface_height,
            scale_factor.max(1.0),
            logical_width.max(1),
            logical_height.max(1),
            viewport_x,
            viewport_y,
            viewport_width.max(1),
            viewport_height.max(1),
        );
        self.vm
            .ctx
            .set_screen_size(logical_width.max(1), logical_height.max(1));
        self.script_needs_pump = true;
    }

    pub fn vsync_disabled(&self) -> bool {
        self.vm.ctx.globals.script.wait_display_vsync_off_flag
    }

    pub fn needs_continuous_tick(&self) -> bool {
        if self.pending_exit || self.native_messagebox_pending() {
            return false;
        }
        self.script_needs_pump
            || self.script_resume_after_redraw
            || self.proc_needs_poll()
            || self.vm.ctx.needs_continuous_frame()
    }

    #[cfg(all(feature = "desktop", feature = "ffi"))]
    pub(crate) fn idle_movie_cleanup_delay(&mut self) -> Option<std::time::Duration> {
        if self.pending_exit || self.native_messagebox_pending() {
            return None;
        }
        self.vm.ctx.movie.maintain_sleeping_streams()
    }

    pub fn logical_size(&self) -> (u32, u32) {
        (self.vm.ctx.screen_w.max(1), self.vm.ctx.screen_h.max(1))
    }

    /// On-demand accounting for movie frames and decoded PCM retained by the VM.
    pub fn movie_memory_stats(&self) -> crate::movie::MovieMemoryStats {
        self.vm.ctx.movie.debug_memory_stats()
    }

    pub fn debug_status_summary(&mut self) -> String {
        let blocked = self.vm.is_blocked();
        let movie_playing = self.vm.ctx.globals.mov.playing;
        let movie_file = self.vm.ctx.globals.mov.file_name.clone();
        let movie_timer = self.vm.ctx.globals.mov.timer_ms;
        let movie_frame = self.vm.ctx.globals.mov.last_frame_idx;
        format!(
            "scene={:?} line={} pending_exit={} vm_halted={} active_flag={} flow={:?} blocked={} movie_playing={} movie_file={:?} movie_timer={} movie_frame={:?}",
            self.vm.current_scene_name(),
            self.vm.current_line_no(),
            self.pending_exit,
            self.vm.is_halted(),
            self.vm.ctx.globals.system.active_flag,
            self.flow.stack,
            blocked,
            movie_playing,
            movie_file,
            movie_timer,
            movie_frame,
        )
    }

    fn native_messagebox_pending(&self) -> bool {
        self.vm
            .ctx
            .globals
            .system
            .messagebox_modal
            .as_ref()
            .map(|modal| modal.native_pending)
            .unwrap_or(false)
    }

    fn proc_top_needs_poll(top: Option<ProcType>, modal_open: bool, msg_back_open: bool) -> bool {
        match top {
            Some(
                ProcType::GameEndWipe
                | ProcType::BacklogLoad(_)
                | ProcType::BacklogWipe(_)
                | ProcType::TimeWait
                | ProcType::StartWarning
                | ProcType::Disp
                | ProcType::ReturnToMenu
                | ProcType::EndGame
                | ProcType::GameTimerStart,
            ) => true,
            Some(ProcType::SyscomWarning) => !modal_open,
            Some(ProcType::MsgBack) => !msg_back_open,
            Some(ProcType::Script) | None => false,
        }
    }

    fn proc_needs_poll(&self) -> bool {
        Self::proc_top_needs_poll(
            self.flow.top().map(|frame| frame.ty),
            self.vm.ctx.globals.system.messagebox_modal.is_some(),
            self.vm.ctx.globals.syscom.msg_back_open,
        )
    }

    /// Step one frame and present when needed. Returns true if the engine requested exit.
    pub fn step(&mut self, dt_ms: u32) -> Result<bool> {
        #[cfg(feature = "embedded")]
        if let Some(elapsed) = self.elapsed_ms.as_mut() {
            *elapsed += u64::from(dt_ms);
        }
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        #[cfg(not(feature = "embedded"))]
        let _ = dt_ms;
        self.last_step = Some(Instant::now());
        if self.pending_exit {
            return Ok(true);
        }
        if self.native_messagebox_pending() {
            return Ok(false);
        }
        if self.script_needs_pump
            || self.vm.ctx.wait.needs_runtime_poll()
            || self.proc_needs_poll()
        {
            #[cfg(target_os = "vita")]
            let start = Instant::now();
            self.pump_vm()?;
            #[cfg(target_os = "vita")]
            crate::render::vita_stats::phase(crate::render::vita_stats::PUMP, start);
        }
        // eng_main.cpp checks game_end_flag before the presentation phase.
        if self.pending_exit {
            return Ok(true);
        }
        self.redraw()?;
        // An idle script/proc stack is not END_GAME. Platform hosts destroy
        // the session on true, so report only an explicit exit request.
        Ok(self.pending_exit)
    }

    pub fn mouse_move(&mut self, x: f64, y: f64) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm
            .ctx
            .on_mouse_move(x.round() as i32, y.round() as i32);
        self.script_needs_pump = true;
    }

    pub fn mouse_down(&mut self, button: VmMouseButton) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_mouse_down(button);
        self.script_needs_pump = true;
    }

    pub fn mouse_up(&mut self, button: VmMouseButton) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_mouse_up(button);
        self.script_needs_pump = true;
    }

    pub fn mouse_wheel(&mut self, delta_y: i32) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_mouse_wheel(delta_y);
        self.script_needs_pump = true;
    }

    pub fn touch(&mut self, phase: i32, x: f64, y: f64) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        self.mouse_move(x, y);
        match phase {
            0 => self.mouse_down(VmMouseButton::Left),
            1 => {}
            2 | 3 => self.mouse_up(VmMouseButton::Left),
            _ => {}
        }
    }

    pub fn key_down(&mut self, key: VmKey) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_key_down(key);
        self.script_needs_pump = true;
    }

    pub fn controller_button(&mut self, raw: usize, down: bool, pointer: bool) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() && down {
            return;
        }
        self.vm.ctx.controller_button(raw, down, pointer);
        self.script_needs_pump = true;
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn controller_pointer_down(&self) -> bool {
        self.vm.ctx.controller_pointer_down()
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn cancel_controller_pointer(&mut self) {
        self.vm.ctx.cancel_controller_pointer();
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn controller_cursor(&mut self, visible: bool) {
        self.vm.ctx.controller_cursor_visible = visible;
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn mouse_position(&self) -> Option<(i32, i32)> {
        let input = &self.vm.ctx.input;
        input.has_mouse_position().then_some((input.mouse_x, input.mouse_y))
    }

    pub fn key_down_code(&mut self, code: i32) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if let Some(key) = vm_key_from_platform_code(code) {
            self.key_down(key);
        }
    }

    pub fn key_up(&mut self, key: VmKey) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_key_up(key);
        self.script_needs_pump = true;
    }

    /// Record a native controller edge without converting it into keyboard
    /// activity. Platform backends may additionally send a compatibility key,
    /// but should call this last so JOYPAD remains the active input family.
    pub fn joypad_button(&mut self, button: usize, down: bool) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_joypad_button(button, down);
        self.script_needs_pump = true;
    }

    pub fn key_up_code(&mut self, code: i32) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if let Some(key) = vm_key_from_platform_code(code) {
            self.key_up(key);
        }
    }

    /// Mobile host key entry point with desktop `KeyboardInput` semantics:
    /// mapped platform codes go to `on_key_down` (repeat presses of
    /// Enter/Space/Escape are dropped after a menu reset), unmapped codes fall
    /// back to the wait-key notification unless an editbox wants raw keyboard
    /// input, and editboxes that accept direct text also receive the typed text.
    pub fn key_event(&mut self, code: i32, text: Option<&str>, is_repeat: bool) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        match vm_key_from_platform_code(code) {
            Some(key) => {
                if !is_repeat || !matches!(key, VmKey::Enter | VmKey::Space | VmKey::Escape) {
                    self.vm.ctx.on_key_down(key);
                }
            }
            None => {
                if !self.vm.ctx.editbox_accepts_keyboard_input() {
                    self.vm.ctx.notify_wait_key();
                }
            }
        }
        if self.vm.ctx.editbox_accepts_direct_text()
            && let Some(text) = text
            && !text.is_empty()
        {
            self.vm.ctx.on_text_input(text);
        }
        self.script_needs_pump = true;
    }

    pub fn editbox_accepts_direct_text(&self) -> bool {
        self.vm.ctx.editbox_accepts_direct_text()
    }

    /// Focused editbox caret area in logical game coordinates, or `None` when
    /// the current scene does not want a soft keyboard.
    pub fn focused_editbox_ime_area(&self) -> Option<(i32, i32, i32, i32)> {
        self.vm.ctx.focused_editbox_ime_area()
    }

    pub fn notify_wait_key(&mut self) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.notify_wait_key();
        self.script_needs_pump = true;
    }

    pub fn text_input(&mut self, text: &str) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_text_input(text);
        self.script_needs_pump = true;
    }

    pub fn ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_ime_preedit(text, cursor);
        self.script_needs_pump = true;
    }

    pub fn ime_disabled(&mut self) {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        if self.native_messagebox_pending() {
            return;
        }
        self.vm.ctx.on_ime_disabled();
        self.script_needs_pump = true;
    }

    /// Fill stereo output at 48 kHz on the VM owner thread.
    pub fn render_host_pcm(&mut self, output: &mut [[f32; 2]]) -> Result<()> {
        self.vm.ctx.audio.render_host_pcm(output)
    }

    pub fn install_host_font(&mut self, bytes: Vec<u8>, index: u32) -> Result<()> {
        self.vm.ctx.font_cache.install_host_font(bytes, index)
    }

    pub fn install_host_ui(&mut self, backend: std::sync::Arc<dyn native_ui::NativeUiBackend>) {
        self.vm.ctx.set_native_ui_backend(Some(backend));
    }

    pub fn renderer_mut(&mut self) -> RefMut<'_, Renderer> {
        self.renderer.borrow_mut()
    }

    /// Persist the original END_SAVE snapshot and global save before host teardown
    /// (for example when leaving the game via Android's double-back exit).
    pub fn try_save_before_exit(&mut self) -> Result<()> {
        #[cfg(feature = "embedded")]
        let _clock = crate::platform_time::enter_host(self.elapsed_ms);
        let end = self.vm.save_before_exit();
        let global = crate::runtime::forms::syscom::try_write_global_save(&self.vm.ctx);
        end.and(global)
    }

    pub fn save_before_exit(&mut self) {
        if let Err(error) = self.vm.save_before_exit() {
            log::error!("host save_before_exit failed: {error:#}");
        }
    }

    /// Writes the global save if what it keeps has changed since `last`
    /// (see `global_save_fingerprint`); returns the current fingerprint.
    pub fn persist_global_if_changed(&mut self, last: Option<u64>) -> u64 {
        let now = crate::runtime::forms::syscom::global_save_fingerprint(&self.vm.ctx);
        if last.is_some_and(|last| last != now) {
            crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
        }
        now
    }

    pub fn vm_mut(&mut self) -> &mut SceneVm<'static> {
        &mut self.vm
    }

    fn resolve_initial_size(config: &SiglusHostConfig) -> (u32, u32) {
        let cfg_size = Self::try_load_gameexe(&config.project_dir)
            .as_ref()
            .and_then(Self::gameexe_screen_size)
            .unwrap_or((1280, 720));
        (
            config.width.unwrap_or(cfg_size.0),
            config.height.unwrap_or(cfg_size.1),
        )
    }

    fn gameexe_screen_size(cfg: &GameexeConfig) -> Option<(u32, u32)> {
        let entry = cfg.get_entry("SCREEN_SIZE")?;
        let w = entry.item_unquoted(0)?.trim().parse::<u32>().ok()?;
        let h = entry.item_unquoted(1)?.trim().parse::<u32>().ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        Some((w, h))
    }

    fn gameexe_scene_entry(cfg: &GameexeConfig, key: &str) -> Option<(String, i32)> {
        let entry = cfg.get_entry(key)?;
        let scene = entry.item_unquoted(0)?.trim().trim_matches('"').to_string();
        if scene.is_empty() {
            return None;
        }
        let z = entry
            .item_unquoted(1)
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(0);
        Some((scene, z))
    }

    fn resolve_boot_config(config: &SiglusHostConfig) -> BootConfig {
        let cfg = Self::try_load_gameexe(&config.project_dir);
        let (default_start, default_start_z) = cfg
            .as_ref()
            .and_then(|cfg| Self::gameexe_scene_entry(cfg, "START_SCENE"))
            .unwrap_or_else(|| ("_start".to_string(), 0));
        // C_tnm_ini::C_tnm_ini() defaults MENU_SCENE to "_menu" and only
        // overwrites it when Gameexe provides #MENU_SCENE.
        let (menu_scene, menu_z) = cfg
            .as_ref()
            .and_then(|cfg| Self::gameexe_scene_entry(cfg, "MENU_SCENE"))
            .unwrap_or_else(|| ("_menu".to_string(), 0));
        BootConfig {
            start_scene: config.scene_name.clone().unwrap_or(default_start),
            start_z: default_start_z,
            menu_scene,
            menu_z,
        }
    }

    fn try_load_gameexe(project_dir: &Path) -> Option<GameexeConfig> {
        let path = crate::resource::find_initial_gameexe_path(project_dir).ok()?;
        let raw = crate::resource::read_file_bytes(&path).ok()?;
        if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"))
        {
            let text = String::from_utf8(raw).ok()?;
            return Some(GameexeConfig::from_text(&text));
        }
        let opt = load_gameexe_decode_options(project_dir).ok()?;
        let (text, _report) = decode_gameexe_dat_bytes(&raw, &opt).ok()?;
        Some(GameexeConfig::from_text(&text))
    }

    fn init_vm(
        config: &SiglusHostConfig,
        boot: &BootConfig,
        initial_size: (u32, u32),
        host_pcm: bool,
    ) -> Result<SceneVm<'static>> {
        let project_dir = config.project_dir.clone();
        switch_startup_marker!(b"siglus_switch: vm scene-pck-path begin\n\0");
        let scene_pck_path = find_scene_pck_for_host(&project_dir)?;
        switch_startup_marker!(b"siglus_switch: vm scene-pck-path complete\n\0");
        let opt = load_scene_pck_decode_options(&project_dir)?;
        switch_startup_marker!(b"siglus_switch: vm scene-pck-open begin\n\0");
        let pck = {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            {
                let bytes = crate::resource::read_file_bytes(&scene_pck_path)
                    .with_context(|| format!("read scene.pck: {}", scene_pck_path.display()))?;
                ScenePck::load_lazy_from_bytes(bytes, &opt)
                    .with_context(|| format!("open scene.pck: {}", scene_pck_path.display()))?
            }
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            {
                ScenePck::load_lazy(&scene_pck_path, &opt)
                    .with_context(|| format!("open scene.pck: {}", scene_pck_path.display()))?
            }
        };
        switch_startup_marker!(b"siglus_switch: vm scene-pck-open complete\n\0");

        let scene_no = if let Some(id) = config.scene_id {
            id
        } else if let Some(name) = config.scene_name.as_ref() {
            pck.find_scene_no(name).unwrap_or(0)
        } else {
            pck.find_scene_no(&boot.start_scene).unwrap_or(0)
        };

        let (owner, range) = pck
            .scn_data_shared(scene_no)
            .with_context(|| format!("scene_id out of range: {}", scene_no))?;
        switch_startup_marker!(b"siglus_switch: vm scene-stream begin\n\0");
        let mut stream =
            SceneStream::new_shared_range_with_string_codec(owner, range, pck.string_codec)?;
        switch_startup_marker!(b"siglus_switch: vm scene-stream complete\n\0");
        let start_z = if config.scene_id.is_some() || config.scene_name.is_some() {
            0
        } else {
            boot.start_z
        };
        stream.jump_to_z_label(start_z.max(0) as usize)?;
        switch_startup_marker!(b"siglus_switch: vm command-context begin\n\0");
        let audio = if host_pcm {
            crate::audio::AudioHub::with_output(true)
        } else {
            crate::audio::AudioHub::new()
        };
        let mut ctx = CommandContext::with_audio(project_dir, audio);
        switch_startup_marker!(b"siglus_switch: vm command-context complete\n\0");
        let active_append = ctx.globals.append_dir.clone();
        switch_startup_marker!(b"siglus_switch: vm scene-metadata begin\n\0");
        ctx.install_scene_metadata(&active_append, &pck)?;
        switch_startup_marker!(b"siglus_switch: vm scene-metadata complete\n\0");
        ctx.screen_w = initial_size.0;
        ctx.screen_h = initial_size.1;
        switch_startup_marker!(b"siglus_switch: vm create begin\n\0");
        let mut vm = SceneVm::with_config(VmConfig::from_env(), stream, ctx);
        vm.install_initial_scene_pck(pck, active_append);
        switch_startup_marker!(b"siglus_switch: vm create complete\n\0");
        // C_tnm_eng::init_global() loads global/read/config save data before
        // start() calls tnm_init_local() and enters the boot scene.
        if config.scene_id.is_none() && config.scene_name.is_none() {
            switch_startup_marker!(b"siglus_switch: vm global-save begin\n\0");
            crate::runtime::forms::syscom::load_global_save(&mut vm.ctx)
                .context("load global save during engine initialization")?;
            switch_startup_marker!(b"siglus_switch: vm global-save complete\n\0");
            if env_is_set!("SG_BOOT_TRACE") {
                let g1000 = vm
                    .ctx
                    .globals
                    .int_lists
                    .get(&(crate::runtime::forms::codes::ELM_GLOBAL_G as u32))
                    .and_then(|g| g.get(1000))
                    .copied()
                    .unwrap_or(0);
                eprintln!("[SG_BOOT] global save initialization complete, g[1000]={g1000}");
            }
        }
        if config.scene_id.is_none() {
            switch_startup_marker!(b"siglus_switch: vm restart-scene begin\n\0");
            let scene_name = config
                .scene_name
                .clone()
                .unwrap_or_else(|| boot.start_scene.clone());
            vm.restart_scene_name(&scene_name, start_z)?;
            switch_startup_marker!(b"siglus_switch: vm restart-scene complete\n\0");
        }
        Ok(vm)
    }

    fn suspend_wait_for_syscom_excall(&mut self, key: &str) {
        let flow_depth = self.flow.stack.len();
        let saved_wait = std::mem::take(&mut self.vm.ctx.wait);
        self.vm.ctx.input.use_current();
        self.vm.ctx.script_input.use_current();
        self.syscom_suspended_waits
            .push((flow_depth, saved_wait, key.to_string()));
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host suspend_wait_for_syscom_excall key={} flow_depth={} saved_count={} scene={:?} line={}",
                key,
                flow_depth,
                self.syscom_suspended_waits.len(),
                self.vm.current_scene_name(),
                self.vm.current_line_no()
            );
        }
    }

    fn restore_wait_after_syscom_excall(&mut self, popped_depth: usize) {
        let should_restore = self
            .syscom_suspended_waits
            .last()
            .map(|(depth, _, _)| *depth == popped_depth)
            .unwrap_or(false);
        if !should_restore {
            return;
        }
        let Some((_depth, saved_wait, key)) = self.syscom_suspended_waits.pop() else {
            return;
        };
        self.vm.ctx.wait = saved_wait;
        self.vm.ctx.input.clear_all();
        self.vm.ctx.script_input.clear_all();
        if key == "SAVE_SCENE" {
            crate::runtime::forms::syscom::free_runtime_save_thumb_capture(
                &mut self.vm.ctx,
                crate::runtime::forms::syscom::CAPTURE_PRIOR_SAVE,
            );
        }
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host restore_wait_after_syscom_excall popped_depth={} remaining={} scene={:?} line={}",
                popped_depth,
                self.syscom_suspended_waits.len(),
                self.vm.current_scene_name(),
                self.vm.current_line_no()
            );
        }
    }

    fn consume_syscom_pending_proc(&mut self) -> Result<bool> {
        let Some(proc) = self.vm.ctx.globals.syscom.pending_proc.take() else {
            return Ok(false);
        };

        self.vm.ctx.globals.syscom.menu_open = false;
        self.vm.ctx.globals.syscom.menu_kind = None;
        if !matches!(
            proc.kind,
            SyscomPendingProcKind::MsgBack
                | SyscomPendingProcKind::BacklogLoad
                | SyscomPendingProcKind::BacklogLoadCall
        ) {
            self.vm.ctx.globals.syscom.msg_back_open = false;
        }

        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host consume_syscom_pending kind={:?} before scene={:?} line={} flow={:?}",
                proc.kind,
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack
            );
        }

        match proc.kind {
            SyscomPendingProcKind::EndGame => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    self.queue_end_game_proc(proc);
                }
                Ok(true)
            }
            SyscomPendingProcKind::ReturnToMenu => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    self.queue_return_to_menu_proc(proc);
                }
                Ok(true)
            }
            SyscomPendingProcKind::RestartScene => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    self.perform_restart_from_scene()?;
                }
                Ok(true)
            }
            SyscomPendingProcKind::ReturnToSel => {
                if self.vm.restore_last_sel_point() {
                    self.flow.stack.clear();
                    self.flow.push(ProcType::GameTimerStart, 0);
                    self.flow.push(ProcType::Script, 0);
                    Ok(true)
                } else {
                    self.vm.ctx.unknown.record_note(
                        "SYSCOM.RETURN_TO_SEL requested without an in-memory SELPOINT snapshot",
                    );
                    Ok(false)
                }
            }
            SyscomPendingProcKind::Save => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    crate::runtime::forms::syscom::menu_save_slot(
                        &mut self.vm.ctx,
                        false,
                        proc.save_id.max(0) as usize,
                    );
                    crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
                }
                Ok(true)
            }
            SyscomPendingProcKind::Load => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    crate::runtime::forms::syscom::menu_load_slot(
                        &mut self.vm.ctx,
                        false,
                        proc.save_id.max(0) as usize,
                    );
                }
                Ok(true)
            }
            SyscomPendingProcKind::QuickSave => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    crate::runtime::forms::syscom::menu_save_slot(
                        &mut self.vm.ctx,
                        true,
                        proc.save_id.max(0) as usize,
                    );
                    crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
                }
                Ok(true)
            }
            SyscomPendingProcKind::QuickLoad => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    crate::runtime::forms::syscom::menu_load_slot(
                        &mut self.vm.ctx,
                        true,
                        proc.save_id.max(0) as usize,
                    );
                }
                Ok(true)
            }
            SyscomPendingProcKind::BacklogLoadCall => {
                let Some(tid) = proc.save_tid else {
                    self.vm.ctx.unknown.record_note(
                        "MSGBK.LOAD_CALL did not carry the original seven-WORD backlog target",
                    );
                    return Ok(false);
                };
                match self.vm.start_msg_back_load_call(tid) {
                    Ok(true) => Ok(true),
                    Ok(false) => {
                        self.vm.ctx.unknown.record_note(&format!(
                            "MSGBK.LOAD_CALL did not resolve a callable user command for target {:?}",
                            tid
                        ));
                        Ok(false)
                    }
                    Err(error) => {
                        self.vm.ctx.unknown.record_note(&format!(
                            "MSGBK.LOAD_CALL target {:?} could not be entered: {error:#}",
                            tid
                        ));
                        Ok(false)
                    }
                }
            }
            SyscomPendingProcKind::BacklogLoad => {
                if proc.warning {
                    self.begin_syscom_warning(proc);
                } else {
                    self.queue_backlog_load(proc);
                }
                Ok(true)
            }
            SyscomPendingProcKind::MsgBack => {
                if self.vm.ctx.globals.syscom.msg_back_open {
                    self.flow.push(ProcType::MsgBack, 0);
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            SyscomPendingProcKind::OpenSyscomMenu => {
                if self.vm.call_syscom_configured_scene("CANCEL_SCENE")? {
                    self.ensure_requested_script_proc();
                    self.suspend_wait_for_syscom_excall("CANCEL_SCENE");
                    Ok(true)
                } else {
                    syscom_form::open_fallback_dialog(
                        &mut self.vm.ctx,
                        SyscomPendingProcKind::OpenSyscomMenu,
                    );
                    Ok(true)
                }
            }
            SyscomPendingProcKind::OpenSave => {
                if self.vm.call_syscom_configured_scene("SAVE_SCENE")? {
                    self.ensure_requested_script_proc();
                    self.suspend_wait_for_syscom_excall("SAVE_SCENE");
                    Ok(true)
                } else {
                    syscom_form::open_fallback_dialog(
                        &mut self.vm.ctx,
                        SyscomPendingProcKind::OpenSave,
                    );
                    Ok(true)
                }
            }
            SyscomPendingProcKind::OpenLoad => {
                if self.vm.call_syscom_configured_scene("LOAD_SCENE")? {
                    self.ensure_requested_script_proc();
                    self.suspend_wait_for_syscom_excall("LOAD_SCENE");
                    Ok(true)
                } else {
                    syscom_form::open_fallback_dialog(
                        &mut self.vm.ctx,
                        SyscomPendingProcKind::OpenLoad,
                    );
                    Ok(true)
                }
            }
            SyscomPendingProcKind::OpenConfig | SyscomPendingProcKind::OpenConfigDialog => {
                if proc.kind == SyscomPendingProcKind::OpenConfig
                    && self.vm.call_syscom_configured_scene("CONFIG_SCENE")?
                {
                    self.ensure_requested_script_proc();
                    self.suspend_wait_for_syscom_excall("CONFIG_SCENE");
                    Ok(true)
                } else {
                    syscom_form::open_fallback_dialog(&mut self.vm.ctx, proc.kind);
                    Ok(true)
                }
            }
        }
    }

    fn ensure_requested_script_proc(&mut self) {
        let requested = self.vm.take_script_proc_request();
        if requested {
            if env_is_set!("SG_PROC_FLOW_TRACE") {
                eprintln!(
                    "[SG_PROC_FLOW] host ensure_requested_script_proc push before scene={:?} line={} flow={:?}",
                    self.vm.current_scene_name(),
                    self.vm.current_line_no(),
                    self.flow.stack
                );
            }
            self.flow.push(ProcType::Script, 0);
            if env_is_set!("SG_PROC_FLOW_TRACE") {
                eprintln!(
                    "[SG_PROC_FLOW] host ensure_requested_script_proc push after flow={:?}",
                    self.flow.stack
                );
            }
        }
    }

    fn begin_syscom_warning(&mut self, mut proc: SyscomPendingProc) {
        let kind = proc.kind;
        proc.warning = false;
        self.flow.pending_syscom_proc = Some(proc);
        self.vm.ctx.globals.system.messagebox_modal_result = None;
        let request_id = self.vm.ctx.native_ui.next_messagebox_request_id();
        let buttons = vec![
            SystemMessageBoxButton {
                label: "YES".to_string(),
                value: 0,
            },
            SystemMessageBoxButton {
                label: "NO".to_string(),
                value: 1,
            },
        ];
        let text = self.syscom_warning_text(kind);
        let title = self.vm.ctx.game_title();
        if let Some(backend) = self.vm.ctx.native_ui_backend.as_ref() {
            self.vm.ctx.globals.system.messagebox_modal = Some(SystemMessageBoxModalState {
                request_id,
                kind: 19,
                text: text.clone(),
                debug_only: false,
                buttons: buttons.clone(),
                cursor: 1,
                native_pending: true,
                complete_wait_with_value: false,
            });
            backend.show_system_messagebox(native_ui::NativeMessageBoxRequest {
                request_id,
                kind: native_ui::NativeMessageBoxKind::YesNo,
                title,
                message: text,
                buttons: buttons
                    .into_iter()
                    .map(|button| native_ui::NativeMessageBoxButton {
                        label: button.label,
                        value: button.value,
                    })
                    .collect(),
                debug_only: false,
            });
        } else {
            self.vm.ctx.globals.system.messagebox_modal = Some(SystemMessageBoxModalState {
                request_id,
                kind: 19,
                text,
                debug_only: false,
                buttons,
                cursor: 1,
                native_pending: false,
                complete_wait_with_value: false,
            });
        }
        self.flow.push(ProcType::SyscomWarning, 0);
    }

    fn syscom_warning_text(&self, kind: SyscomPendingProcKind) -> String {
        let keys: &[&str] = match kind {
            SyscomPendingProcKind::EndGame => &[
                "#WARNINGINFO.GAMEEND_WARNING_STR",
                "WARNINGINFO.GAMEEND_WARNING_STR",
            ],
            SyscomPendingProcKind::ReturnToSel => &[
                "#WARNINGINFO.RETURNSEL_WARNING_STR",
                "WARNINGINFO.RETURNSEL_WARNING_STR",
                "#WARNINGINFO.RETURNMENU_WARNING_STR",
                "WARNINGINFO.RETURNMENU_WARNING_STR",
            ],
            SyscomPendingProcKind::RestartScene => &[
                "#WARNINGINFO.SCENESTART_WARNING_STR",
                "WARNINGINFO.SCENESTART_WARNING_STR",
            ],
            SyscomPendingProcKind::Save | SyscomPendingProcKind::QuickSave => &[
                "#WARNINGINFO.SAVE_WARNING_STR",
                "WARNINGINFO.SAVE_WARNING_STR",
            ],
            SyscomPendingProcKind::Load | SyscomPendingProcKind::QuickLoad => &[
                "#WARNINGINFO.LOAD_WARNING_STR",
                "WARNINGINFO.LOAD_WARNING_STR",
            ],
            SyscomPendingProcKind::BacklogLoad => {
                &["#LOADINFO.MSGBK_WARNING_STR", "LOADINFO.MSGBK_WARNING_STR"]
            }
            _ => &[
                "#WARNINGINFO.RETURNMENU_WARNING_STR",
                "WARNINGINFO.RETURNMENU_WARNING_STR",
            ],
        };
        let default = match kind {
            SyscomPendingProcKind::EndGame => "終了してもよろしいですか？",
            SyscomPendingProcKind::ReturnToSel => "前の選択肢に戻ってもよろしいですか？",
            SyscomPendingProcKind::RestartScene => "途中から始めてもよろしいですか？",
            SyscomPendingProcKind::Save | SyscomPendingProcKind::QuickSave => {
                "セーブデータを上書きしてもよろしいですか？"
            }
            SyscomPendingProcKind::Load | SyscomPendingProcKind::QuickLoad => {
                "セーブデータをロードしてもよろしいですか？"
            }
            SyscomPendingProcKind::BacklogLoad => "ロードしてもよろしいですか？",
            _ => "タイトルに戻ってもよろしいですか？",
        };
        let cfg = self.vm.ctx.tables.gameexe.as_ref();
        keys.iter()
            .find_map(|key| cfg.and_then(|c| c.get_unquoted(key)))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| default.to_string())
    }

    fn return_to_menu_warning_text(&self) -> String {
        let cfg = self.vm.ctx.tables.gameexe.as_ref();
        [
            "#WARNINGINFO.RETURNMENU_WARNING_STR",
            "WARNINGINFO.RETURNMENU_WARNING_STR",
        ]
        .iter()
        .find_map(|key| cfg.and_then(|c| c.get_unquoted(key)))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "タイトルに戻ってもよろしいですか？".to_string())
    }

    fn load_wipe_params(&self) -> (i32, i32) {
        fn parse_pair(raw: &str) -> Option<(i32, i32)> {
            let nums: Vec<i32> = raw
                .split(|c: char| !(c == '-' || c.is_ascii_digit()))
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<i32>().ok())
                .collect();
            if nums.len() >= 2 {
                Some((nums[0], nums[1]))
            } else {
                None
            }
        }
        let cfg = self.vm.ctx.tables.gameexe.as_ref();
        for key in ["LOAD.WIPE", "LOAD . WIPE", "#LOAD.WIPE", "#LOAD . WIPE"] {
            if let Some(pair) = cfg.and_then(|c| c.get_value(key)).and_then(parse_pair) {
                return pair;
            }
        }
        (0, 1000)
    }

    fn queue_backlog_load(&mut self, proc: SyscomPendingProc) {
        let vm = &mut self.vm;
        let Some(tid) = vm.ctx.accept_backlog_load(&proc) else {
            return;
        };
        self.flow.push(ProcType::BacklogLoad(tid), 0);
        if proc.fade_out {
            self.flow.push(ProcType::BacklogWipe(BacklogWipe::Out), 0);
            self.flow.push(ProcType::Disp, 0);
        }
    }

    fn queue_end_game_proc(&mut self, proc: SyscomPendingProc) {
        // C++ does not cancel END_GAME when its automatic end-save fails.
        if let Err(error) = self.vm.save_before_exit() {
            log::error!("END_GAME end-save failed: {error:#}");
        }
        self.flow.pending_syscom_proc = None;
        // C++ pushes DISP, END_GAME, then the optional GAME_END_WIPE.
        // The end-save capture above must see the scene before it fades out.
        self.flow.push(ProcType::Disp, 0);
        self.flow.push(ProcType::EndGame, 0);
        if proc.fade_out {
            self.flow.push(ProcType::GameEndWipe, 0);
        }
    }

    fn queue_return_to_menu_proc(&mut self, proc: SyscomPendingProc) {
        // Original tnm_syscom_return_to_menu() persists global data only after
        // the warning (if any) has been accepted, and before fade/scene return.
        crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
        let option = if proc.leave_msgbk { 1 } else { 0 };
        self.flow.pending_syscom_proc = Some(proc.clone());
        self.flow.push(ProcType::ReturnToMenu, option);
        if proc.fade_out {
            self.flow.push(ProcType::GameEndWipe, 0);
            self.flow.push(ProcType::Disp, 0);
        }
    }

    fn start_game_end_wipe(&mut self) {
        let (wipe_type, wipe_time) = self.load_wipe_params();
        if self.vm.ctx.globals.wipe.is_some() {
            self.vm.ctx.finish_wipe_runtime();
        }
        let stage_form_id = if self.vm.ctx.ids.form_global_stage != 0 {
            self.vm.ctx.ids.form_global_stage
        } else {
            crate::runtime::forms::codes::FORM_GLOBAL_STAGE
        };
        self.vm.ctx.globals.start_wipe(WipeState::new(
            stage_form_id,
            None,
            None,
            wipe_type,
            wipe_time,
            0,
            0,
            Vec::new(),
            i32::MIN,
            i32::MAX,
            i32::MIN,
            i32::MAX,
            false,
            0,
            0,
        ));
    }

    fn finish_runtime_load(&mut self) {
        self.renderer.borrow_mut().clear_runtime_image_textures();
        self.flow.stack.clear();
        self.flow.pending_syscom_proc = None;
        self.syscom_suspended_waits.clear();
        self.script_resume_after_redraw = false;
        self.suppress_render_once = true;
        self.vm.ctx.globals.syscom.pending_proc = None;
        self.vm.ctx.globals.syscom.menu_open = false;
        self.vm.ctx.globals.syscom.menu_kind = None;
        self.vm.ctx.globals.syscom.msg_back_open = false;
        self.flow.push(ProcType::GameTimerStart, 0);
        self.flow.push(ProcType::Script, 0);
        self.script_needs_pump = true;
    }

    fn perform_return_to_menu(&mut self, leave_msgbk: bool) -> Result<()> {
        let target_scene = self.boot.menu_scene.clone();
        let target_z = self.boot.menu_z;
        let saved_msgbk = if leave_msgbk {
            Some(self.vm.ctx.globals.msgbk_forms.clone())
        } else {
            None
        };
        // eng_scene.cpp::tnm_scene_proc_restart_from_menu_scene() always returns
        // to the initial Select.ini append, reloads Scene.pck, then resolves the
        // configured MENU_SCENE.  SceneVm reloads its package cache when append
        // changes, so resetting the append before restart preserves that ordering.
        self.vm.ctx.reset_active_append_to_initial();
        self.vm.restart_scene_name(&target_scene, target_z)?;
        self.renderer.borrow_mut().clear_runtime_image_textures();
        if let Some(msgbk) = saved_msgbk {
            self.vm.ctx.globals.msgbk_forms = msgbk;
        }
        self.vm.ctx.globals.finish_wipe();
        self.flow.stack.clear();
        self.flow.pending_syscom_proc = None;
        self.flow.booted_menu = true;
        // C++ tnm_scene_proc_restart_func() pushes SCRIPT first, then
        // tnm_return_to_menu_proc() pushes GAME_TIMER_START on top of it.
        self.flow.push(ProcType::Script, 0);
        self.flow.push(ProcType::GameTimerStart, 0);
        Ok(())
    }

    fn perform_restart_from_scene(&mut self) -> Result<()> {
        let (target_scene, target_z) = self
            .vm
            .ctx
            .pending_scene_restart
            .take()
            .ok_or_else(|| anyhow::anyhow!("GLOBAL.RETURNMENU scene restart missing target"))?;

        // eng_syscom.cpp::tnm_syscom_restart_from_scene() saves global state only
        // after the SCENESTART warning has been accepted, then restarts the named
        // scene without resetting the active append.
        crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
        self.vm.restart_scene_name(&target_scene, target_z)?;
        self.renderer.borrow_mut().clear_runtime_image_textures();
        self.vm.ctx.globals.finish_wipe();
        self.flow.stack.clear();
        self.flow.pending_syscom_proc = None;
        self.flow.push(ProcType::Script, 0);
        self.script_needs_pump = true;
        Ok(())
    }

    fn pump_vm(&mut self) -> Result<()> {
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host pump_vm start script_needs_pump={} scene={:?} line={} flow={:?} pending_proc={:?}",
                self.script_needs_pump,
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack,
                self.vm.ctx.globals.syscom.pending_proc
            );
        }
        self.script_needs_pump = false;
        self.ensure_requested_script_proc();

        self.vm.process_pending_button_actions()?;
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host pump_vm after_process_button_actions scene={:?} line={} flow={:?} pending_proc={:?}",
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack,
                self.vm.ctx.globals.syscom.pending_proc
            );
        }
        if self.vm.ctx.globals.syscom.pending_proc.is_some() {
            self.consume_syscom_pending_proc()?;
            self.ensure_requested_script_proc();
        }

        self.vm.begin_script_proc_pump();

        // An empty stack is idle, not suspended: redraw can still queue a
        // return-to-menu after the script has halted.
        while let Some(proc) = self.flow.top().cloned() {
            if env_is_set!("SG_PROC_FLOW_TRACE") {
                eprintln!(
                    "[SG_PROC_FLOW] host pump_vm loop top proc={:?} scene={:?} line={} flow={:?}",
                    proc,
                    self.vm.current_scene_name(),
                    self.vm.current_line_no(),
                    self.flow.stack
                );
            }

            match proc.ty {
                ProcType::Script => {
                    let proc_gen_before = self.vm.proc_generation();
                    let running = self.vm.run_script_proc_continue()?;
                    if self.vm.take_runtime_load_completed() {
                        self.finish_runtime_load();
                        continue;
                    }
                    let proc_boundary = self.vm.proc_generation() != proc_gen_before;
                    let boundary_kind = self.vm.last_proc_kind();
                    let pop_script_proc = self.vm.take_script_proc_pop_request();
                    let halted = self.vm.is_halted();
                    let cur_scene = self
                        .vm
                        .current_scene_name()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| self.boot.start_scene.clone());
                    let pending = self.vm.ctx.globals.syscom.pending_proc.is_some();
                    let blocked = if pending { false } else { self.vm.is_blocked() };

                    self.ensure_requested_script_proc();
                    if pop_script_proc {
                        let popped_depth = self.flow.stack.len();
                        self.flow.pop();
                        self.restore_wait_after_syscom_excall(popped_depth);
                        continue;
                    }
                    if !running || halted {
                        self.flow.pop();
                        if !self.flow.booted_menu && cur_scene == self.boot.start_scene {
                            self.flow.push(ProcType::ReturnToMenu, 0);
                        }
                        continue;
                    }
                    if pending {
                        if self.consume_syscom_pending_proc()? {
                            continue;
                        }
                        if self.vm.is_blocked() {
                            break;
                        }
                    } else if proc_boundary {
                        match boundary_kind {
                            ProcKind::Disp => {
                                self.script_resume_after_redraw = true;
                                break;
                            }
                            ProcKind::Frame => {
                                self.script_resume_after_redraw = true;
                                self.suppress_render_once = true;
                                break;
                            }
                            ProcKind::Command
                            | ProcKind::MessageBlock
                            | ProcKind::MessageWait
                            | ProcKind::KeyWait
                            | ProcKind::TimeWait
                            | ProcKind::MovieWait
                            | ProcKind::WipeWait
                            | ProcKind::AudioWait
                            | ProcKind::EventWait
                            | ProcKind::Selection
                            | ProcKind::SystemModal
                            | ProcKind::Script => {
                                if blocked {
                                    break;
                                }
                                continue;
                            }
                        }
                    } else if blocked {
                        break;
                    }
                }
                ProcType::StartWarning => {
                    let warning_exists = crate::resource::game_file_exists(
                        &self
                            .vm
                            .ctx
                            .images
                            .project_dir()
                            .join("g00")
                            .join("___SYSEVE_WARNING.g00"),
                    ) || crate::resource::game_file_exists(
                        &self
                            .vm
                            .ctx
                            .images
                            .project_dir()
                            .join("g00")
                            .join("___SYSEVE_WARNING.g01"),
                    );
                    if !warning_exists {
                        self.flow.pop();
                        continue;
                    }
                    let cur = self.redraw_count;
                    let top = self.flow.top_mut().expect("proc top");
                    match top.option {
                        0 => {
                            top.option = 1;
                            self.flow.push(ProcType::TimeWait, 0);
                            if let Some(wait) = self.flow.top_mut() {
                                wait.deadline_frame = Some(cur.saturating_add(60));
                            }
                            self.script_resume_after_redraw = true;
                        }
                        _ => {
                            self.flow.pop();
                        }
                    }
                    break;
                }
                ProcType::SyscomWarning => {
                    if self.vm.ctx.globals.system.messagebox_modal.is_some() {
                        break;
                    }
                    let result = self
                        .vm
                        .ctx
                        .globals
                        .system
                        .messagebox_modal_result
                        .take()
                        .unwrap_or(1);
                    let pending = self.flow.pending_syscom_proc.take();
                    self.flow.pop();
                    if result == 0 {
                        if let Some(proc) = pending {
                            match proc.kind {
                                SyscomPendingProcKind::EndGame => {
                                    self.queue_end_game_proc(proc);
                                }
                                SyscomPendingProcKind::ReturnToMenu => {
                                    self.queue_return_to_menu_proc(proc);
                                }
                                SyscomPendingProcKind::RestartScene => {
                                    self.perform_restart_from_scene()?;
                                }
                                SyscomPendingProcKind::Save => {
                                    crate::runtime::forms::syscom::menu_save_slot(
                                        &mut self.vm.ctx,
                                        false,
                                        proc.save_id.max(0) as usize,
                                    );
                                    crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
                                }
                                SyscomPendingProcKind::Load => {
                                    crate::runtime::forms::syscom::menu_load_slot(
                                        &mut self.vm.ctx,
                                        false,
                                        proc.save_id.max(0) as usize,
                                    );
                                }
                                SyscomPendingProcKind::QuickSave => {
                                    crate::runtime::forms::syscom::menu_save_slot(
                                        &mut self.vm.ctx,
                                        true,
                                        proc.save_id.max(0) as usize,
                                    );
                                    crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
                                }
                                SyscomPendingProcKind::QuickLoad => {
                                    crate::runtime::forms::syscom::menu_load_slot(
                                        &mut self.vm.ctx,
                                        true,
                                        proc.save_id.max(0) as usize,
                                    );
                                }
                                SyscomPendingProcKind::BacklogLoad => self.queue_backlog_load(proc),
                                _ => {}
                            }
                        }
                    } else if matches!(
                        pending.as_ref().map(|proc| proc.kind),
                        Some(SyscomPendingProcKind::RestartScene)
                    ) {
                        self.vm.ctx.pending_scene_restart = None;
                    } else if matches!(
                        pending.as_ref().map(|proc| proc.kind),
                        Some(SyscomPendingProcKind::Save)
                    ) {
                        crate::runtime::forms::syscom::free_runtime_save_thumb_capture(
                            &mut self.vm.ctx,
                            crate::runtime::forms::syscom::CAPTURE_PRIOR_SAVE,
                        );
                    }
                    continue;
                }
                ProcType::MsgBack => {
                    if !self.vm.ctx.globals.syscom.msg_back_open {
                        self.flow.pop();
                        continue;
                    }
                    break;
                }
                ProcType::Disp => {
                    self.flow.pop();
                    self.script_resume_after_redraw = true;
                    break;
                }
                ProcType::BacklogWipe(direction) => {
                    let vm = &mut self.vm;
                    if vm.ctx.poll_backlog_wipe(direction) {
                        self.flow.pop();
                        continue;
                    }
                    self.script_resume_after_redraw = true;
                    break;
                }
                ProcType::BacklogLoad(tid) => {
                    self.flow.pop();
                    let vm = &mut self.vm;
                    if !vm.restore_backlog_snapshot(tid)? {
                        continue;
                    }
                    let _ = vm.take_runtime_load_completed();
                    self.finish_runtime_load();
                    // tnm_backlog_load_proc runs one frame before fading in.
                    self.flow.push(ProcType::BacklogWipe(BacklogWipe::In), 0);
                    self.script_needs_pump = false;
                    self.script_resume_after_redraw = true;
                    self.suppress_render_once = true;
                    break;
                }
                ProcType::GameEndWipe => {
                    let mut start = false;
                    if let Some(top) = self.flow.top_mut()
                        && top.option == 0
                    {
                        top.option = 1;
                        start = true;
                    }
                    if start {
                        self.start_game_end_wipe();
                        self.script_resume_after_redraw = true;
                        break;
                    }
                    if self.vm.ctx.globals.wipe_done() {
                        self.flow.pop();
                        continue;
                    }
                    self.script_resume_after_redraw = true;
                    break;
                }
                ProcType::ReturnToMenu => {
                    let leave_msgbk = proc.option != 0;
                    self.perform_return_to_menu(leave_msgbk)?;
                    // Original tnm_return_to_menu_proc() returns false here:
                    // leave frame_main_proc and present once before the new
                    // GAME_TIMER_START/SCRIPT stack is resumed.
                    self.script_resume_after_redraw = true;
                    break;
                }
                ProcType::EndGame => {
                    self.flow.pop();
                    crate::runtime::forms::syscom::write_global_save(&self.vm.ctx);
                    self.vm.ctx.globals.system.active_flag = false;
                    self.pending_exit = true;
                    break;
                }
                ProcType::GameTimerStart => {
                    self.flow.pop();
                    continue;
                }
                ProcType::TimeWait => {
                    let deadline = proc.deadline_frame.unwrap_or(self.redraw_count);
                    if self.redraw_count >= deadline {
                        self.flow.pop();
                        continue;
                    }
                    self.script_resume_after_redraw = true;
                    break;
                }
            }
            break;
        }
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        #[cfg(target_os = "horizon")]
        let (switch_trace_frame, switch_trace_enabled) = {
            // Per-phase tracing was useful while locating the title-screen
            // stall, but it opened and appended to the SD log several times
            // per frame. Keep the call sites available for future diagnosis
            // without imposing that I/O on release gameplay.
            (0_u32, false)
        };
        #[cfg(target_os = "horizon")]
        if switch_trace_enabled {
            let scene = self.vm.current_scene_name().map(str::to_owned);
            let line = self.vm.current_line_no();
            let blocked = self.vm.is_blocked();
            crate::switch_host::report_switch_diagnostic(&format!(
                "siglus_switch: host-trace frame={} phase=redraw-begin scene={:?} line={} blocked={}\n",
                switch_trace_frame, scene, line, blocked,
            ));
        }
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host redraw start scene={:?} line={} flow={:?} pending_proc={:?}",
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack,
                self.vm.ctx.globals.syscom.pending_proc
            );
        }
        // Match the original C++ frame order: script/input processing runs before
        // element frame evaluation and rendering.  If an input event woke the script,
        // pump it here before tick_frame(), otherwise the redraw for the same input
        // can show stale pre-script object/event state for one frame.
        if self.script_needs_pump {
            #[cfg(target_os = "horizon")]
            if switch_trace_enabled {
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=pump-vm-begin\n",
                    switch_trace_frame
                ));
            }
            #[cfg(target_os = "vita")]
            let start = Instant::now();
            self.pump_vm()?;
            #[cfg(target_os = "vita")]
            crate::render::vita_stats::phase(crate::render::vita_stats::PUMP, start);
            #[cfg(target_os = "horizon")]
            if switch_trace_enabled {
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=pump-vm-complete\n",
                    switch_trace_frame
                ));
            }
        }
        if self.pending_exit {
            return Ok(());
        }
        // eng_frame.cpp applies SCRIPT.SET_VSYNC_WAIT_OFF_FLAG after script
        // processing and before the frame is presented. Keep the VM flag as the
        // script state and let Renderer perform the display-side transition.
        self.renderer
            .borrow_mut()
            .set_wait_display_vsync(!self.vm.ctx.globals.script.wait_display_vsync_off_flag);
        let wait_poll_needed = self.vm.ctx.wait.needs_runtime_poll();
        #[cfg(target_os = "horizon")]
        if switch_trace_enabled {
            crate::switch_host::report_switch_diagnostic(&format!(
                "siglus_switch: host-trace frame={} phase=tick-frame-begin\n",
                switch_trace_frame
            ));
        }
        #[cfg(target_os = "vita")]
        let start = Instant::now();
        self.vm.tick_frame()?;
        #[cfg(target_os = "vita")]
        crate::render::vita_stats::phase(crate::render::vita_stats::TICK, start);
        #[cfg(target_os = "horizon")]
        if switch_trace_enabled {
            crate::switch_host::report_switch_diagnostic(&format!(
                "siglus_switch: host-trace frame={} phase=tick-frame-complete\n",
                switch_trace_frame
            ));
        }
        if self.vm.take_runtime_load_completed() {
            self.finish_runtime_load();
            return Ok(());
        }
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host redraw after_tick scene={:?} line={} flow={:?} pending_proc={:?}",
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack,
                self.vm.ctx.globals.syscom.pending_proc
            );
        }
        if self.vm.ctx.globals.syscom.pending_proc.is_some() {
            self.consume_syscom_pending_proc()?;
            self.ensure_requested_script_proc();
            self.script_needs_pump = true;
        }
        if wait_poll_needed && !self.vm.is_blocked() {
            self.script_needs_pump = true;
        }
        self.ensure_requested_script_proc();
        let render_suppressed = self.suppress_render_once;
        self.suppress_render_once = false;
        if env_is_set!("SG_PROC_FLOW_TRACE") {
            eprintln!(
                "[SG_PROC_FLOW] host redraw render_decision render_suppressed={} scene={:?} line={} flow={:?}",
                render_suppressed,
                self.vm.current_scene_name(),
                self.vm.current_line_no(),
                self.flow.stack
            );
        }
        if !render_suppressed {
            #[cfg(target_os = "horizon")]
            if switch_trace_enabled {
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=frame-build-begin\n",
                    switch_trace_frame
                ));
            }
            #[cfg(target_os = "vita")]
            let start = Instant::now();
            let frame = self.vm.ctx.render_frame_with_effects();
            #[cfg(target_os = "vita")]
            crate::render::vita_stats::phase(crate::render::vita_stats::BUILD, start);
            #[cfg(target_os = "horizon")]
            if switch_trace_enabled {
                let (wipe_type, wipe_progress, emote_count) = if let Some(wipe) = &frame.wipe {
                    let emotes = wipe
                        .under
                        .iter()
                        .chain(&wipe.current)
                        .chain(&wipe.next)
                        .chain(&wipe.over)
                        .filter(|item| item.sprite.emote_render.is_some())
                        .count();
                    (wipe.wipe_type, wipe.progress, emotes)
                } else {
                    let emotes = frame
                        .sprites
                        .iter()
                        .filter(|item| item.sprite.emote_render.is_some())
                        .count();
                    (-1, -1.0, emotes)
                };
                let movie = self.vm.ctx.movie.debug_memory_stats();
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=frame-build-complete sprites={} wipe-type={} wipe-progress={:.4} emotes={} movie-streams={} movie-frames={} movie-bytes={}\n",
                    switch_trace_frame,
                    frame.submitted_sprite_count(),
                    wipe_type,
                    wipe_progress,
                    emote_count,
                    movie.active_streams,
                    movie.video_frames,
                    movie.video_bytes,
                ));
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=cpu-render-begin\n",
                    switch_trace_frame
                ));
            }
            self.renderer
                .borrow_mut()
                .render_frame(&self.vm.ctx.images, &frame)?;
            #[cfg(target_os = "horizon")]
            if switch_trace_enabled {
                crate::switch_host::report_switch_diagnostic(&format!(
                    "siglus_switch: host-trace frame={} phase=cpu-render-complete\n",
                    switch_trace_frame
                ));
            }
        }
        if self.script_resume_after_redraw {
            self.script_resume_after_redraw = false;
            self.script_needs_pump = true;
        }
        self.redraw_count = self.redraw_count.saturating_add(1);
        Ok(())
    }
}

fn vm_key_from_platform_code(code: i32) -> Option<VmKey> {
    match code {
        0x1B => Some(VmKey::Escape),
        0x0D => Some(VmKey::Enter),
        0x20 => Some(VmKey::Space),
        0x08 => Some(VmKey::Backspace),
        0x2E => Some(VmKey::Delete),
        0x09 => Some(VmKey::Tab),
        0x10 => Some(VmKey::Shift),
        0x11 => Some(VmKey::Control),
        0x5B | 0x5C => Some(VmKey::Meta),
        0x12 => Some(VmKey::Alt),
        0x24 => Some(VmKey::Home),
        0x23 => Some(VmKey::End),
        0x25 => Some(VmKey::ArrowLeft),
        0x26 => Some(VmKey::ArrowUp),
        0x27 => Some(VmKey::ArrowRight),
        0x28 => Some(VmKey::ArrowDown),
        0x30..=0x39 => Some(VmKey::Digit((code - 0x30) as u8)),
        0x41..=0x5A => Some(VmKey::Letter((code as u8 as char).to_ascii_uppercase())),
        0x61..=0x7A => Some(VmKey::Letter((code as u8 as char).to_ascii_uppercase())),
        // Codes 0x70..=0x7A use the lowercase ASCII mapping above.
        0x7B => Some(VmKey::F(12)),
        _ => None,
    }
}

/// Copy an optional C string, treating null or an empty string as absent.
///
/// # Safety
///
/// If non-null, `ptr` must point to a NUL-terminated string in a single
/// readable allocation of at most `isize::MAX` bytes, including the terminator.
/// The bytes must remain valid and unchanged for this call.
pub unsafe fn cstr_opt(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// Copy a UTF-8 C string, returning an error for null or invalid UTF-8.
///
/// # Safety
///
/// If non-null, `ptr` must point to a NUL-terminated string in a single
/// readable allocation of at most `isize::MAX` bytes, including the terminator.
/// The bytes must remain valid and unchanged for this call.
pub unsafe fn cstr_required(ptr: *const c_char, what: &str) -> Result<String> {
    if ptr.is_null() {
        anyhow::bail!("{what} is null");
    }
    Ok(unsafe { CStr::from_ptr(ptr) }.to_str()?.to_string())
}

pub fn parse_bool_exit(result: Result<bool>, context: &str) -> i32 {
    match result {
        Ok(true) => 1,
        Ok(false) => 0,
        Err(e) => {
            log::error!("{context}: {e:?}");
            1
        }
    }
}

pub fn default_frame_interval_ms(dt_ms: u32) -> u32 {
    if dt_ms == 0 { FRAME_INTERVAL_MS } else { dt_ms }
}

#[cfg(test)]
mod proc_poll_tests {
    use super::*;

    #[test]
    fn host_proc_stack_polls_game_end_wipe_and_time_wait_without_input() {
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::GameEndWipe),
            false,
            false
        ));
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::TimeWait),
            false,
            false
        ));
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::ReturnToMenu),
            false,
            false
        ));
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::EndGame),
            false,
            false
        ));
        assert!(!SiglusHost::proc_top_needs_poll(
            Some(ProcType::SyscomWarning),
            true,
            false
        ));
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::SyscomWarning),
            false,
            false
        ));
        assert!(!SiglusHost::proc_top_needs_poll(
            Some(ProcType::MsgBack),
            false,
            true
        ));
        assert!(SiglusHost::proc_top_needs_poll(
            Some(ProcType::MsgBack),
            false,
            false
        ));
        assert!(!SiglusHost::proc_top_needs_poll(
            Some(ProcType::Script),
            false,
            false
        ));
        assert!(!SiglusHost::proc_top_needs_poll(None, false, false));
    }
}
