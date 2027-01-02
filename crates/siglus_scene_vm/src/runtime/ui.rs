//! Message-window rendering state projected from runtime MWND state.

use crate::image_manager::ImageHandle;
use crate::layer::{LayerId, Sprite, SpriteFit, SpriteId, SpriteSizeMode};
use crate::platform_time::{Duration, Instant};
use crate::runtime::globals::HashMap;
use crate::runtime::globals::{EditBoxListState, ScriptRuntimeState, SyscomRuntimeState};
use crate::text_render::{FontCache, PositionedTextGlyph, TextSpriteLayer, TextStyle};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
struct UiRect {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

impl UiRect {
    fn new(x: i32, y: i32, w: u32, h: u32) -> Self {
        Self { x, y, w, h }
    }
}

#[derive(Debug, Clone, Copy)]
struct UiWindowAnim {
    dx: i32,
    dy: i32,
    scale_x: f32,
    scale_y: f32,
    rotate: f32,
    alpha: u8,
    pivot_abs_x: f32,
    pivot_abs_y: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct MwndWindowRenderState {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub dx: i32,
    pub dy: i32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotate: f32,
    pub alpha: u8,
    pub pivot_abs_x: f32,
    pub pivot_abs_y: f32,
}

/// UI-side sprite cache for the message-window family and related overlays.
#[derive(Debug, Default)]
pub struct MwndWakuRuntime {
    pub bg_sprite: Option<SpriteId>,
    pub filter_sprite: Option<SpriteId>,
    pub bg_image: Option<ImageHandle>,
    pub filter_image: Option<ImageHandle>,
    pub solid_filter_image: Option<ImageHandle>,
    pub bg_file: Option<String>,
    pub filter_file: Option<String>,
    pub bg_size: Option<(u32, u32)>,
    pub filter_size: Option<(u32, u32)>,
    pub bg_center: (i32, i32),
    pub filter_center: (i32, i32),
    pub filter_margin: (i64, i64, i64, i64),
    pub filter_color: (u8, u8, u8, u8),
    pub filter_config_color: bool,
    pub filter_config_tr: bool,
}

#[derive(Debug, Default)]
pub struct MwndFaceRuntime {
    pub sprite: Option<SpriteId>,
    pub image: Option<ImageHandle>,
    pub file: Option<String>,
    pub no: i64,
    pub rep_pos: Option<(i64, i64)>,
}

#[derive(Debug, Default)]
pub struct MwndGlyphLayerRuntime {
    /// Index into the projected logical glyph list. `None` marks a retained
    /// backing sprite that is currently inactive after the text became shorter.
    pub source_index: Option<usize>,
    pub shadow_sprite: Option<SpriteId>,
    pub fuchi_sprite: Option<SpriteId>,
    pub body_sprite: Option<SpriteId>,
    pub shadow_image: Option<ImageHandle>,
    pub fuchi_image: Option<ImageHandle>,
    pub body_image: Option<ImageHandle>,
    pub shadow_offset: (i32, i32),
    pub fuchi_offset: (i32, i32),
    pub body_offset: (i32, i32),
}

#[derive(Debug, Default)]
pub struct MwndNameRuntime {
    pub appear: bool,
    pub waku_extend_type: i64,
    /// NAME_WAKU_NO background/filter behind the speaker name.
    pub waku: MwndWakuRuntime,
    /// Whether NAME_WAKU_NO currently resolves to a valid WAKU template.
    pub waku_active: bool,
    /// Legacy whole-line sprites retained only for save states or fallback
    /// projections that do not carry the original per-character records.
    pub shadow_sprite: Option<SpriteId>,
    pub fuchi_sprite: Option<SpriteId>,
    pub text_sprite: Option<SpriteId>,
    pub shadow_image: Option<ImageHandle>,
    pub fuchi_image: Option<ImageHandle>,
    pub text_image: Option<ImageHandle>,
    pub text: Option<String>,
    pub glyphs: Vec<MwndGlyphProjection>,
    pub glyph_layers: Vec<MwndGlyphLayerRuntime>,
    pub text_dirty: bool,
}

#[derive(Debug, Default)]
pub struct MwndKeyIconRuntime {
    pub sprite: Option<SpriteId>,
    pub image: Option<ImageHandle>,
    pub file: Option<String>,
    pub cached_mode: i64,
    pub cached_pat: i64,
    pub size: Option<(u32, u32)>,
    pub key_file: Option<String>,
    pub key_pat_cnt: i64,
    pub key_speed: i64,
    pub page_file: Option<String>,
    pub page_pat_cnt: i64,
    pub page_speed: i64,
    pub appear: bool,
    pub mode: i64,
    pub anime_start: Option<Instant>,
    pub icon_pos_type: i64,
    pub icon_pos_base: i64,
    pub icon_pos: (i64, i64, i64),
}

#[derive(Debug, Default)]
pub struct MwndEmojiRuntime {
    pub sprite: Option<SpriteId>,
    pub image: Option<ImageHandle>,
    pub cache_file: Option<String>,
    pub cache_code: i32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MessageWaitClearAction {
    #[default]
    None,
    Clear,
    NovelClear,
}

#[derive(Debug, Default)]
pub struct MwndMsgRuntime {
    pub shadow_sprite: Option<SpriteId>,
    pub fuchi_sprite: Option<SpriteId>,
    pub text_sprite: Option<SpriteId>,
    pub shadow_image: Option<ImageHandle>,
    pub fuchi_image: Option<ImageHandle>,
    pub text_image: Option<ImageHandle>,
    pub text: Option<String>,
    pub glyphs: Vec<MwndGlyphProjection>,
    /// Original C_elm_mwnd_msg owns one shadow/fuchi/body sprite triplet for
    /// every normal glyph. Emoji use their separate runtime below.
    pub glyph_layers: Vec<MwndGlyphLayerRuntime>,
    pub emoji: Vec<MwndEmojiRuntime>,
    pub glyph_offset: (i32, i32),
    pub waiting: bool,
    pub wait_started_at: Option<Instant>,
    pub(super) wait_for_voice: bool,
    pub(super) voice_ended_at: Option<Instant>,
    pub wait_message_len: usize,
    pub reveal_start: Option<Instant>,
    pub visible_chars: usize,
    pub reveal_base: usize,
    pub slide_started_at: Option<Instant>,
    pub slide_enabled: bool,
    pub slide_time_ms: u64,
    pub clear_on_wait_end: MessageWaitClearAction,
    pub text_dirty: bool,
}

#[derive(Debug, Default)]
pub struct MwndWindowRuntime {
    pub pos: Option<(i32, i32)>,
    pub size: Option<(u32, u32)>,
    pub message_pos: Option<(i32, i32)>,
    pub message_margin: Option<(i64, i64, i64, i64)>,
    pub moji_cnt: Option<(i64, i64)>,
    pub moji_size: Option<i64>,
    pub moji_space: Option<(i64, i64)>,
    pub extend_type: i64,
    pub vertical_writing: bool,
    pub moji_color: Option<i64>,
    pub shadow_color: Option<i64>,
    pub fuchi_color: Option<i64>,
    pub name_extend_type: i64,
    pub name_window_align: i64,
    pub name_window_pos: (i64, i64),
    pub name_window_size: (i64, i64),
    pub name_window_rect: (i64, i64, i64, i64),
    pub name_message_pos: (i64, i64),
    pub name_message_pos_rep: (i64, i64),
    pub name_message_margin: (i64, i64, i64, i64),
}

#[derive(Debug, Default)]
pub struct MwndAnimRuntime {
    pub visible: bool,
    pub target_visible: bool,
    pub progress: f32,
    pub from: f32,
    pub to: f32,
    pub started_at: Option<Instant>,
    pub duration_ms: u64,
    pub anim_type: i64,
    pub clear_text_on_close_end: bool,
}

#[derive(Debug, Default)]
pub struct MwndRuntime {
    pub layer: Option<LayerId>,
    pub projection_active: bool,
    /// Whether the main message window's WAKU_NO currently resolves to a valid WAKU template.
    pub waku_active: bool,
    pub sorter_order: i64,
    pub sorter_layer: i64,
    pub waku: MwndWakuRuntime,
    pub face: MwndFaceRuntime,
    pub name: MwndNameRuntime,
    pub key_icon: MwndKeyIconRuntime,
    pub msg: MwndMsgRuntime,
    pub window: MwndWindowRuntime,
    pub anim: MwndAnimRuntime,
}

#[derive(Debug, Default)]
pub struct SysOverlayRuntime {
    pub active: bool,
    pub bg_sprite: Option<SpriteId>,
    pub text_sprite: Option<SpriteId>,
    pub bg_image: Option<ImageHandle>,
    pub text_image: Option<ImageHandle>,
    pub text: String,
    pub text_dirty: bool,
    /// Rendered line count and line pitch of `text`, reported by the renderer so
    /// that hit-testing can address exactly the rows that were drawn.
    pub line_count: usize,
    pub line_pitch: f32,
}

/// Top-left corner of the system overlay's text image, in logical pixels. Shared by
/// the draw path and [`Ui::sys_overlay_metrics`] so both agree on the geometry.
pub const SYS_OVERLAY_TEXT_X: i32 = 40;
pub const SYS_OVERLAY_TEXT_Y: i32 = 40;

#[derive(Debug, Clone)]
pub struct MsgBackTextProjection {
    pub history_index: usize,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub style: TextStyle,
}

#[derive(Debug, Clone)]
pub struct MsgBackImageProjection {
    pub file: Option<String>,
    pub x: i32,
    pub y: i32,
}

/// Resolved `#BUTTON.ACTION` state for one message-back control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsgBackButtonVisual {
    /// Cut index inside the button's G00/BG resource.
    pub pattern: u32,
    pub dx: i32,
    pub dy: i32,
    pub tr: u8,
    pub bright: u8,
    pub dark: u8,
}

impl Default for MsgBackButtonVisual {
    fn default() -> Self {
        Self {
            pattern: 0,
            dx: 0,
            dy: 0,
            tr: 255,
            bright: 0,
            dark: 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MsgBackEntryButtonProjection {
    pub history_index: usize,
    pub file: Option<String>,
    pub x: i32,
    pub y: i32,
    pub visual: MsgBackButtonVisual,
}

#[derive(Debug, Clone, Default)]
pub struct MsgBackUiProjection {
    pub window_x: i32,
    pub window_y: i32,
    pub window_w: u32,
    pub window_h: u32,
    pub disp_margin: (i64, i64, i64, i64),
    pub msg_pos: i32,
    pub moji_size: i64,
    pub moji_space: Option<(i64, i64)>,
    pub order: i32,
    pub filter_layer_rep: i32,
    pub waku_layer_rep: i32,
    pub moji_layer_rep: i32,
    pub waku_file: Option<String>,
    pub filter_file: Option<String>,
    pub filter_margin: (i64, i64, i64, i64),
    /// MSGBK.FILTER_COLOR, used when no filter texture is configured.
    pub filter_rgba: (u8, u8, u8, u8),
    /// Runtime CONFIG.FILTER_COLOR/Gp_config->filter_color, applied to the filter sprite.
    pub filter_config_rgba: (u8, u8, u8, u8),
    pub text_entries: Vec<MsgBackTextProjection>,
    pub separators: Vec<MsgBackImageProjection>,
    pub koe_buttons: Vec<MsgBackEntryButtonProjection>,
    pub load_buttons: Vec<MsgBackEntryButtonProjection>,
    pub close_btn_file: Option<String>,
    pub close_btn_pos: (i32, i32),
    pub close_btn_visual: MsgBackButtonVisual,
    pub msg_up_btn_file: Option<String>,
    pub msg_up_btn_pos: (i32, i32),
    pub msg_up_btn_visual: MsgBackButtonVisual,
    pub msg_down_btn_file: Option<String>,
    pub msg_down_btn_pos: (i32, i32),
    pub msg_down_btn_visual: MsgBackButtonVisual,
    pub slider_file: Option<String>,
    pub slider_rect: (i32, i32, i32, i32),
    pub slider_pos: (i32, i32),
    pub slider_visual: MsgBackButtonVisual,
    pub ex_btn_files: [Option<String>; 4],
    pub ex_btn_pos: [(i32, i32); 4],
    pub ex_btn_visuals: [MsgBackButtonVisual; 4],
}

fn msg_back_packed_sorter_key(order: i32, layer: i32) -> i32 {
    let packed = (order as i64)
        .clamp(i32::MIN as i64 / 1024, i32::MAX as i64 / 1024)
        .saturating_mul(1024)
        .saturating_add((layer as i64).clamp(-1023, 1023));
    packed as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgBackHitAction {
    Close,
    Up,
    Down,
    Slider,
    ReplayKoe(usize),
    /// Restore the in-memory snapshot attached to this backlog entry.
    Load(usize),
}

#[derive(Debug, Default)]
pub struct MsgBackButtonRuntime {
    pub sprite: Option<SpriteId>,
    pub image: Option<ImageHandle>,
    pub cached_file: Option<String>,
    pub cached_pattern: u32,
    pub size: Option<(u32, u32)>,
    pub center: Option<(i32, i32)>,
}

#[derive(Debug, Default)]
pub struct MsgBackTextRuntime {
    pub sprite: Option<SpriteId>,
    pub image: Option<ImageHandle>,
}

#[derive(Debug, Default)]
pub struct MsgBackRuntime {
    pub projection: Option<MsgBackUiProjection>,
    pub waku_sprite: Option<SpriteId>,
    pub filter_sprite: Option<SpriteId>,
    pub text_sprite: Option<SpriteId>,
    pub waku_image: Option<ImageHandle>,
    pub filter_image: Option<ImageHandle>,
    pub solid_filter_image: Option<ImageHandle>,
    pub solid_filter_color: Option<(u8, u8, u8, u8)>,
    pub text_image: Option<ImageHandle>,
    pub cached_waku_file: Option<String>,
    pub cached_filter_file: Option<String>,
    pub text_dirty: bool,
    pub text_entries: Vec<MsgBackTextRuntime>,
    pub separators: Vec<MsgBackButtonRuntime>,
    pub koe_buttons: Vec<MsgBackButtonRuntime>,
    pub load_buttons: Vec<MsgBackButtonRuntime>,
    pub close_btn: MsgBackButtonRuntime,
    pub msg_up_btn: MsgBackButtonRuntime,
    pub msg_down_btn: MsgBackButtonRuntime,
    pub slider: MsgBackButtonRuntime,
    pub ex_buttons: Vec<MsgBackButtonRuntime>,
}

#[derive(Debug, Default)]
pub struct EditBoxOverlayEntry {
    pub bg_sprite: Option<SpriteId>,
    pub text_sprite: Option<SpriteId>,
    pub text_image: Option<ImageHandle>,
    pub last_text: String,
    pub last_cursor_pos: usize,
    pub last_selection: Option<(usize, usize)>,
    pub last_composition_text: String,
    pub last_composition_cursor: Option<(usize, usize)>,
    pub last_composition_range: Option<(usize, usize)>,
    pub last_scroll_x_px: i32,
    pub last_caret_visible: bool,
    pub caret_blink_started_at: Option<Instant>,
    pub last_w: u32,
    pub last_h: u32,
    pub last_font_px: u32,
    pub last_focused: bool,
}

#[derive(Debug, Default)]
pub struct EditBoxOverlayRuntime {
    pub layer: Option<LayerId>,
    pub bg_image: Option<ImageHandle>,
    pub focused_bg_image: Option<ImageHandle>,
    pub entries: HashMap<(u32, usize), EditBoxOverlayEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MwndMessageButtonProjection {
    pub btn_no: i64,
    pub group_no: i64,
    pub action_no: i64,
    pub se_no: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MwndMessageButtonHit {
    pub form_id: u32,
    pub stage_idx: i64,
    pub mwnd_idx: usize,
    pub btn_no: i64,
    pub group_no: i64,
    pub action_no: i64,
    pub se_no: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MwndGlyphProjection {
    pub moji_type: i32,
    pub code: i32,
    pub ch: char,
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub color: (u8, u8, u8),
    pub shadow_color: (u8, u8, u8),
    pub fuchi_color: (u8, u8, u8),
    pub shadow_mode: i64,
    pub shadow: bool,
    pub fuchi: bool,
    pub bold: bool,
    pub reveal_index: usize,
    pub ruby: bool,
    pub appeared: bool,
    pub emoji_file: Option<String>,
    pub emoji_font_size: i32,
    pub message_button: Option<MwndMessageButtonProjection>,
}

#[derive(Debug, Default, Clone)]
pub struct MwndProjectionState {
    pub msg_waku_no: Option<i64>,
    pub bg_file: Option<String>,
    pub filter_file: Option<String>,
    pub filter_margin: Option<(i64, i64, i64, i64)>,
    pub filter_color: Option<(u8, u8, u8, u8)>,
    pub filter_config_color: bool,
    pub filter_config_tr: bool,
    pub name_bg_file: Option<String>,
    pub name_filter_file: Option<String>,
    pub name_filter_margin: Option<(i64, i64, i64, i64)>,
    pub name_filter_color: Option<(u8, u8, u8, u8)>,
    pub name_filter_config_color: bool,
    pub name_filter_config_tr: bool,
    pub name_waku_no: Option<i64>,
    pub name_waku_extend_type: i64,
    pub face_file: Option<String>,
    pub face_no: i64,
    pub rep_pos: Option<(i64, i64)>,
    pub window_pos: Option<(i64, i64)>,
    pub window_size: Option<(i64, i64)>,
    pub message_pos: Option<(i64, i64)>,
    pub message_margin: Option<(i64, i64, i64, i64)>,
    pub window_moji_cnt: Option<(i64, i64)>,
    pub moji_size: Option<i64>,
    pub moji_space: Option<(i64, i64)>,
    pub mwnd_extend_type: i64,
    pub moji_color: Option<i64>,
    pub shadow_color: Option<i64>,
    pub fuchi_color: Option<i64>,
    pub chara_moji_color: Option<i64>,
    pub chara_shadow_color: Option<i64>,
    pub chara_fuchi_color: Option<i64>,
    pub name_moji_color: Option<i64>,
    pub name_shadow_color: Option<i64>,
    pub name_fuchi_color: Option<i64>,
    pub resolved_msg_color: (u8, u8, u8),
    pub resolved_msg_shadow_color: (u8, u8, u8),
    pub resolved_msg_fuchi_color: Option<(u8, u8, u8)>,
    pub resolved_name_color: (u8, u8, u8),
    pub resolved_name_shadow_color: (u8, u8, u8),
    pub resolved_name_fuchi_color: Option<(u8, u8, u8)>,
    pub font_shadow_mode: i64,
    pub font_bold: bool,
    pub key_icon_file: Option<String>,
    pub key_icon_pat_cnt: i64,
    pub key_icon_speed: i64,
    pub page_icon_file: Option<String>,
    pub page_icon_pat_cnt: i64,
    pub page_icon_speed: i64,
    pub key_icon_appear: bool,
    pub key_icon_mode: i64,
    pub key_icon_pos: Option<(i64, i64)>,
    pub icon_pos_type: i64,
    pub icon_pos_base: i64,
    pub icon_pos: Option<(i64, i64, i64)>,
    pub slide_enabled: bool,
    pub slide_time: i64,
    pub vertical_writing: bool,
    pub name_text: String,
    pub name_appear: bool,
    pub name_extend_type: i64,
    pub name_window_align: i64,
    pub name_window_pos: (i64, i64),
    pub name_window_size: (i64, i64),
    pub name_window_rect: (i64, i64, i64, i64),
    pub name_message_pos: (i64, i64),
    pub name_message_pos_rep: (i64, i64),
    pub name_message_margin: (i64, i64, i64, i64),
    pub name_glyphs: Vec<MwndGlyphProjection>,
    pub msg_text: String,
    pub glyphs: Vec<MwndGlyphProjection>,
    pub open: bool,
    pub open_anime_type: i64,
    pub open_anime_time: i64,
    pub close_anime_type: i64,
    pub close_anime_time: i64,
    pub order: i64,
    pub layer: i64,
}

#[derive(Debug, Default)]
pub struct UiRuntime {
    pub(crate) layout_profile: crate::text_layout::TextLayoutProfile,
    pub mwnd: MwndRuntime,
    pub mwnd_instances: HashMap<(u32, i64, usize), Box<UiRuntime>>,
    pub primary_mwnd_key: Option<(u32, i64, usize)>,
    pub sys: SysOverlayRuntime,
    pub msg_back: MsgBackRuntime,
    pub editbox: EditBoxOverlayRuntime,
    text_color: (u8, u8, u8),
    shadow_color: (u8, u8, u8),
    fuchi_color: (u8, u8, u8),
    fuchi_enabled: bool,
    name_text_color: (u8, u8, u8),
    name_shadow_color: (u8, u8, u8),
    name_fuchi_color: (u8, u8, u8),
    name_fuchi_enabled: bool,
    font_shadow_mode: i64,
    font_bold: bool,
    font_paths: Vec<PathBuf>,
    font_scanned: bool,
    font_cache: FontCache,
}

impl UiRuntime {
    pub(crate) fn with_layout_profile(profile: crate::text_layout::TextLayoutProfile) -> Self {
        Self {
            layout_profile: profile,
            font_cache: FontCache::with_layout_profile(profile),
            ..Self::default()
        }
    }

    pub fn set_text_colors(&mut self, text_color: (u8, u8, u8), shadow_color: (u8, u8, u8)) {
        self.set_text_colors_full(text_color, shadow_color, None);
    }

    pub fn set_text_colors_full(
        &mut self,
        text_color: (u8, u8, u8),
        shadow_color: (u8, u8, u8),
        fuchi_color: Option<(u8, u8, u8)>,
    ) {
        self.set_mwnd_text_colors_full(
            text_color,
            shadow_color,
            fuchi_color,
            text_color,
            shadow_color,
            fuchi_color,
        );
    }

    pub fn set_mwnd_text_colors_full(
        &mut self,
        msg_text_color: (u8, u8, u8),
        msg_shadow_color: (u8, u8, u8),
        msg_fuchi_color: Option<(u8, u8, u8)>,
        name_text_color: (u8, u8, u8),
        name_shadow_color: (u8, u8, u8),
        name_fuchi_color: Option<(u8, u8, u8)>,
    ) {
        let msg_changed = self.text_color != msg_text_color
            || self.shadow_color != msg_shadow_color
            || self.fuchi_enabled != msg_fuchi_color.is_some()
            || msg_fuchi_color.is_some_and(|color| self.fuchi_color != color);
        let name_changed = self.name_text_color != name_text_color
            || self.name_shadow_color != name_shadow_color
            || self.name_fuchi_enabled != name_fuchi_color.is_some()
            || name_fuchi_color.is_some_and(|color| self.name_fuchi_color != color);
        self.text_color = msg_text_color;
        self.shadow_color = msg_shadow_color;
        self.fuchi_enabled = msg_fuchi_color.is_some();
        if let Some(color) = msg_fuchi_color {
            self.fuchi_color = color;
        }
        self.name_text_color = name_text_color;
        self.name_shadow_color = name_shadow_color;
        self.name_fuchi_enabled = name_fuchi_color.is_some();
        if let Some(color) = name_fuchi_color {
            self.name_fuchi_color = color;
        }
        self.mwnd.msg.text_dirty |= msg_changed;
        self.mwnd.name.text_dirty |= name_changed;
    }

    fn mwnd_message_text_style(&self) -> TextStyle {
        let (shadow, fuchi) = crate::text_render::font_shadow_mode_flags(self.font_shadow_mode);
        TextStyle {
            color: self.text_color,
            shadow_color: self.shadow_color,
            fuchi_color: self.fuchi_color,
            shadow_mode: self.font_shadow_mode,
            shadow,
            fuchi: fuchi && self.fuchi_enabled,
            bold: self.font_bold,
        }
    }

    fn mwnd_name_text_style(&self) -> TextStyle {
        let (shadow, fuchi) = crate::text_render::font_shadow_mode_flags(self.font_shadow_mode);
        TextStyle {
            color: self.name_text_color,
            shadow_color: self.name_shadow_color,
            fuchi_color: self.name_fuchi_color,
            shadow_mode: self.font_shadow_mode,
            shadow,
            fuchi: fuchi && self.name_fuchi_enabled,
            bold: self.font_bold,
        }
    }

    fn ensure_layer(
        layers: &mut crate::layer::LayerManager,
        want: &mut Option<LayerId>,
    ) -> LayerId {
        if let Some(id) = *want
            && layers.layer(id).is_some()
        {
            return id;
        }
        let id = layers.create_layer();
        *want = Some(id);
        id
    }

    fn ensure_msg_bg_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.waku.bg_sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.waku.bg_sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_msg_filter_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.waku.filter_sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.waku.filter_sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_name_bg_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.name.waku.bg_sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.name.waku.bg_sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_name_filter_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.name.waku.filter_sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.name.waku.filter_sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_msg_face_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.face.sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.face.sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_key_icon_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.mwnd.key_icon.sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.mwnd.key_icon.sprite = Some(sprite_id);
        sprite_id
    }

    fn ensure_text_sprite(
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
        slot: &mut Option<SpriteId>,
    ) -> SpriteId {
        if let Some(id) = *slot
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        *slot = Some(sprite_id);
        sprite_id
    }

    fn default_window_origin(
        screen_w: u32,
        screen_h: u32,
        window_w: u32,
        window_h: u32,
    ) -> (i32, i32) {
        let x = ((screen_w as i32 - window_w as i32) / 2).max(0);
        let y = (screen_h as i32 - window_h as i32).max(0);
        (x, y)
    }

    fn message_font_px(&self) -> u32 {
        self.mwnd.window.moji_size.unwrap_or(26).clamp(10, 96) as u32
    }

    fn name_font_px(&self) -> u32 {
        ((self.message_font_px() as f32) * 0.9)
            .round()
            .clamp(10.0, 72.0) as u32
    }

    fn base_padding(&self) -> i32 {
        ((self.message_font_px() as f32) * 0.75)
            .round()
            .clamp(12.0, 32.0) as i32
    }

    fn name_band_height(&self) -> i32 {
        if self.mwnd.name.text.as_deref().unwrap_or("").is_empty() {
            0
        } else {
            (self.name_font_px() as i32 + self.base_padding() / 2).max(20)
        }
    }

    fn estimated_text_extent(&self, text: &str, font_px: u32) -> (u32, u32) {
        let mut max_cols = 0u32;
        let mut lines = 0u32;
        for line in text.split('\n') {
            lines += 1;
            max_cols = max_cols.max(line.chars().count() as u32);
        }
        if lines == 0 {
            lines = 1;
        }
        let char_w = ((font_px as f32) * 0.58).round().max(1.0) as u32;
        let line_h = ((font_px as f32) * 1.35).round().max(1.0) as u32;
        (
            max_cols.max(1).saturating_mul(char_w),
            lines.saturating_mul(line_h),
        )
    }

    fn derive_window_size(&self, fallback_w: u32, fallback_h: u32) -> (u32, u32) {
        if let Some((ww, hh)) = self.mwnd.window.size {
            return (ww.max(1), hh.max(1));
        }
        if let Some((ww, hh)) = self.mwnd.waku.bg_size {
            return (ww.max(1), hh.max(1));
        }

        let font_px = self.message_font_px();
        let pad = self.base_padding().max(1) as u32;
        let name_h = self.name_band_height().max(0) as u32;
        let msg_text = self.mwnd.msg.text.as_deref().unwrap_or("");
        let (text_w, text_h) = self.estimated_text_extent(msg_text, font_px);

        let mut width = text_w.saturating_add(pad.saturating_mul(2));
        let mut height = text_h
            .saturating_add(name_h)
            .saturating_add(pad.saturating_mul(2));

        if let Some((cols, rows)) = self.mwnd.window.moji_cnt {
            let cols = cols.max(1) as u32;
            let rows = rows.max(1) as u32;
            let line_h = ((font_px as f32) * 1.35).round().max(1.0) as u32;
            width = width.max(
                cols.saturating_mul(font_px)
                    .saturating_add(pad.saturating_mul(2)),
            );
            height = height.max(
                rows.saturating_mul(line_h)
                    .saturating_add(name_h)
                    .saturating_add(pad.saturating_mul(2)),
            );
        }

        if self.mwnd.face.file.is_some() || self.mwnd.face.image.is_some() {
            width = width.saturating_add(self.face_reserved_width(UiRect::new(
                0,
                0,
                width.max(1),
                height.max(1),
            )) as u32);
        }

        (
            width.clamp(1, fallback_w.max(1)),
            height.clamp(1, fallback_h.max(1)),
        )
    }

    fn window_rect(&self, w: u32, h: u32) -> UiRect {
        let (ww, hh) = self.derive_window_size(w, h);
        let (mut x, mut y) = Self::default_window_origin(w, h, ww, hh);
        if let Some((px, py)) = self.mwnd.window.pos {
            x = px;
            y = py;
        }
        UiRect::new(x, y, ww, hh)
    }

    fn face_reserved_width(&self, rect: UiRect) -> i32 {
        if self.mwnd.face.image.is_none() && self.mwnd.face.file.is_none() {
            return 0;
        }
        let reserve = ((rect.h as f32) * 0.42).round() as i32;
        reserve.clamp(72, 260)
    }

    fn msg_rect(&self, w: u32, h: u32) -> (i32, i32, u32, u32) {
        let rect = self.window_rect(w, h);
        let pad = self.base_padding();
        let name_h = self.name_band_height();
        if self.mwnd.window.extend_type == 1 {
            let (l, t, r, b) = self.mwnd.window.message_margin.unwrap_or((20, 20, 20, 20));
            let x = rect.x + l as i32;
            let y = rect.y + t as i32;
            let width = (rect.w as i32 - l as i32 - r as i32).max(1) as u32;
            let height = (rect.h as i32 - t as i32 - b as i32).max(1) as u32;
            return (x, y, width, height);
        }

        let face_pad = if self.mwnd.face.file.is_some() || self.mwnd.face.image.is_some() {
            self.face_reserved_width(rect) + pad / 2
        } else {
            0
        };
        let fallback_x = rect.x + pad + face_pad;
        let fallback_y = rect.y + pad + name_h;
        let (x, y) = if let Some((mx, my)) = self.mwnd.window.message_pos {
            (rect.x + mx, rect.y + my)
        } else {
            (fallback_x, fallback_y)
        };

        if let Some((cols, rows)) = self.mwnd.window.moji_cnt {
            let font_px = self.message_font_px() as i32;
            let (space_x, space_y) = self.mwnd.window.moji_space.unwrap_or((-1, 10));
            let cols = cols.max(1) as i32;
            let rows = rows.max(1) as i32;
            let (width, height) = if self.mwnd.window.vertical_writing {
                (
                    (font_px * rows + space_y as i32 * (rows - 1)).max(font_px) as u32,
                    (font_px * cols + space_x as i32 * (cols - 1)).max(1) as u32,
                )
            } else {
                (
                    (font_px * cols + space_x as i32 * (cols - 1)).max(1) as u32,
                    (font_px * rows + space_y as i32 * (rows - 1)).max(font_px) as u32,
                )
            };
            return (x, y, width, height);
        }

        let (l, t, r, b) = self
            .mwnd
            .window
            .message_margin
            .unwrap_or((pad as i64, pad as i64, pad as i64, pad as i64));
        let right_pad = if self.mwnd.window.message_pos.is_some() {
            r as i32
        } else {
            l as i32
        };
        let bottom_pad = if self.mwnd.window.message_pos.is_some() {
            b as i32
        } else {
            t as i32
        };
        let width = (rect.x + rect.w as i32 - x - right_pad).max(1) as u32;
        let height = (rect.y + rect.h as i32 - y - bottom_pad).max(1) as u32;
        (x, y, width, height)
    }

    fn name_layout(&self, w: u32, h: u32) -> ((i32, i32, u32, u32), (i32, i32)) {
        // A fixed WAKU with a texture supplies its original dimensions.
        // An extendable WAKU uses the layout rectangle to construct its frame.
        let window = self.window_rect(w, h);
        let (left, top, right, bottom) = if self.mwnd.window.name_extend_type == 0
            && self.mwnd.name.waku_extend_type == 0
            && let Some((bg_w, bg_h)) = self.mwnd.name.waku.bg_size
            && bg_w > 0
            && bg_h > 0
        {
            let width = bg_w as i64;
            let height = bg_h as i64;
            let left = match self.mwnd.window.name_window_align {
                1 => -(width / 2),
                2 => -width,
                _ => 0,
            };
            (left, 0, left.saturating_add(width), height)
        } else {
            self.mwnd.window.name_window_rect
        };
        let width = right.saturating_sub(left).max(1) as u32;
        let height = bottom.saturating_sub(top).max(1) as u32;
        let base_x = window.x + self.mwnd.window.name_window_pos.0 as i32;
        let base_y = window.y + self.mwnd.window.name_window_pos.1 as i32;
        let frame_x = base_x.saturating_add(left as i32);
        let frame_y = base_y.saturating_add(top as i32);

        let (msg_x, msg_y) = if self.mwnd.window.name_extend_type == 1 {
            let (margin_left, margin_top, margin_right, _) = self.mwnd.window.name_message_margin;
            let x = match self.mwnd.window.name_window_align {
                1 => base_x,
                2 => base_x.saturating_sub(margin_right as i32),
                _ => base_x.saturating_add(margin_left as i32),
            }
            .saturating_add(self.mwnd.window.name_message_pos_rep.0 as i32);
            let y = base_y
                .saturating_add(margin_top as i32)
                .saturating_add(self.mwnd.window.name_message_pos_rep.1 as i32);
            (x, y)
        } else {
            let x = match self.mwnd.window.name_window_align {
                1 => base_x,
                2 => base_x.saturating_sub(self.mwnd.window.name_message_pos.0 as i32),
                _ => base_x.saturating_add(self.mwnd.window.name_message_pos.0 as i32),
            }
            .saturating_add(self.mwnd.window.name_message_pos_rep.0 as i32);
            let y = base_y
                .saturating_add(self.mwnd.window.name_message_pos.1 as i32)
                .saturating_add(self.mwnd.window.name_message_pos_rep.1 as i32);
            (x, y)
        };

        ((frame_x, frame_y, width, height), (msg_x, msg_y))
    }

    fn face_rect(&self, w: u32, h: u32) -> UiRect {
        let rect = self.window_rect(w, h);
        let pad = self.base_padding();
        let reserve_w = self.face_reserved_width(rect).max(1) as u32;
        let max_h = (rect.h as i32 - pad * 2).max(1) as u32;
        let fw = reserve_w;
        let fh = reserve_w.min(max_h);
        let (mut x, mut y) = (rect.x + pad, rect.y + rect.h as i32 - fh as i32 - pad);
        if let Some((rx, ry)) = self.mwnd.face.rep_pos {
            x = rect.x + rx as i32;
            y = rect.y + ry as i32;
        }
        UiRect::new(x, y, fw, fh)
    }

    fn key_icon_rect(&self, w: u32, h: u32) -> Option<UiRect> {
        let rect = self.window_rect(w, h);
        let (iw, ih) = self.mwnd.key_icon.size?;
        let (ix, iy, _iz) = self.mwnd.key_icon.icon_pos;
        let x;
        let y;
        if self.mwnd.key_icon.icon_pos_type == 0 {
            match self.mwnd.key_icon.icon_pos_base {
                1 => {
                    x = rect.x + rect.w as i32 - ix as i32 - iw as i32;
                    y = rect.y + iy as i32;
                }
                2 => {
                    x = rect.x + ix as i32;
                    y = rect.y + rect.h as i32 - iy as i32 - ih as i32;
                }
                3 => {
                    x = rect.x + rect.w as i32 - ix as i32 - iw as i32;
                    y = rect.y + rect.h as i32 - iy as i32 - ih as i32;
                }
                _ => {
                    x = rect.x + ix as i32;
                    y = rect.y + iy as i32;
                }
            }
        } else {
            x = rect.x + ix as i32;
            y = rect.y + iy as i32;
        }
        Some(UiRect::new(x, y, iw, ih))
    }

    fn message_has_text(&self) -> bool {
        self.mwnd
            .msg
            .text
            .as_deref()
            .unwrap_or("")
            .chars()
            .next()
            .is_some()
    }

    fn message_reveal_len(&self) -> usize {
        if self.layout_profile == crate::text_layout::TextLayoutProfile::UnicodeCells {
            self.mwnd
                .msg
                .glyphs
                .iter()
                .filter(|g| !g.ruby)
                .map(|g| g.reveal_index)
                .max()
                .unwrap_or_else(|| {
                    self.layout_profile
                        .chars(self.mwnd.msg.text.as_deref().unwrap_or(""))
                        .iter()
                        .filter(|c| c.cluster_start)
                        .count()
                })
        } else {
            self.mwnd.msg.text.as_deref().unwrap_or("").chars().count()
        }
    }

    fn message_fully_revealed(&self) -> bool {
        let total = self.message_reveal_len();
        total == 0 || self.mwnd.msg.visible_chars >= total
    }

    fn begin_message_window_anim(
        &mut self,
        target_visible: bool,
        anime_type: i64,
        duration_ms: u64,
        clear_on_close: bool,
    ) {
        let current = self.mwnd.anim.progress;
        self.mwnd.anim.target_visible = target_visible;
        self.mwnd.anim.anim_type = anime_type;
        self.mwnd.anim.clear_text_on_close_end = clear_on_close;
        if duration_ms == 0 {
            self.mwnd.anim.progress = if target_visible { 1.0 } else { 0.0 };
            self.mwnd.anim.from = self.mwnd.anim.progress;
            self.mwnd.anim.to = self.mwnd.anim.progress;
            self.mwnd.anim.started_at = None;
            self.mwnd.anim.duration_ms = 0;
            self.mwnd.anim.visible = target_visible;
            if !target_visible && clear_on_close {
                self.mwnd.anim.clear_text_on_close_end = false;
                self.clear_message();
                self.clear_name();
            }
            return;
        }
        self.mwnd.anim.visible = true;
        self.mwnd.anim.from = current;
        self.mwnd.anim.to = if target_visible { 1.0 } else { 0.0 };
        self.mwnd.anim.started_at = Some(Instant::now());
        self.mwnd.anim.duration_ms = duration_ms;
    }

    fn update_message_window_anim(&mut self) {
        let Some(start) = self.mwnd.anim.started_at else {
            self.mwnd.anim.visible = self.mwnd.anim.progress > 0.0 && self.mwnd.anim.target_visible;
            return;
        };
        let dur = self.mwnd.anim.duration_ms.max(1);
        let t = (start.elapsed().as_secs_f32() / (dur as f32 / 1000.0)).clamp(0.0, 1.0);
        self.mwnd.anim.progress =
            self.mwnd.anim.from + (self.mwnd.anim.to - self.mwnd.anim.from) * t;
        self.mwnd.anim.visible = self.mwnd.anim.progress > 0.0;
        if t >= 1.0 {
            self.mwnd.anim.started_at = None;
            self.mwnd.anim.progress = self.mwnd.anim.to;
            self.mwnd.anim.visible = self.mwnd.anim.target_visible;
            if !self.mwnd.anim.target_visible && self.mwnd.anim.clear_text_on_close_end {
                self.mwnd.anim.clear_text_on_close_end = false;
                self.clear_message();
                self.clear_name();
            }
        }
    }

    fn resolve_mwnd_anim_type(
        &self,
        anime_type: i64,
        rect: UiRect,
        screen_w: u32,
        screen_h: u32,
    ) -> i64 {
        match anime_type {
            6 => {
                let up = rect.y + rect.h as i32;
                let down = screen_h as i32 - rect.y;
                if up <= down { 2 } else { 3 }
            }
            7 => {
                let left = rect.x + rect.w as i32;
                let right = screen_w as i32 - rect.x;
                if left <= right { 4 } else { 5 }
            }
            8 => {
                let up = rect.y + rect.h as i32;
                let down = screen_h as i32 - rect.y;
                let left = rect.x + rect.w as i32;
                let right = screen_w as i32 - rect.x;
                let (ud_ty, ud_len) = if up <= down { (2, up) } else { (3, down) };
                let (lr_ty, lr_len) = if left <= right { (4, left) } else { (5, right) };
                if ud_len <= lr_len { ud_ty } else { lr_ty }
            }
            _ => anime_type,
        }
    }

    fn current_window_anim(&self, rect: UiRect, screen_w: u32, screen_h: u32) -> UiWindowAnim {
        let p = self.mwnd.anim.progress.clamp(0.0, 1.0);
        let ty = self.resolve_mwnd_anim_type(self.mwnd.anim.anim_type, rect, screen_w, screen_h);
        let mut dx = 0.0f32;
        let mut dy = 0.0f32;
        let mut scale_x = 1.0f32;
        let mut scale_y = 1.0f32;
        let mut rotate_deg = 0.0f32;
        let mut alpha = if p <= 0.0 { 0.0 } else { 255.0 };
        let mut pivot_abs_x = rect.x as f32 + rect.w as f32 * 0.5;
        let mut pivot_abs_y = rect.y as f32 + rect.h as f32 * 0.5;

        let ease = p * p * (3.0 - 2.0 * p);
        let fade_alpha = |t: f32| -> f32 {
            if t <= 0.0 {
                0.0
            } else {
                (255.0 * t).clamp(0.0, 255.0)
            }
        };
        let slide_from = |start: f32, t: f32| -> f32 { start * (1.0 - t) };
        let scale_from = |start: f32, t: f32| -> f32 { start + (1.0 - start) * t };
        let resolve_anchor = |axis: char, center_code: i32| -> f32 {
            match (axis, center_code) {
                ('x', 0) => rect.x as f32 + rect.w as f32 * 0.5,
                ('x', 1) => rect.x as f32,
                ('x', 2) => rect.x as f32 + rect.w as f32,
                ('x', 3) => -(screen_w as f32) / 16.0,
                ('x', 4) => screen_w as f32 + (screen_w as f32) / 16.0,
                ('y', 0) => rect.y as f32 + rect.h as f32 * 0.5,
                ('y', 1) => rect.y as f32,
                ('y', 2) => rect.y as f32 + rect.h as f32,
                ('y', 3) => -(screen_h as f32) / 16.0,
                ('y', 4) => screen_h as f32 + (screen_h as f32) / 16.0,
                _ => 0.0,
            }
        };

        match ty {
            0 => {}
            1 => {
                alpha = fade_alpha(ease);
            }
            2 => {
                dy = slide_from(-(rect.y + rect.h as i32) as f32, ease);
                alpha = fade_alpha(ease);
            }
            3 => {
                dy = slide_from((screen_h as i32 - rect.y) as f32, ease);
                alpha = fade_alpha(ease);
            }
            4 => {
                dx = slide_from(-(rect.x + rect.w as i32) as f32, ease);
                alpha = fade_alpha(ease);
            }
            5 => {
                dx = slide_from((screen_w as i32 - rect.x) as f32, ease);
                alpha = fade_alpha(ease);
            }
            9..=48 => {
                alpha = fade_alpha(ease * (224.0 / 255.0) + p * (31.0 / 255.0));
                let (mut ud_mod, mut ud_center, mut lr_mod, mut lr_center, mut rotate_cnt) =
                    (0, 0, 0, 0, 0);
                match ty {
                    9 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                    }
                    10 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                    }
                    11 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                    }
                    12 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                    }
                    13 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                    }
                    14 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                    }
                    15 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    16 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    17 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 1;
                    }
                    18 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 2;
                    }
                    19 => {
                        ud_mod = 2;
                        ud_center = 1;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    20 => {
                        ud_mod = 2;
                        ud_center = 2;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    21 => {
                        ud_mod = 2;
                        ud_center = 1;
                        lr_mod = 2;
                        lr_center = 1;
                    }
                    22 => {
                        ud_mod = 2;
                        ud_center = 1;
                        lr_mod = 2;
                        lr_center = 2;
                    }
                    23 => {
                        ud_mod = 2;
                        ud_center = 2;
                        lr_mod = 2;
                        lr_center = 1;
                    }
                    24 => {
                        ud_mod = 2;
                        ud_center = 2;
                        lr_mod = 2;
                        lr_center = 2;
                    }
                    25 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 3;
                    }
                    26 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 4;
                    }
                    27 => {
                        ud_mod = 2;
                        ud_center = 3;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    28 => {
                        ud_mod = 2;
                        ud_center = 4;
                        lr_mod = 0;
                        lr_center = 0;
                    }
                    29 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = -4;
                    }
                    30 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = 4;
                    }
                    31 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = -8;
                    }
                    32 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = 8;
                    }
                    33 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                        rotate_cnt = -4;
                    }
                    34 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                        rotate_cnt = 4;
                    }
                    35 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                        rotate_cnt = -8;
                    }
                    36 => {
                        ud_mod = 1;
                        ud_center = 0;
                        lr_mod = 1;
                        lr_center = 0;
                        rotate_cnt = 8;
                    }
                    37 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = -4;
                    }
                    38 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = 4;
                    }
                    39 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = -4;
                    }
                    40 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = 4;
                    }
                    41 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = -2;
                    }
                    42 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = 2;
                    }
                    43 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = -2;
                    }
                    44 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = 2;
                    }
                    45 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = -1;
                    }
                    46 => {
                        ud_mod = 2;
                        ud_center = 0;
                        lr_mod = 0;
                        lr_center = 0;
                        rotate_cnt = 1;
                    }
                    47 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = -1;
                    }
                    48 => {
                        ud_mod = 0;
                        ud_center = 0;
                        lr_mod = 2;
                        lr_center = 0;
                        rotate_cnt = 1;
                    }
                    _ => {}
                }
                if ud_mod != 0 {
                    pivot_abs_y = resolve_anchor('y', ud_center);
                    let start = if ud_mod == 1 { 3.0 } else { 0.0 };
                    scale_y = scale_from(start, ease);
                }
                if lr_mod != 0 {
                    pivot_abs_x = resolve_anchor('x', lr_center);
                    let start = if lr_mod == 1 { 3.0 } else { 0.0 };
                    scale_x = scale_from(start, ease);
                }
                if rotate_cnt != 0 {
                    rotate_deg = (rotate_cnt as f32 * 90.0) * (1.0 - ease);
                }
            }
            99 => {
                dx = ((1.0 - ease) * 800.0).round();
            }
            _ => {
                alpha = fade_alpha(p);
            }
        }

        UiWindowAnim {
            dx: dx.round() as i32,
            dy: dy.round() as i32,
            scale_x: scale_x.clamp(0.001, 8.0),
            scale_y: scale_y.clamp(0.001, 8.0),
            rotate: rotate_deg.to_radians(),
            alpha: alpha.round().clamp(0.0, 255.0) as u8,
            pivot_abs_x: pivot_abs_x + dx,
            pivot_abs_y: pivot_abs_y + dy,
        }
    }

    pub fn current_mwnd_window_render_state(
        &self,
        screen_w: u32,
        screen_h: u32,
    ) -> Option<MwndWindowRenderState> {
        if !self.mwnd.projection_active && !self.mwnd.anim.visible {
            return None;
        }
        let rect = self.window_rect(screen_w, screen_h);
        let anim = self.current_window_anim(rect, screen_w, screen_h);
        Some(MwndWindowRenderState {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            dx: anim.dx,
            dy: anim.dy,
            scale_x: anim.scale_x,
            scale_y: anim.scale_y,
            rotate: anim.rotate,
            alpha: anim.alpha,
            pivot_abs_x: anim.pivot_abs_x,
            pivot_abs_y: anim.pivot_abs_y,
        })
    }

    fn current_slide_offset_px(&self) -> i32 {
        if !self.mwnd.msg.slide_enabled {
            return 0;
        }
        let Some(start) = self.mwnd.msg.slide_started_at else {
            return 0;
        };
        let dur = self.mwnd.msg.slide_time_ms.max(1);
        let t = (start.elapsed().as_secs_f32() / (dur as f32 / 1000.0)).clamp(0.0, 1.0);
        ((1.0 - t) * 36.0).round() as i32
    }

    /// Ensure fixed UI sprites exist and are laid out for the given screen size.
    pub fn sync_layout(&mut self, layers: &mut crate::layer::LayerManager, w: u32, h: u32) {
        if !self.mwnd.projection_active && !self.mwnd.anim.visible {
            return;
        }
        let ui_layer = Self::ensure_layer(layers, &mut self.mwnd.layer);
        let bg_sprite = self.ensure_msg_bg_sprite(layers, ui_layer);
        let filter_sprite = self.ensure_msg_filter_sprite(layers, ui_layer);
        let name_filter_sprite = self.ensure_name_filter_sprite(layers, ui_layer);
        let name_bg_sprite = self.ensure_name_bg_sprite(layers, ui_layer);
        let face_sprite = self.ensure_msg_face_sprite(layers, ui_layer);
        let key_icon_sprite = self.ensure_key_icon_sprite(layers, ui_layer);
        let msg_shadow_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.msg.shadow_sprite);
        let msg_fuchi_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.msg.fuchi_sprite);
        let msg_text_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.msg.text_sprite);
        let name_shadow_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.name.shadow_sprite);
        let name_fuchi_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.name.fuchi_sprite);
        let name_text_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.mwnd.name.text_sprite);

        let rect = self.window_rect(w, h);
        let anim = self.current_window_anim(rect, w, h);
        let apply_anim = |s: &mut crate::layer::Sprite, base_x: i32, base_y: i32, order: i32| {
            s.fit = SpriteFit::PixelRect;
            s.x = base_x + anim.dx;
            s.y = base_y + anim.dy;
            s.order = order;
            s.scale_x = anim.scale_x;
            s.scale_y = anim.scale_y;
            s.rotate = anim.rotate;
            s.pivot_x = anim.pivot_abs_x - s.x as f32;
            s.pivot_y = anim.pivot_abs_y - s.y as f32;
        };

        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(bg_sprite))
        {
            // C_elm_mwnd_waku::frame fits both textured layers to their
            // own texture. WINDOW_SIZE is not a request to stretch the G00
            // cut, which can be cropped and carry a nonzero origin.
            s.size_mode = if self.mwnd.waku.bg_image.is_some() {
                SpriteSizeMode::Intrinsic
            } else {
                SpriteSizeMode::Explicit {
                    width: rect.w,
                    height: rect.h,
                }
            };
            let (cx, cy) = self.mwnd.waku.bg_center;
            apply_anim(s, rect.x - cx, rect.y - cy, 1_000_000);
        }

        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(filter_sprite))
        {
            let (ml, mt, mr, mb) = self.mwnd.waku.filter_margin;
            let (cx, cy) = self.mwnd.waku.filter_center;
            let fx = rect.x + ml as i32 - cx;
            let fy = rect.y + mt as i32 - cy;
            if self.mwnd.waku.filter_image.is_some() {
                s.size_mode = SpriteSizeMode::Intrinsic;
            } else {
                let width = (rect.w as i64 - ml - mr).max(1) as u32;
                let height = (rect.h as i64 - mt - mb).max(1) as u32;
                s.size_mode = SpriteSizeMode::Explicit { width, height };
            }
            apply_anim(s, fx, fy, 1_000_005);
        }

        let face_rect = self.face_rect(w, h);
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(face_sprite))
        {
            s.size_mode = SpriteSizeMode::Explicit {
                width: face_rect.w,
                height: face_rect.h,
            };
            apply_anim(
                s,
                face_rect.x,
                face_rect.y + self.current_slide_offset_px() / 3,
                1_000_008,
            );
        }

        let (mx, my, mw, mh) = self.msg_rect(w, h);
        let slide_offset = self.current_slide_offset_px();
        let msg_x = mx + slide_offset + self.mwnd.msg.glyph_offset.0;
        let msg_y = my + self.mwnd.msg.glyph_offset.1;
        for (sprite_id, image, order) in [
            (
                msg_shadow_sprite,
                self.mwnd.msg.shadow_image.clone(),
                1_000_010,
            ),
            (
                msg_fuchi_sprite,
                self.mwnd.msg.fuchi_image.clone(),
                1_000_011,
            ),
            (msg_text_sprite, self.mwnd.msg.text_image.clone(), 1_000_012),
        ] {
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.size_mode = if image.is_some() {
                    SpriteSizeMode::Intrinsic
                } else {
                    SpriteSizeMode::Explicit {
                        width: mw,
                        height: mh,
                    }
                };
                apply_anim(s, msg_x, msg_y, order);
            }
        }

        for runtime_idx in 0..self.mwnd.msg.glyph_layers.len() {
            let source_index = self.mwnd.msg.glyph_layers[runtime_idx].source_index;
            let glyph = source_index
                .and_then(|idx| self.mwnd.msg.glyphs.get(idx))
                .cloned();
            let runtime = &mut self.mwnd.msg.glyph_layers[runtime_idx];
            let shadow_sprite =
                Self::ensure_text_sprite(layers, ui_layer, &mut runtime.shadow_sprite);
            let fuchi_sprite =
                Self::ensure_text_sprite(layers, ui_layer, &mut runtime.fuchi_sprite);
            let body_sprite = Self::ensure_text_sprite(layers, ui_layer, &mut runtime.body_sprite);
            let Some(glyph) = glyph else {
                continue;
            };
            for (sprite_id, image, offset, order) in [
                (
                    shadow_sprite,
                    runtime.shadow_image.clone(),
                    runtime.shadow_offset,
                    1_000_010,
                ),
                (
                    fuchi_sprite,
                    runtime.fuchi_image.clone(),
                    runtime.fuchi_offset,
                    1_000_011,
                ),
                (
                    body_sprite,
                    runtime.body_image.clone(),
                    runtime.body_offset,
                    1_000_012,
                ),
            ] {
                if let Some(sprite) = layers
                    .layer_mut(ui_layer)
                    .and_then(|layer| layer.sprite_mut(sprite_id))
                {
                    sprite.size_mode = if image.is_some() {
                        SpriteSizeMode::Intrinsic
                    } else {
                        SpriteSizeMode::Explicit {
                            width: 1,
                            height: 1,
                        }
                    };
                    apply_anim(
                        sprite,
                        mx + glyph.x + slide_offset + offset.0,
                        my + glyph.y + offset.1,
                        order,
                    );
                }
            }
        }

        for (idx, glyph) in self.mwnd.msg.glyphs.iter().enumerate() {
            if glyph.moji_type == 0 {
                continue;
            }
            if self.mwnd.msg.emoji.len() <= idx {
                self.mwnd
                    .msg
                    .emoji
                    .resize_with(idx + 1, MwndEmojiRuntime::default);
            }
            let runtime = &mut self.mwnd.msg.emoji[idx];
            let sprite_id = Self::ensure_text_sprite(layers, ui_layer, &mut runtime.sprite);
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.size_mode = SpriteSizeMode::Explicit {
                    width: glyph.size.max(1) as u32,
                    height: glyph.size.max(1) as u32,
                };
                apply_anim(s, mx + glyph.x + slide_offset, my + glyph.y, 1_000_013);
                if glyph.moji_type == 1 {
                    s.color_rate = 0;
                    s.color_r = 0;
                    s.color_g = 0;
                    s.color_b = 0;
                } else {
                    s.color_rate = 255;
                    s.color_r = glyph.color.0;
                    s.color_g = glyph.color.1;
                    s.color_b = glyph.color.2;
                }
            }
        }

        let ((nwx, nwy, nw, nh), (nx, ny)) = self.name_layout(w, h);
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(name_bg_sprite))
        {
            s.size_mode = if self.mwnd.name.waku.bg_image.is_some() {
                SpriteSizeMode::Intrinsic
            } else {
                SpriteSizeMode::Explicit {
                    width: nw.max(1),
                    height: nh.max(1),
                }
            };
            let (cx, cy) = self.mwnd.name.waku.bg_center;
            apply_anim(s, nwx - cx, nwy - cy, 1_000_018);
        }
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(name_filter_sprite))
        {
            let (ml, mt, mr, mb) = self.mwnd.name.waku.filter_margin;
            let (cx, cy) = self.mwnd.name.waku.filter_center;
            let fx = nwx.saturating_add(ml as i32).saturating_sub(cx);
            let fy = nwy.saturating_add(mt as i32).saturating_sub(cy);
            if self.mwnd.name.waku.filter_image.is_some() {
                s.size_mode = SpriteSizeMode::Intrinsic;
            } else {
                let width = (nw as i64 - ml - mr).max(1) as u32;
                let height = (nh as i64 - mt - mb).max(1) as u32;
                s.size_mode = SpriteSizeMode::Explicit { width, height };
            }
            apply_anim(s, fx, fy, 1_000_017);
        }
        for (sprite_id, image, order) in [
            (
                name_shadow_sprite,
                self.mwnd.name.shadow_image.clone(),
                1_000_020,
            ),
            (
                name_fuchi_sprite,
                self.mwnd.name.fuchi_image.clone(),
                1_000_021,
            ),
            (
                name_text_sprite,
                self.mwnd.name.text_image.clone(),
                1_000_022,
            ),
        ] {
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.size_mode = if image.is_some() {
                    SpriteSizeMode::Intrinsic
                } else {
                    SpriteSizeMode::Explicit {
                        width: nw,
                        height: nh,
                    }
                };
                apply_anim(s, nx, ny, order);
            }
        }

        for runtime_idx in 0..self.mwnd.name.glyph_layers.len() {
            let source_index = self.mwnd.name.glyph_layers[runtime_idx].source_index;
            let glyph = source_index
                .and_then(|idx| self.mwnd.name.glyphs.get(idx))
                .cloned();
            let runtime = &mut self.mwnd.name.glyph_layers[runtime_idx];
            let shadow_sprite =
                Self::ensure_text_sprite(layers, ui_layer, &mut runtime.shadow_sprite);
            let fuchi_sprite =
                Self::ensure_text_sprite(layers, ui_layer, &mut runtime.fuchi_sprite);
            let body_sprite = Self::ensure_text_sprite(layers, ui_layer, &mut runtime.body_sprite);
            let Some(glyph) = glyph else {
                continue;
            };
            for (sprite_id, image, offset, order) in [
                (
                    shadow_sprite,
                    runtime.shadow_image.clone(),
                    runtime.shadow_offset,
                    1_000_020,
                ),
                (
                    fuchi_sprite,
                    runtime.fuchi_image.clone(),
                    runtime.fuchi_offset,
                    1_000_021,
                ),
                (
                    body_sprite,
                    runtime.body_image.clone(),
                    runtime.body_offset,
                    1_000_022,
                ),
            ] {
                if let Some(sprite) = layers
                    .layer_mut(ui_layer)
                    .and_then(|layer| layer.sprite_mut(sprite_id))
                {
                    sprite.size_mode = if image.is_some() {
                        SpriteSizeMode::Intrinsic
                    } else {
                        SpriteSizeMode::Explicit {
                            width: 1,
                            height: 1,
                        }
                    };
                    apply_anim(
                        sprite,
                        nx + glyph.x + offset.0,
                        ny + glyph.y + offset.1,
                        order,
                    );
                }
            }
        }

        if let Some(icon_rect) = self.key_icon_rect(w, h)
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(key_icon_sprite))
        {
            s.size_mode = SpriteSizeMode::Intrinsic;
            apply_anim(s, icon_rect.x, icon_rect.y, 1_000_030);
        }
    }

    /// Called once per frame to update UI and apply visibility.
    pub fn tick(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
        w: u32,
        h: u32,
        script: &ScriptRuntimeState,
        syscom: &SyscomRuntimeState,
        editbox_lists: &HashMap<u32, EditBoxListState>,
        focused_editbox: Option<(u32, usize)>,
    ) {
        self.tick_mwnd_only(layers, images, project_dir, w, h, script, syscom);
        self.tick_additional_mwnds(layers, images, project_dir, w, h, script, syscom);
        self.sync_sys_overlay(layers, images, w, h);
        self.sync_msg_back_ui(layers, images, project_dir);
        self.sync_editbox_overlay(layers, images, editbox_lists, focused_editbox);

        if let Some(ui_layer) = self.mwnd.layer {
            if let Some(sys_bg) = self.sys.bg_sprite
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sys_bg))
            {
                s.visible = self.sys.active;
                if let Some(ref img) = self.sys.bg_image {
                    s.image_id = Some(img.clone());
                }
            }
            if let Some(sys_text) = self.sys.text_sprite
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sys_text))
            {
                s.visible = self.sys.active && self.sys.text_image.is_some();
                s.image_id = self.sys.text_image.clone();
            }
        }
    }

    fn tick_mwnd_only(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
        w: u32,
        h: u32,
        script: &ScriptRuntimeState,
        syscom: &SyscomRuntimeState,
    ) {
        self.update_message_window_anim();
        self.scan_font_dir(project_dir);
        let font_name = if script.font_name.is_empty() {
            syscom.original_config.font_name.as_str()
        } else {
            script.font_name.as_str()
        };
        let normalized_font_name = crate::text_render::normalized_font_name(font_name);
        let request_changed = self.font_cache.requested_name() != normalized_font_name.as_str();
        let _ = self
            .font_cache
            .load_for_project_named(project_dir, font_name);
        if request_changed {
            // The original clears G_moji_manager when the effective font
            // changes.  This UI path is atlas-like, so invalidate its baked
            // images at the same boundary.
            self.mwnd.msg.text_dirty = true;
            self.mwnd.name.text_dirty = true;
        }
        self.refresh_waku_images(images, project_dir);
        self.refresh_face_image(images, project_dir);
        self.refresh_key_icon_image(images, project_dir);
        self.refresh_emoji_images(images, project_dir);
        self.update_message_reveal(script, syscom);
        self.refresh_text_images(images, w, h);
        self.sync_layout(layers, w, h);

        let Some(ui_layer) = self.mwnd.layer else {
            return;
        };
        let Some(bg_sprite) = self.mwnd.waku.bg_sprite else {
            return;
        };
        let mwnd_hidden =
            script.mwnd_disp_off_flag || syscom.hide_mwnd.onoff || syscom.msg_back_open;
        let mwnd_visible = self.mwnd.anim.visible && !mwnd_hidden;
        let mwnd_waku_visible =
            mwnd_visible && (!self.mwnd.projection_active || self.mwnd.waku_active);
        let anim_alpha = self.current_window_anim(self.window_rect(w, h), w, h).alpha;

        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(bg_sprite))
        {
            s.visible = mwnd_waku_visible && self.mwnd.waku.bg_image.is_some();
            s.alpha = anim_alpha;
            s.image_id = self.mwnd.waku.bg_image.clone();
        }

        if let Some(sprite_id) = self.mwnd.waku.filter_sprite
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
        {
            let image_id = self.mwnd.waku.filter_image.clone().or(self
                .mwnd
                .waku
                .solid_filter_image
                .clone());
            s.visible = mwnd_waku_visible && image_id.is_some();
            s.image_id = image_id;
            const GET_FILTER_COLOR_R: i32 = 84;
            const GET_FILTER_COLOR_G: i32 = 91;
            const GET_FILTER_COLOR_B: i32 = 92;
            const GET_FILTER_COLOR_A: i32 = 93;
            let cfg = &syscom.config_int;
            let (_, _, _, filter_a) = self.mwnd.waku.filter_color;
            let has_filter_texture = self.mwnd.waku.filter_image.is_some();
            let base_tr = if has_filter_texture { 255 } else { filter_a };
            s.alpha = anim_alpha;
            s.tr = if self.mwnd.waku.filter_config_tr {
                let cfg_a = cfg
                    .get(&GET_FILTER_COLOR_A)
                    .copied()
                    .unwrap_or(128)
                    .clamp(0, 255) as u16;
                ((u16::from(base_tr) * cfg_a) / 255) as u8
            } else {
                base_tr
            };
            s.color_rate = 0;
            s.color_r = 255;
            s.color_g = 255;
            s.color_b = 255;
            s.mask_mode = 0;
            if self.mwnd.waku.filter_config_color {
                s.color_add_r = cfg
                    .get(&GET_FILTER_COLOR_R)
                    .copied()
                    .unwrap_or(0)
                    .clamp(0, 255) as u8;
                s.color_add_g = cfg
                    .get(&GET_FILTER_COLOR_G)
                    .copied()
                    .unwrap_or(0)
                    .clamp(0, 255) as u8;
                s.color_add_b = cfg
                    .get(&GET_FILTER_COLOR_B)
                    .copied()
                    .unwrap_or(0)
                    .clamp(0, 255) as u8;
            } else {
                s.color_add_r = 0;
                s.color_add_g = 0;
                s.color_add_b = 0;
            }
        }

        if let Some(sprite_id) = self.mwnd.face.sprite
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
        {
            // Projected Siglus MWND faces are rendered by the native face OBJECT list.
            // The legacy fixed-size UI face sprite is only a fallback for non-projected
            // message windows; drawing both duplicates the same composed G00 and squashes
            // the full character image into the portrait rectangle.
            s.visible =
                !self.mwnd.projection_active && mwnd_visible && self.mwnd.face.image.is_some();
            s.image_id = self.mwnd.face.image.clone();
            s.alpha = anim_alpha;
        }
        let msg_has_glyph_sprites = self
            .mwnd
            .msg
            .glyph_layers
            .iter()
            .any(|runtime| runtime.source_index.is_some());
        for (sprite_id, image) in [
            (
                self.mwnd.msg.shadow_sprite,
                self.mwnd.msg.shadow_image.clone(),
            ),
            (
                self.mwnd.msg.fuchi_sprite,
                self.mwnd.msg.fuchi_image.clone(),
            ),
            (self.mwnd.msg.text_sprite, self.mwnd.msg.text_image.clone()),
        ] {
            if let Some(sprite_id) = sprite_id
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = mwnd_visible && !msg_has_glyph_sprites && image.is_some();
                s.image_id = image;
                s.alpha = anim_alpha;
            }
        }

        let visible = self.mwnd.msg.visible_chars;
        for runtime in &self.mwnd.msg.glyph_layers {
            let glyph_visible = runtime
                .source_index
                .and_then(|idx| self.mwnd.msg.glyphs.get(idx))
                .map(|glyph| glyph.appeared || glyph.reveal_index <= visible)
                .unwrap_or(false);
            for (sprite_id, image) in [
                (runtime.shadow_sprite, runtime.shadow_image.clone()),
                (runtime.fuchi_sprite, runtime.fuchi_image.clone()),
                (runtime.body_sprite, runtime.body_image.clone()),
            ] {
                let Some(sprite_id) = sprite_id else {
                    continue;
                };
                if let Some(sprite) = layers
                    .layer_mut(ui_layer)
                    .and_then(|layer| layer.sprite_mut(sprite_id))
                {
                    sprite.visible = mwnd_visible && glyph_visible && image.is_some();
                    sprite.image_id = image;
                    sprite.alpha = anim_alpha;
                }
            }
        }

        for (idx, runtime) in self.mwnd.msg.emoji.iter().enumerate() {
            let Some(sprite_id) = runtime.sprite else {
                continue;
            };
            let glyph_visible = self
                .mwnd
                .msg
                .glyphs
                .get(idx)
                .map(|g| g.moji_type != 0 && (g.appeared || g.reveal_index <= visible))
                .unwrap_or(false);
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = mwnd_visible && glyph_visible && runtime.image.is_some();
                s.image_id = runtime.image.clone();
                s.alpha = anim_alpha;
            }
        }
        let name_has_glyph_sprites = self
            .mwnd
            .name
            .glyph_layers
            .iter()
            .any(|runtime| runtime.source_index.is_some());
        let name_visible = mwnd_visible && (!self.mwnd.projection_active || self.mwnd.name.appear);
        for (sprite_id, image) in [
            (
                self.mwnd.name.shadow_sprite,
                self.mwnd.name.shadow_image.clone(),
            ),
            (
                self.mwnd.name.fuchi_sprite,
                self.mwnd.name.fuchi_image.clone(),
            ),
            (
                self.mwnd.name.text_sprite,
                self.mwnd.name.text_image.clone(),
            ),
        ] {
            if let Some(sprite_id) = sprite_id
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = name_visible && !name_has_glyph_sprites && image.is_some();
                s.image_id = image;
                s.alpha = anim_alpha;
            }
        }
        for runtime in &self.mwnd.name.glyph_layers {
            let glyph_visible = runtime.source_index.is_some();
            for (sprite_id, image) in [
                (runtime.shadow_sprite, runtime.shadow_image.clone()),
                (runtime.fuchi_sprite, runtime.fuchi_image.clone()),
                (runtime.body_sprite, runtime.body_image.clone()),
            ] {
                let Some(sprite_id) = sprite_id else {
                    continue;
                };
                if let Some(sprite) = layers
                    .layer_mut(ui_layer)
                    .and_then(|layer| layer.sprite_mut(sprite_id))
                {
                    sprite.visible = name_visible && glyph_visible && image.is_some();
                    sprite.image_id = image;
                    sprite.alpha = anim_alpha;
                }
            }
        }
        let name_has_content = name_has_glyph_sprites
            || self
                .mwnd
                .name
                .text
                .as_deref()
                .is_some_and(|text| !text.is_empty());
        let name_waku_visible = self.mwnd.name.waku_active && name_visible && name_has_content;
        if let Some(sprite_id) = self.mwnd.name.waku.bg_sprite
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
        {
            s.visible = name_waku_visible && self.mwnd.name.waku.bg_image.is_some();
            s.image_id = self.mwnd.name.waku.bg_image.clone();
            s.alpha = anim_alpha;
        }
        if let Some(sprite_id) = self.mwnd.name.waku.filter_sprite {
            let image_id = self.mwnd.name.waku.filter_image.clone().or(self
                .mwnd
                .name
                .waku
                .solid_filter_image
                .clone());
            let has_filter_texture = self.mwnd.name.waku.filter_image.is_some();
            let (_, _, _, filter_a) = self.mwnd.name.waku.filter_color;
            let filter_config_tr = self.mwnd.name.waku.filter_config_tr;
            let filter_config_color = self.mwnd.name.waku.filter_config_color;
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = name_waku_visible && image_id.is_some();
                s.image_id = image_id;
                const GET_FILTER_COLOR_R: i32 = 84;
                const GET_FILTER_COLOR_G: i32 = 91;
                const GET_FILTER_COLOR_B: i32 = 92;
                const GET_FILTER_COLOR_A: i32 = 93;
                let cfg = &syscom.config_int;
                let base_tr = if has_filter_texture { 255 } else { filter_a };
                s.alpha = anim_alpha;
                s.tr = if filter_config_tr {
                    let cfg_a = cfg
                        .get(&GET_FILTER_COLOR_A)
                        .copied()
                        .unwrap_or(128)
                        .clamp(0, 255) as u16;
                    ((u16::from(base_tr) * cfg_a) / 255) as u8
                } else {
                    base_tr
                };
                s.color_rate = 0;
                s.color_r = 255;
                s.color_g = 255;
                s.color_b = 255;
                s.mask_mode = 0;
                if filter_config_color {
                    s.color_add_r = cfg
                        .get(&GET_FILTER_COLOR_R)
                        .copied()
                        .unwrap_or(0)
                        .clamp(0, 255) as u8;
                    s.color_add_g = cfg
                        .get(&GET_FILTER_COLOR_G)
                        .copied()
                        .unwrap_or(0)
                        .clamp(0, 255) as u8;
                    s.color_add_b = cfg
                        .get(&GET_FILTER_COLOR_B)
                        .copied()
                        .unwrap_or(0)
                        .clamp(0, 255) as u8;
                } else {
                    s.color_add_r = 0;
                    s.color_add_g = 0;
                    s.color_add_b = 0;
                }
            }
        }
        if let Some(sprite_id) = self.mwnd.key_icon.sprite
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
        {
            s.visible =
                mwnd_visible && self.mwnd.key_icon.appear && self.mwnd.key_icon.image.is_some();
            s.image_id = self.mwnd.key_icon.image.clone();
            s.alpha = anim_alpha;
        }
    }

    pub(super) fn message_local_point(
        &self,
        mouse_x: i32,
        mouse_y: i32,
        screen_w: u32,
        screen_h: u32,
    ) -> Option<(f32, f32)> {
        if !self.mwnd.anim.visible || !self.mwnd.anim.target_visible {
            return None;
        }
        let rect = self.window_rect(screen_w, screen_h);
        let anim = self.current_window_anim(rect, screen_w, screen_h);
        let px = anim.pivot_abs_x;
        let py = anim.pivot_abs_y;
        let mut x = mouse_x as f32 - px;
        let mut y = mouse_y as f32 - py;
        if anim.rotate != 0.0 {
            let (sin, cos) = (-anim.rotate).sin_cos();
            let rx = x * cos - y * sin;
            let ry = x * sin + y * cos;
            x = rx;
            y = ry;
        }
        x = x / anim.scale_x.max(0.001) + px - anim.dx as f32;
        y = y / anim.scale_y.max(0.001) + py - anim.dy as f32;
        let (mx, my, _, _) = self.msg_rect(screen_w, screen_h);
        let slide = self.current_slide_offset_px();
        Some((x - (mx + slide) as f32, y - my as f32))
    }

    fn message_button_hit_for_instance(
        &self,
        key: (u32, i64, usize),
        mouse_x: i32,
        mouse_y: i32,
        screen_w: u32,
        screen_h: u32,
    ) -> Option<MwndMessageButtonHit> {
        let (x, y) = self.message_local_point(mouse_x, mouse_y, screen_w, screen_h)?;
        for glyph in self.mwnd.msg.glyphs.iter().rev() {
            let Some(button) = &glyph.message_button else {
                continue;
            };
            if !(glyph.appeared || glyph.reveal_index <= self.mwnd.msg.visible_chars) {
                continue;
            }
            let gx = glyph.x;
            let gy = glyph.y;
            let size = glyph.size.max(1);
            if x >= gx as f32 && x < (gx + size) as f32 && y >= gy as f32 && y < (gy + size) as f32
            {
                return Some(MwndMessageButtonHit {
                    form_id: key.0,
                    stage_idx: key.1,
                    mwnd_idx: key.2,
                    btn_no: button.btn_no,
                    group_no: button.group_no,
                    action_no: button.action_no,
                    se_no: button.se_no,
                });
            }
        }
        None
    }

    pub fn mwnd_reveal_counts(&self) -> Vec<((u32, i64, usize), usize)> {
        let mut out = Vec::new();
        if let Some(key) = self.primary_mwnd_key {
            out.push((key, self.mwnd.msg.visible_chars));
        }
        for (key, child) in &self.mwnd_instances {
            out.push((*key, child.mwnd.msg.visible_chars));
        }
        out
    }

    pub fn mwnd_message_button_hit(
        &self,
        mouse_x: i32,
        mouse_y: i32,
        screen_w: u32,
        screen_h: u32,
    ) -> Option<MwndMessageButtonHit> {
        let mut candidates: Vec<((i64, i64), MwndMessageButtonHit)> = Vec::new();
        if let Some(key) = self.primary_mwnd_key
            && let Some(hit) =
                self.message_button_hit_for_instance(key, mouse_x, mouse_y, screen_w, screen_h)
        {
            candidates.push(((self.mwnd.sorter_order, self.mwnd.sorter_layer), hit));
        }
        for (key, child) in &self.mwnd_instances {
            if let Some(hit) =
                child.message_button_hit_for_instance(*key, mouse_x, mouse_y, screen_w, screen_h)
            {
                candidates.push(((child.mwnd.sorter_order, child.mwnd.sorter_layer), hit));
            }
        }
        candidates
            .into_iter()
            .max_by_key(|(sorter, _)| *sorter)
            .map(|(_, hit)| hit)
    }

    pub fn apply_mwnd_projection_set(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        projections: Vec<((u32, i64, usize), MwndProjectionState)>,
        preferred: Option<(u32, i64, usize)>,
    ) {
        let primary = preferred
            .filter(|key| projections.iter().any(|(candidate, _)| candidate == key))
            .or_else(|| {
                projections
                    .iter()
                    .find(|(_, proj)| proj.open)
                    .map(|(key, _)| *key)
            })
            .or_else(|| projections.first().map(|(key, _)| *key));
        // The primary runtime owns the current PRINT/wait state. A former
        // secondary copy must not draw or write back a second reveal count.
        if let Some(key) = primary
            && let Some(child) = self.mwnd_instances.remove(&key)
            && let Some(layer) = child.mwnd.layer
        {
            layers.clear_layer(layer);
        }
        self.primary_mwnd_key = primary;

        let mut active = std::collections::HashSet::new();
        for (key, proj) in projections {
            active.insert(key);
            if Some(key) == primary {
                self.apply_mwnd_projection(&proj);
            } else {
                let child = self.mwnd_instances.entry(key).or_insert_with(|| {
                    Box::new(UiRuntime::with_layout_profile(self.layout_profile))
                });
                child.apply_mwnd_projection(&proj);
            }
        }
        self.mwnd_instances.retain(|key, child| {
            if active.contains(key) {
                true
            } else if child.mwnd.anim.visible {
                child.mwnd.projection_active = false;
                child.begin_mwnd_close(0, 0);
                true
            } else {
                false
            }
        });
        if primary.is_none() {
            self.clear_mwnd_window_state();
            self.mwnd.anim = MwndAnimRuntime::default();
        }
    }

    /// Return the C_elm_mwnd sorter used by C_elm_stage::get_sprite_tree()
    /// to include or exclude the complete message-window tree from a WIPE
    /// range. Individual MWND sprites use layer repetitions for drawing, but
    /// WIPE selection is based on this unmodified window sorter.
    pub fn mwnd_base_sorter_for_ui_layer(&self, layer_id: Option<LayerId>) -> Option<(i32, i32)> {
        let layer_id = layer_id?;
        let resolve = |mwnd: &MwndRuntime| -> Option<(i32, i32)> {
            if mwnd.layer != Some(layer_id) {
                return None;
            }
            Some((
                mwnd.sorter_order.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                mwnd.sorter_layer.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            ))
        };
        if let Some(v) = resolve(&self.mwnd) {
            return Some(v);
        }
        self.mwnd_instances
            .values()
            .find_map(|child| resolve(&child.mwnd))
    }

    pub fn mwnd_sorter_for_ui_layer(
        &self,
        layer_id: Option<LayerId>,
        sentinel_order: i32,
        waku_rep: i64,
        filter_rep: i64,
        face_rep: i64,
        shadow_rep: i64,
        fuchi_rep: i64,
        moji_rep: i64,
    ) -> Option<(i32, i32)> {
        let layer_id = layer_id?;
        let resolve = |mwnd: &MwndRuntime| -> Option<(i32, i32)> {
            if mwnd.layer != Some(layer_id) {
                return None;
            }
            let rep = match sentinel_order {
                1_000_000 | 1_000_030 => waku_rep,
                1_000_005 => filter_rep,
                1_000_008 => face_rep,
                1_000_010 | 1_000_020 => shadow_rep,
                1_000_011 | 1_000_021 => fuchi_rep,
                1_000_012 | 1_000_013 | 1_000_022 => moji_rep,
                // The NAME_WAKU_NO backing filter draws before the main name
                // frame, matching the textbox waku pair.
                1_000_018 | 1_000_017 => waku_rep,
                _ => return None,
            };
            Some((
                mwnd.sorter_order.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                mwnd.sorter_layer
                    .saturating_add(rep)
                    .clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            ))
        };
        if let Some(v) = resolve(&self.mwnd) {
            return Some(v);
        }
        self.mwnd_instances
            .values()
            .find_map(|child| resolve(&child.mwnd))
    }

    /// Resolve the stage that owns a message-window UI layer.
    ///
    /// FRONT and NEXT message windows are materialized as independent
    /// `UiRuntime` instances.  Their sprites live in the generic
    /// `LayerManager`, so render-list construction must explicitly filter them
    /// by selected stage; otherwise both copies are submitted into both wipe
    /// scene textures.
    pub fn mwnd_owner_for_ui_layer(&self, layer_id: Option<LayerId>) -> Option<(u32, i64)> {
        let layer_id = layer_id?;
        if self.mwnd.layer == Some(layer_id) {
            return self.primary_mwnd_key.map(|key| (key.0, key.1));
        }
        self.mwnd_instances
            .iter()
            .find_map(|(key, child)| (child.mwnd.layer == Some(layer_id)).then_some((key.0, key.1)))
    }

    pub fn mwnd_stage_for_ui_layer(&self, layer_id: Option<LayerId>) -> Option<i64> {
        self.mwnd_owner_for_ui_layer(layer_id)
            .map(|(_, stage)| stage)
    }

    /// Immediately discard every projected MWND instance owned by one stage.
    ///
    /// Logical `MwndState` and the UI projection are separate in this port.
    /// `C_elm_stage::reinit(false)` destroys the NEXT MWND sprite trees
    /// synchronously, so waiting for the next projection-sync tick would leave
    /// one stale NEXT texture available to a newly started wipe.
    pub fn clear_mwnd_stage_projection(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        form_id: u32,
        stage_idx: i64,
    ) {
        if self
            .primary_mwnd_key
            .is_some_and(|key| key.0 == form_id && key.1 == stage_idx)
        {
            let layer = self.mwnd.layer;
            if let Some(layer_id) = layer {
                layers.clear_layer(layer_id);
            }
            self.mwnd = MwndRuntime {
                layer,
                ..MwndRuntime::default()
            };
            self.primary_mwnd_key = None;
        }

        self.mwnd_instances.retain(|key, child| {
            if key.0 != form_id || key.1 != stage_idx {
                return true;
            }
            if let Some(layer_id) = child.mwnd.layer {
                layers.clear_layer(layer_id);
            }
            false
        });
    }

    pub fn tick_additional_mwnds(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
        w: u32,
        h: u32,
        script: &ScriptRuntimeState,
        syscom: &SyscomRuntimeState,
    ) {
        for child in self.mwnd_instances.values_mut() {
            child.tick_mwnd_only(layers, images, project_dir, w, h, script, syscom);
        }
    }

    pub fn set_message_bg(&mut self, img: ImageHandle) {
        self.mwnd.projection_active = true;
        self.mwnd.waku.bg_image = Some(img);
    }

    pub fn show_message_bg(&mut self, on: bool) {
        self.mwnd.anim.target_visible = on;
        if self.mwnd.anim.started_at.is_none() {
            self.mwnd.anim.visible = on;
            self.mwnd.anim.progress = if on { 1.0 } else { 0.0 };
            self.mwnd.anim.from = self.mwnd.anim.progress;
            self.mwnd.anim.to = self.mwnd.anim.progress;
        }
    }

    pub fn force_message_bg_visible(&mut self, on: bool) {
        self.mwnd.anim.target_visible = on;
        self.mwnd.anim.visible = on;
        self.mwnd.anim.progress = if on { 1.0 } else { 0.0 };
        self.mwnd.anim.from = self.mwnd.anim.progress;
        self.mwnd.anim.to = self.mwnd.anim.progress;
        self.mwnd.anim.started_at = None;
        self.mwnd.anim.duration_ms = 0;
        self.mwnd.anim.anim_type = 0;
        self.mwnd.anim.clear_text_on_close_end = false;
        if !on {
            self.clear_message();
            self.clear_name();
        }
    }

    pub fn begin_mwnd_open(&mut self, anime_type: i64, duration_ms: i64) {
        self.begin_message_window_anim(true, anime_type, duration_ms.max(0) as u64, false);
    }

    pub fn begin_mwnd_close(&mut self, anime_type: i64, duration_ms: i64) {
        self.mwnd.key_icon.appear = false;
        self.begin_message_window_anim(false, anime_type, duration_ms.max(0) as u64, true);
    }

    pub fn finish_mwnd_animation(&mut self) {
        // C_elm_mwnd::end_open_anime/end_close_anime: snap the active
        // transition to its target state instead of merely releasing the wait.
        self.mwnd.anim.started_at = None;
        self.mwnd.anim.duration_ms = 0;
        self.mwnd.anim.progress = if self.mwnd.anim.target_visible {
            1.0
        } else {
            0.0
        };
        self.mwnd.anim.from = self.mwnd.anim.progress;
        self.mwnd.anim.to = self.mwnd.anim.progress;
        self.mwnd.anim.visible = self.mwnd.anim.target_visible;
        if !self.mwnd.anim.target_visible && self.mwnd.anim.clear_text_on_close_end {
            self.mwnd.anim.clear_text_on_close_end = false;
            self.clear_message();
            self.clear_name();
        }
    }

    /// Snap an in-progress message window open transition to fully visible
    /// without disturbing close animations or already-hidden windows.
    pub fn finish_mwnd_open_animation(&mut self) {
        if self.mwnd.anim.target_visible && self.mwnd.anim.started_at.is_some() {
            self.finish_mwnd_animation();
        }
    }

    pub fn set_message_filter(&mut self, img: Option<ImageHandle>) {
        self.mwnd.waku.filter_image = img;
    }

    pub fn apply_mwnd_projection(&mut self, proj: &MwndProjectionState) {
        self.mwnd.projection_active = true;
        self.mwnd.sorter_order = proj.order;
        self.mwnd.sorter_layer = proj.layer;
        if self.font_shadow_mode != proj.font_shadow_mode || self.font_bold != proj.font_bold {
            self.font_shadow_mode = proj.font_shadow_mode;
            self.font_bold = proj.font_bold;
            self.mwnd.msg.text_dirty = true;
            self.mwnd.name.text_dirty = true;
        }
        self.set_mwnd_text_colors_full(
            proj.resolved_msg_color,
            proj.resolved_msg_shadow_color,
            proj.resolved_msg_fuchi_color,
            proj.resolved_name_color,
            proj.resolved_name_shadow_color,
            proj.resolved_name_fuchi_color,
        );

        let bg_file = proj
            .bg_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.mwnd.waku.bg_file != bg_file {
            self.mwnd.waku.bg_file = bg_file;
            self.mwnd.waku.bg_image = None;
            self.mwnd.waku.bg_size = None;
        }

        let filter_file = proj
            .filter_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        self.mwnd.waku_active = match proj.msg_waku_no {
            Some(no) => no >= 0,
            None => {
                self.mwnd.waku.bg_file.is_some()
                    || filter_file.is_some()
                    || proj.filter_color.is_some()
            }
        };
        if self.mwnd.waku.filter_file != filter_file {
            self.mwnd.waku.filter_file = filter_file;
            self.mwnd.waku.filter_image = None;
            self.mwnd.waku.filter_size = None;
            self.mwnd.waku.solid_filter_image = None;
        }
        self.mwnd.waku.filter_margin = proj.filter_margin.unwrap_or((0, 0, 0, 0));
        let next_filter_color = proj.filter_color.unwrap_or((0, 0, 255, 128));
        if self.mwnd.waku.filter_color != next_filter_color || !self.mwnd.waku_active {
            self.mwnd.waku.solid_filter_image = None;
        }
        self.mwnd.waku.filter_color = next_filter_color;
        self.mwnd.waku.filter_config_color = proj.filter_config_color;
        self.mwnd.waku.filter_config_tr = proj.filter_config_tr;

        self.mwnd.name.waku_active = proj.name_waku_no.is_some_and(|no| no >= 0);
        self.mwnd.name.appear = proj.name_appear;
        if self.mwnd.name.waku_extend_type != proj.name_waku_extend_type {
            self.mwnd.name.waku_extend_type = proj.name_waku_extend_type;
            self.mwnd.name.text_dirty = true;
        }
        let name_bg_file = proj
            .name_bg_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.mwnd.name.waku.bg_file != name_bg_file {
            self.mwnd.name.waku.bg_file = name_bg_file;
            self.mwnd.name.waku.bg_image = None;
            self.mwnd.name.waku.bg_size = None;
            self.mwnd.name.text_dirty = true;
        }
        let name_filter_file = proj
            .name_filter_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if self.mwnd.name.waku.filter_file != name_filter_file {
            self.mwnd.name.waku.filter_file = name_filter_file;
            self.mwnd.name.waku.filter_image = None;
            self.mwnd.name.waku.filter_size = None;
            self.mwnd.name.waku.solid_filter_image = None;
        }
        self.mwnd.name.waku.filter_margin = proj.name_filter_margin.unwrap_or((0, 0, 0, 0));
        let next_name_filter_color = proj.name_filter_color.unwrap_or((0, 0, 255, 128));
        if self.mwnd.name.waku.filter_color != next_name_filter_color {
            self.mwnd.name.waku.solid_filter_image = None;
        }
        self.mwnd.name.waku.filter_color = next_name_filter_color;
        self.mwnd.name.waku.filter_config_color = proj.name_filter_config_color;
        self.mwnd.name.waku.filter_config_tr = proj.name_filter_config_tr;

        if self.mwnd.key_icon.key_file != proj.key_icon_file
            || self.mwnd.key_icon.page_file != proj.page_icon_file
        {
            self.mwnd.key_icon.image = None;
            self.mwnd.key_icon.file = None;
            self.mwnd.key_icon.size = None;
            self.mwnd.key_icon.anime_start = None;
        }
        self.mwnd.key_icon.key_file = proj.key_icon_file.clone();
        self.mwnd.key_icon.key_pat_cnt = proj.key_icon_pat_cnt.max(1);
        self.mwnd.key_icon.key_speed = proj.key_icon_speed.max(1);
        self.mwnd.key_icon.page_file = proj.page_icon_file.clone();
        self.mwnd.key_icon.page_pat_cnt = proj.page_icon_pat_cnt.max(1);
        self.mwnd.key_icon.page_speed = proj.page_icon_speed.max(1);
        self.mwnd.key_icon.appear = proj.key_icon_appear;
        if self.mwnd.key_icon.mode != proj.key_icon_mode {
            self.mwnd.key_icon.mode = proj.key_icon_mode;
            self.mwnd.key_icon.anime_start = None;
            self.mwnd.key_icon.image = None;
        }
        self.mwnd.key_icon.icon_pos_type = proj.icon_pos_type;
        self.mwnd.key_icon.icon_pos_base = proj.icon_pos_base;
        self.mwnd.key_icon.icon_pos = if proj.icon_pos_type == 1 {
            proj.key_icon_pos
                .map(|(x, y)| (x, y, 0))
                .or(proj.icon_pos)
                .unwrap_or((0, 0, 0))
        } else {
            proj.icon_pos.unwrap_or((0, 0, 0))
        };

        self.set_mwnd_window_state(
            proj.window_pos,
            proj.window_size,
            proj.message_pos,
            proj.message_margin,
            proj.window_moji_cnt,
            proj.moji_size,
            proj.moji_space,
            proj.mwnd_extend_type,
            proj.moji_color,
            proj.shadow_color,
            proj.fuchi_color,
            proj.face_file.as_deref(),
            proj.face_no,
            proj.rep_pos,
            proj.slide_enabled,
            proj.slide_time,
            proj.vertical_writing,
            proj.name_extend_type,
            proj.name_window_align,
            proj.name_window_pos,
            proj.name_window_size,
            proj.name_window_rect,
            proj.name_message_pos,
            proj.name_message_pos_rep,
            proj.name_message_margin,
        );
        self.set_name(proj.name_text.clone());
        if self.mwnd.name.glyphs != proj.name_glyphs {
            self.mwnd.name.glyphs = proj.name_glyphs.clone();
            self.mwnd.name.text_dirty = true;
        }
        if self.mwnd.msg.glyphs != proj.glyphs {
            self.mwnd.msg.glyphs = proj.glyphs.clone();
            self.mwnd.msg.text_dirty = true;
        }
        if self.mwnd.anim.target_visible != proj.open {
            if proj.open {
                self.begin_mwnd_open(proj.open_anime_type, proj.open_anime_time);
            } else {
                self.begin_mwnd_close(proj.close_anime_type, proj.close_anime_time);
            }
        }
        if proj.msg_text.is_empty() {
            if !(self.mwnd.msg.waiting
                && self.mwnd.msg.clear_on_wait_end != MessageWaitClearAction::None)
            {
                self.clear_message();
            }
        } else {
            self.set_message(proj.msg_text.clone());
        }
    }

    pub fn set_mwnd_window_state(
        &mut self,
        window_pos: Option<(i64, i64)>,
        window_size: Option<(i64, i64)>,
        message_pos: Option<(i64, i64)>,
        message_margin: Option<(i64, i64, i64, i64)>,
        window_moji_cnt: Option<(i64, i64)>,
        moji_size: Option<i64>,
        moji_space: Option<(i64, i64)>,
        mwnd_extend_type: i64,
        moji_color: Option<i64>,
        shadow_color: Option<i64>,
        fuchi_color: Option<i64>,
        face_file: Option<&str>,
        face_no: i64,
        rep_pos: Option<(i64, i64)>,
        slide_enabled: bool,
        slide_time: i64,
        vertical_writing: bool,
        name_extend_type: i64,
        name_window_align: i64,
        name_window_pos: (i64, i64),
        name_window_size: (i64, i64),
        name_window_rect: (i64, i64, i64, i64),
        name_message_pos: (i64, i64),
        name_message_pos_rep: (i64, i64),
        name_message_margin: (i64, i64, i64, i64),
    ) {
        let next_pos = window_pos.map(|(x, y)| (x as i32, y as i32));
        let next_size = window_size.map(|(w, h)| (w.max(1) as u32, h.max(1) as u32));
        let next_message_pos = message_pos.map(|(x, y)| (x as i32, y as i32));
        let next_slide_time_ms = slide_time.max(0) as u64;
        let msg_layout_changed = self.mwnd.window.size != next_size
            || self.mwnd.window.message_pos != next_message_pos
            || self.mwnd.window.message_margin != message_margin
            || self.mwnd.window.moji_cnt != window_moji_cnt
            || self.mwnd.window.moji_size != moji_size
            || self.mwnd.window.moji_space != moji_space
            || self.mwnd.window.extend_type != mwnd_extend_type
            || self.mwnd.window.vertical_writing != vertical_writing;
        let name_layout_changed = msg_layout_changed
            || self.mwnd.window.name_extend_type != name_extend_type
            || self.mwnd.window.name_window_align != name_window_align
            || self.mwnd.window.name_window_pos != name_window_pos
            || self.mwnd.window.name_window_size != name_window_size
            || self.mwnd.window.name_window_rect != name_window_rect
            || self.mwnd.window.name_message_pos != name_message_pos
            || self.mwnd.window.name_message_pos_rep != name_message_pos_rep
            || self.mwnd.window.name_message_margin != name_message_margin;

        self.mwnd.window.pos = next_pos;
        self.mwnd.window.size = next_size;
        self.mwnd.window.message_pos = next_message_pos;
        self.mwnd.window.message_margin = message_margin;
        self.mwnd.window.moji_cnt = window_moji_cnt;
        self.mwnd.window.moji_size = moji_size;
        self.mwnd.window.moji_space = moji_space;
        self.mwnd.window.extend_type = mwnd_extend_type;
        self.mwnd.window.vertical_writing = vertical_writing;
        self.mwnd.window.moji_color = moji_color;
        self.mwnd.window.shadow_color = shadow_color;
        self.mwnd.window.fuchi_color = fuchi_color;
        self.mwnd.window.name_extend_type = name_extend_type;
        self.mwnd.window.name_window_align = name_window_align;
        self.mwnd.window.name_window_pos = name_window_pos;
        self.mwnd.window.name_window_size = name_window_size;
        self.mwnd.window.name_window_rect = name_window_rect;
        self.mwnd.window.name_message_pos = name_message_pos;
        self.mwnd.window.name_message_pos_rep = name_message_pos_rep;
        self.mwnd.window.name_message_margin = name_message_margin;
        self.mwnd.face.rep_pos = rep_pos;
        self.mwnd.msg.slide_enabled = slide_enabled;
        self.mwnd.msg.slide_time_ms = next_slide_time_ms;
        let new_face = face_file.filter(|s| !s.is_empty()).map(str::to_string);
        if self.mwnd.face.file != new_face || self.mwnd.face.no != face_no {
            self.mwnd.face.file = new_face;
            self.mwnd.face.no = face_no;
            self.mwnd.face.image = None;
        }
        self.mwnd.msg.text_dirty |= msg_layout_changed;
        self.mwnd.name.text_dirty |= name_layout_changed;
    }

    pub fn clear_mwnd_window_state(&mut self) {
        self.mwnd.window.pos = None;
        self.mwnd.window.size = None;
        self.mwnd.window.message_pos = None;
        self.mwnd.window.message_margin = None;
        self.mwnd.window.moji_cnt = None;
        self.mwnd.window.moji_size = None;
        self.mwnd.window.moji_space = None;
        self.mwnd.window.extend_type = 0;
        self.mwnd.window.vertical_writing = false;
        self.mwnd.window.moji_color = None;
        self.mwnd.window.shadow_color = None;
        self.mwnd.window.fuchi_color = None;
        self.mwnd.waku.bg_file = None;
        self.mwnd.waku.filter_file = None;
        self.mwnd.projection_active = false;
        self.mwnd.waku_active = false;
        self.mwnd.waku.bg_image = None;
        self.mwnd.waku.filter_image = None;
        self.mwnd.waku.solid_filter_image = None;
        self.mwnd.waku.bg_size = None;
        self.mwnd.waku.filter_size = None;
        self.mwnd.waku.filter_margin = (0, 0, 0, 0);
        self.mwnd.waku.filter_color = (0, 0, 255, 128);
        self.mwnd.waku.filter_config_color = true;
        self.mwnd.waku.filter_config_tr = true;
        self.mwnd.name.waku_active = false;
        self.mwnd.name.waku.bg_file = None;
        self.mwnd.name.waku.filter_file = None;
        self.mwnd.name.waku.bg_image = None;
        self.mwnd.name.waku.filter_image = None;
        self.mwnd.name.waku.solid_filter_image = None;
        self.mwnd.name.waku.bg_size = None;
        self.mwnd.name.waku.filter_size = None;
        self.mwnd.name.waku.filter_margin = (0, 0, 0, 0);
        self.mwnd.name.waku.filter_color = (0, 0, 255, 128);
        self.mwnd.name.waku.filter_config_color = true;
        self.mwnd.name.waku.filter_config_tr = true;
        self.mwnd.key_icon = MwndKeyIconRuntime::default();
        self.mwnd.face.file = None;
        self.mwnd.face.no = 0;
        self.mwnd.face.rep_pos = None;
        self.mwnd.face.image = None;
        self.mwnd.msg.slide_enabled = false;
        self.mwnd.msg.slide_time_ms = 0;
        self.mwnd.msg.slide_started_at = None;
        self.mwnd.anim.anim_type = 0;
        self.mwnd.msg.text_dirty = true;
        self.mwnd.name.text_dirty = true;
    }

    pub fn set_message(&mut self, msg: String) {
        let new_text = if msg.is_empty() { None } else { Some(msg) };
        if self.mwnd.msg.text == new_text {
            return;
        }
        self.mwnd.msg.text = new_text;
        self.mwnd.msg.text_dirty = true;
        self.mwnd.msg.visible_chars = 0;
        self.mwnd.msg.reveal_base = 0;
        // Start the reveal clock for this initial text chunk. Subsequent PRINT
        // chunks update the clock again via append_message(), matching
        // C_elm_mwnd::set_last_moji_disp_time().
        self.mwnd.msg.reveal_start = Some(Instant::now());
        if self.mwnd.msg.slide_enabled {
            self.mwnd.msg.slide_started_at = Some(Instant::now());
        }
    }

    pub fn append_message(&mut self, msg: &str) {
        if msg.is_empty() {
            return;
        }
        match self.mwnd.msg.text.as_mut() {
            Some(s) => s.push_str(msg),
            None => self.mwnd.msg.text = Some(msg.to_string()),
        }
        self.mwnd.msg.text_dirty = true;
        // C++ tnm_msg_proc_print() calls set_last_moji_disp_time() after every
        // added text chunk. Already-visible glyphs stay visible, while the next
        // undisplayed glyph starts a fresh character-delay interval from now.
        self.mwnd.msg.reveal_base = self.mwnd.msg.visible_chars;
        self.mwnd.msg.reveal_start = Some(Instant::now());
        if self.mwnd.msg.slide_enabled {
            self.mwnd.msg.slide_started_at = Some(Instant::now());
        }
    }

    pub fn append_linebreak(&mut self) {
        match self.mwnd.msg.text.as_mut() {
            Some(s) => s.push('\n'),
            None => self.mwnd.msg.text = Some("\n".to_string()),
        }
        self.mwnd.msg.text_dirty = true;
        if self.mwnd.msg.slide_enabled {
            self.mwnd.msg.slide_started_at = Some(Instant::now());
        }
    }

    pub fn set_name(&mut self, name: String) {
        let new_text = if name.is_empty() { None } else { Some(name) };
        if self.mwnd.name.text == new_text {
            return;
        }
        self.mwnd.name.text = new_text;
        self.mwnd.name.text_dirty = true;
    }

    pub fn clear_name(&mut self) {
        if self.mwnd.name.text.is_none() && self.mwnd.name.glyphs.is_empty() {
            return;
        }
        self.mwnd.name.text = None;
        self.mwnd.name.glyphs.clear();
        self.mwnd.name.text_dirty = true;
    }

    pub fn clear_message(&mut self) {
        self.mwnd.key_icon.appear = false;
        if self.mwnd.msg.text.is_none() && self.mwnd.msg.glyphs.is_empty() {
            return;
        }
        self.mwnd.msg.text = None;
        self.mwnd.msg.glyphs.clear();
        self.mwnd.msg.glyph_offset = (0, 0);
        self.mwnd.msg.text_dirty = true;
        self.mwnd.msg.visible_chars = 0;
        self.mwnd.msg.reveal_base = 0;
        self.mwnd.msg.reveal_start = None;
        self.mwnd.msg.slide_started_at = None;
    }

    pub fn begin_message_reveal_wait(&mut self) {
        self.mwnd.msg.waiting = true;
        self.mwnd.msg.wait_started_at = Some(Instant::now());
        self.mwnd.msg.wait_for_voice = false;
        self.mwnd.msg.voice_ended_at = None;
        self.mwnd.msg.wait_message_len = self.message_reveal_len();
        self.mwnd.msg.clear_on_wait_end = MessageWaitClearAction::None;
        self.mwnd.key_icon.appear = false;
    }

    pub fn finish_message_reveal_wait(&mut self) {
        self.mwnd.msg.waiting = false;
        self.mwnd.msg.wait_started_at = None;
        self.mwnd.key_icon.appear = false;
    }

    pub fn begin_wait_message(&mut self) {
        self.begin_wait_message_with_icon_mode(0);
    }

    pub fn begin_wait_page_message(&mut self) {
        self.begin_wait_message_with_icon_mode(1);
    }

    fn begin_wait_message_with_icon_mode(&mut self, icon_mode: i64) {
        self.mwnd.msg.waiting = true;
        self.mwnd.msg.wait_started_at = Some(Instant::now());
        self.mwnd.msg.wait_for_voice = false;
        self.mwnd.msg.voice_ended_at = None;
        self.mwnd.msg.wait_message_len = self.message_reveal_len();
        self.mwnd.key_icon.appear = true;
        if self.mwnd.key_icon.mode != icon_mode {
            self.mwnd.key_icon.mode = icon_mode;
            self.mwnd.key_icon.anime_start = None;
            self.mwnd.key_icon.image = None;
        }
    }

    pub fn reveal_message_now(&mut self) {
        let total = self.message_reveal_len();
        if self.mwnd.msg.visible_chars != total {
            self.mwnd.msg.visible_chars = total;
            self.mwnd.msg.reveal_base = total;
            self.mwnd.msg.reveal_start = None;
            self.mwnd.msg.text_dirty = true;
        }
    }

    pub fn message_wait_text_fully_revealed(&self) -> bool {
        self.message_fully_revealed()
    }

    pub fn message_waiting(&self) -> bool {
        self.mwnd.msg.waiting
    }

    pub fn message_visible_chars(&self) -> usize {
        self.mwnd.msg.visible_chars
    }

    pub fn message_wait_message_len(&self) -> usize {
        self.mwnd.msg.wait_message_len
    }

    pub fn needs_continuous_frame(
        &self,
        script: &ScriptRuntimeState,
        syscom: &SyscomRuntimeState,
    ) -> bool {
        if self.mwnd.anim.started_at.is_some() {
            return true;
        }
        if self.mwnd.msg.slide_started_at.is_some() {
            return true;
        }
        if self.mwnd.msg.reveal_start.is_some() && message_speed_ms(script, syscom).is_some() {
            return true;
        }
        if self.mwnd.msg.waiting {
            let auto_mode = script.auto_mode_flag || syscom.auto_mode.onoff;
            if !self.message_fully_revealed()
                || script.msg_nowait
                || auto_mode
                || (self.mwnd.msg.wait_for_voice && syscom.original_config.koe_mode == 2)
            {
                return true;
            }
        }
        if self.mwnd.key_icon.appear {
            let pat_cnt = if self.mwnd.key_icon.mode == 1 {
                self.mwnd.key_icon.page_pat_cnt
            } else {
                self.mwnd.key_icon.key_pat_cnt
            };
            if pat_cnt > 1 {
                return true;
            }
        }
        self.editbox
            .entries
            .values()
            .any(|entry| entry.last_focused)
    }

    pub fn end_wait_message(&mut self) -> MessageWaitClearAction {
        self.mwnd.msg.waiting = false;
        self.mwnd.msg.wait_started_at = None;
        self.mwnd.key_icon.appear = false;

        // C++ executes ELM_MWND_CLEAR / ___NOVEL_CLEAR only after
        // MESSAGE_KEY_WAIT. The action is returned to CommandContext so the
        // actual MwndState mutation happens at that exact boundary.
        std::mem::take(&mut self.mwnd.msg.clear_on_wait_end)
    }

    pub fn request_clear_message_on_wait_end(&mut self) {
        self.mwnd.msg.clear_on_wait_end = MessageWaitClearAction::Clear;
    }

    pub fn request_novel_clear_message_on_wait_end(&mut self) {
        self.mwnd.msg.clear_on_wait_end = MessageWaitClearAction::NovelClear;
    }

    pub fn set_sys_overlay(&mut self, active: bool, text: String) {
        self.sys.active = active;
        if self.sys.text != text {
            self.sys.text = text;
            self.sys.text_dirty = true;
        }
    }

    /// Geometry of the drawn system overlay text: `(line_count, line_pitch, top_y)`.
    ///
    /// `None` when the overlay is not showing or has not been laid out yet; callers
    /// then have to fall back to their own estimate.
    pub fn sys_overlay_metrics(&self) -> Option<(usize, f32, f32)> {
        if !self.sys.active || self.sys.line_count == 0 || self.sys.line_pitch <= 0.0 {
            return None;
        }
        Some((
            self.sys.line_count,
            self.sys.line_pitch,
            SYS_OVERLAY_TEXT_Y as f32,
        ))
    }

    pub fn message_text(&self) -> Option<&str> {
        self.mwnd.msg.text.as_deref()
    }

    pub fn name_text(&self) -> Option<&str> {
        self.mwnd.name.text.as_deref()
    }

    pub(super) fn update_voice_wait(&mut self, playing: bool) {
        let msg = &mut self.mwnd.msg;
        if msg.waiting && msg.wait_for_voice {
            if playing {
                msg.voice_ended_at = None;
            } else {
                msg.voice_ended_at.get_or_insert_with(Instant::now);
            }
        }
    }

    pub fn auto_advance_due(
        &self,
        script: &ScriptRuntimeState,
        syscom: &SyscomRuntimeState,
    ) -> bool {
        if !self.mwnd.msg.waiting || syscom.hide_mwnd.onoff {
            return false;
        }
        if script.msg_nowait {
            return true;
        }
        let auto_mode = script.auto_mode_flag || syscom.auto_mode.onoff;
        if self.mwnd.msg.wait_for_voice {
            let Some(end) = self.mwnd.msg.voice_ended_at else {
                return false;
            };
            let elapsed = end.elapsed().as_millis();
            let minimum = syscom.auto_mode_min_wait();
            return (syscom.original_config.koe_mode == 2 && elapsed > 500)
                || (auto_mode && elapsed > minimum.max(0) as u128);
        }
        if !auto_mode {
            return false;
        }
        let Some(start) = self.mwnd.msg.wait_started_at else {
            return false;
        };
        let (moji_wait, min_wait) = auto_mode_timing(script, syscom);
        let count = if script.auto_mode_moji_cnt > 0 {
            script.auto_mode_moji_cnt
        } else {
            self.mwnd.msg.wait_message_len as i64
        };
        let total = moji_wait.saturating_mul(count).saturating_add(min_wait);
        start.elapsed().as_millis() > total as u128
    }

    fn update_message_reveal(&mut self, script: &ScriptRuntimeState, syscom: &SyscomRuntimeState) {
        let total = self.message_reveal_len();
        if total == 0 {
            self.mwnd.msg.visible_chars = 0;
            self.mwnd.msg.reveal_base = 0;
            self.mwnd.msg.reveal_start = None;
            return;
        }

        if script.msg_nowait {
            if self.mwnd.msg.visible_chars != total {
                self.mwnd.msg.visible_chars = total;
                if self.mwnd.msg.glyphs.is_empty() {
                    self.mwnd.msg.text_dirty = true;
                }
            }
            self.mwnd.msg.reveal_base = total;
            self.mwnd.msg.reveal_start = None;
            return;
        }

        let Some(ms_per_char) = message_speed_ms(script, syscom) else {
            if self.mwnd.msg.visible_chars != total {
                self.mwnd.msg.visible_chars = total;
                if self.mwnd.msg.glyphs.is_empty() {
                    self.mwnd.msg.text_dirty = true;
                }
            }
            self.mwnd.msg.reveal_base = total;
            self.mwnd.msg.reveal_start = None;
            return;
        };

        let Some(start) = self.mwnd.msg.reveal_start else {
            return;
        };
        let elapsed = start.elapsed().as_millis() as usize;
        let inc = if ms_per_char == 0 {
            total
        } else {
            elapsed / ms_per_char as usize
        };
        let visible = self.mwnd.msg.reveal_base.saturating_add(inc).min(total);
        if self.mwnd.msg.visible_chars != visible {
            self.mwnd.msg.visible_chars = visible;
            if self.mwnd.msg.glyphs.is_empty() {
                self.mwnd.msg.text_dirty = true;
            }
        }
        if visible >= total {
            self.mwnd.msg.reveal_base = total;
            self.mwnd.msg.reveal_start = None;
        }
    }

    fn visible_message_text(&self) -> String {
        let Some(msg) = self.mwnd.msg.text.as_deref() else {
            return String::new();
        };
        if self.mwnd.msg.visible_chars == 0 {
            return String::new();
        }
        if self.layout_profile == crate::text_layout::TextLayoutProfile::UnicodeCells {
            let end = self
                .layout_profile
                .chars(msg)
                .iter()
                .filter(|c| c.cluster_start)
                .nth(self.mwnd.msg.visible_chars)
                .map(|c| c.bytes.start)
                .unwrap_or(msg.len());
            msg[..end].to_string()
        } else {
            msg.chars().take(self.mwnd.msg.visible_chars).collect()
        }
    }

    fn refresh_waku_images(
        &mut self,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
    ) {
        if let Some(ref id) = self.mwnd.waku.bg_image
            && self.mwnd.waku.bg_size.is_none()
            && let Some(img) = images.get(id)
        {
            self.mwnd.waku.bg_size = Some((img.width, img.height));
        }
        if self.mwnd.waku.bg_image.is_none()
            && let Some(raw) = self.mwnd.waku.bg_file.as_deref()
            && !raw.is_empty()
        {
            let path = project_dir.join(raw);
            if let Ok(id) = images.load_file(Path::new(raw), 0) {
                self.mwnd.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_file(&path, 0) {
                self.mwnd.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_g00(raw, 0) {
                self.mwnd.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_bg(raw) {
                self.mwnd.waku.bg_image = Some(id);
            }
            if let Some(ref id) = self.mwnd.waku.bg_image
                && let Some(img) = images.get(id)
            {
                self.mwnd.waku.bg_size = Some((img.width, img.height));
            }
        }

        if self.mwnd.waku.filter_image.is_none()
            && let Some(raw) = self.mwnd.waku.filter_file.as_deref()
            && !raw.is_empty()
        {
            let path = project_dir.join(raw);
            if let Ok(id) = images.load_file(Path::new(raw), 0) {
                self.mwnd.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_file(&path, 0) {
                self.mwnd.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_g00(raw, 0) {
                self.mwnd.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_bg(raw) {
                self.mwnd.waku.filter_image = Some(id);
            }
            if let Some(ref id) = self.mwnd.waku.filter_image
                && let Some(img) = images.get(id)
            {
                self.mwnd.waku.filter_size = Some((img.width, img.height));
            }
        }
        if self.mwnd.waku.filter_image.is_none()
            && self.mwnd.waku.solid_filter_image.is_none()
            && (!self.mwnd.projection_active || self.mwnd.waku_active)
        {
            let (r, g, b, a) = self.mwnd.waku.filter_color;
            if a > 0 {
                self.mwnd.waku.solid_filter_image = Some(images.solid_rgba((r, g, b, 255)));
            }
        }
        self.mwnd.waku.bg_center = self
            .mwnd
            .waku
            .bg_image
            .as_ref()
            .and_then(|id| images.get(id))
            .map(|img| (img.center_x, img.center_y))
            .unwrap_or_default();
        self.mwnd.waku.filter_center = self
            .mwnd
            .waku
            .filter_image
            .as_ref()
            .and_then(|id| images.get(id))
            .map(|img| (img.center_x, img.center_y))
            .unwrap_or_default();

        if self.mwnd.name.waku.bg_image.is_none()
            && let Some(raw) = self.mwnd.name.waku.bg_file.as_deref()
            && !raw.is_empty()
        {
            let path = project_dir.join(raw);
            if let Ok(id) = images.load_file(Path::new(raw), 0) {
                self.mwnd.name.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_file(&path, 0) {
                self.mwnd.name.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_g00(raw, 0) {
                self.mwnd.name.waku.bg_image = Some(id);
            } else if let Ok(id) = images.load_bg(raw) {
                self.mwnd.name.waku.bg_image = Some(id);
            }
        }
        if self.mwnd.name.waku.filter_image.is_none()
            && let Some(raw) = self.mwnd.name.waku.filter_file.as_deref()
            && !raw.is_empty()
        {
            let path = project_dir.join(raw);
            if let Ok(id) = images.load_file(Path::new(raw), 0) {
                self.mwnd.name.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_file(&path, 0) {
                self.mwnd.name.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_g00(raw, 0) {
                self.mwnd.name.waku.filter_image = Some(id);
            } else if let Ok(id) = images.load_bg(raw) {
                self.mwnd.name.waku.filter_image = Some(id);
            }
            if let Some(ref id) = self.mwnd.name.waku.filter_image
                && let Some(img) = images.get(id)
            {
                self.mwnd.name.waku.filter_size = Some((img.width, img.height));
            }
        }
        if self.mwnd.name.waku.filter_image.is_none()
            && self.mwnd.name.waku.solid_filter_image.is_none()
            && self.mwnd.name.waku_active
        {
            let (r, g, b, a) = self.mwnd.name.waku.filter_color;
            if a > 0 {
                self.mwnd.name.waku.solid_filter_image = Some(images.solid_rgba((r, g, b, 255)));
            }
        }
        let name_bg_size = self
            .mwnd
            .name
            .waku
            .bg_image
            .as_ref()
            .and_then(|id| images.original_size(id));
        if self.mwnd.name.waku.bg_size != name_bg_size {
            self.mwnd.name.waku.bg_size = name_bg_size;
            self.mwnd.name.text_dirty = true;
        }
        self.mwnd.name.waku.bg_center = self
            .mwnd
            .name
            .waku
            .bg_image
            .as_ref()
            .and_then(|id| images.get(id))
            .map(|img| (img.center_x, img.center_y))
            .unwrap_or_default();
        self.mwnd.name.waku.filter_center = self
            .mwnd
            .name
            .waku
            .filter_image
            .as_ref()
            .and_then(|id| images.get(id))
            .map(|img| (img.center_x, img.center_y))
            .unwrap_or_default();
    }

    fn refresh_face_image(
        &mut self,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
    ) {
        // Normal Siglus MWNDs render faces through MwndState::face_list OBJECTs.
        // Do not also load the legacy UI portrait sprite for projected windows.
        if self.mwnd.projection_active {
            self.mwnd.face.image = None;
            return;
        }

        let Some(raw) = self.mwnd.face.file.as_deref() else {
            self.mwnd.face.image = None;
            return;
        };
        if raw.is_empty() {
            self.mwnd.face.image = None;
            return;
        }
        if self.mwnd.face.image.is_some() {
            return;
        }
        let pat = self.mwnd.face.no.max(0) as u32;
        if let Ok(id) = images.load_g00(raw, pat) {
            self.mwnd.face.image = Some(id);
            return;
        }
        if let Ok(id) = images.load_bg(raw) {
            self.mwnd.face.image = Some(id);
            return;
        }
        let path = project_dir.join(raw);
        if let Some(path) = crate::resource::resolve_game_file(&path).ok().flatten()
            && let Ok(id) = images.load_file(&path, 0)
        {
            self.mwnd.face.image = Some(id);
        }
    }

    fn refresh_key_icon_image(
        &mut self,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
    ) {
        // C_elm_mwnd_key_icon starts animation on the first visible frame.
        if !self.mwnd.key_icon.appear {
            self.mwnd.key_icon.anime_start = None;
            return;
        }
        let (file, pat_cnt, speed) = if self.mwnd.key_icon.mode == 1 {
            (
                self.mwnd.key_icon.page_file.clone(),
                self.mwnd.key_icon.page_pat_cnt,
                self.mwnd.key_icon.page_speed,
            )
        } else {
            (
                self.mwnd.key_icon.key_file.clone(),
                self.mwnd.key_icon.key_pat_cnt,
                self.mwnd.key_icon.key_speed,
            )
        };
        let Some(raw) = file.filter(|s| !s.is_empty()) else {
            self.mwnd.key_icon.image = None;
            self.mwnd.key_icon.file = None;
            self.mwnd.key_icon.size = None;
            return;
        };

        if self.mwnd.key_icon.anime_start.is_none() {
            self.mwnd.key_icon.anime_start = Some(Instant::now());
        }
        let elapsed_ms = self
            .mwnd
            .key_icon
            .anime_start
            .map(|t| t.elapsed().as_millis() as i64)
            .unwrap_or(0);
        let pat_cnt = pat_cnt.max(1);
        let speed = speed.max(1);
        let pat = (elapsed_ms / speed) % pat_cnt;
        if self.mwnd.key_icon.file.as_deref() == Some(raw.as_str())
            && self.mwnd.key_icon.cached_mode == self.mwnd.key_icon.mode
            && self.mwnd.key_icon.cached_pat == pat
            && self.mwnd.key_icon.image.is_some()
        {
            return;
        }

        let mut loaded = None;
        if let Ok(id) = images.load_g00(&raw, pat.max(0) as u32) {
            loaded = Some(id);
        } else if let Ok(id) = images.load_bg_frame(&raw, pat.max(0) as usize) {
            loaded = Some(id);
        } else {
            let path = project_dir.join(&raw);
            if let Some(path) = crate::resource::resolve_game_file(&path).ok().flatten()
                && let Ok(id) = images.load_file(&path, pat.max(0) as usize)
            {
                loaded = Some(id);
            }
        }

        self.mwnd.key_icon.image = loaded.clone();
        self.mwnd.key_icon.file = Some(raw);
        self.mwnd.key_icon.cached_mode = self.mwnd.key_icon.mode;
        self.mwnd.key_icon.cached_pat = pat;
        self.mwnd.key_icon.size = loaded
            .as_ref()
            .and_then(|id| images.get(id).map(|img| (img.width, img.height)));
    }

    fn refresh_emoji_images(
        &mut self,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
    ) {
        let glyph_count = self.mwnd.msg.glyphs.len();
        self.mwnd
            .msg
            .emoji
            .resize_with(glyph_count, MwndEmojiRuntime::default);
        for (idx, glyph) in self.mwnd.msg.glyphs.iter().enumerate() {
            let runtime = &mut self.mwnd.msg.emoji[idx];
            let Some(file) = glyph.emoji_file.as_deref().filter(|s| !s.is_empty()) else {
                runtime.image = None;
                runtime.cache_file = None;
                runtime.cache_code = 0;
                continue;
            };
            if runtime.cache_file.as_deref() == Some(file)
                && runtime.cache_code == glyph.code
                && runtime.image.is_some()
            {
                continue;
            }
            let frame = glyph.code.max(0) as usize;
            let loaded = images
                .load_g00(file, frame as u32)
                .ok()
                .or_else(|| images.load_bg_frame(file, frame).ok())
                .or_else(|| {
                    let path = project_dir.join(file);
                    crate::resource::resolve_game_file(&path)
                        .ok()
                        .flatten()
                        .and_then(|path| images.load_file(&path, frame).ok())
                });
            runtime.image = loaded;
            runtime.cache_file = Some(file.to_string());
            runtime.cache_code = glyph.code;
        }
        for runtime in self.mwnd.msg.emoji.iter_mut().skip(glyph_count) {
            runtime.image = None;
        }
    }

    fn refresh_projected_glyph_layers(
        font_cache: &crate::text_render::FontCache,
        images: &mut crate::image_manager::ImageManager,
        glyphs: &[MwndGlyphProjection],
        runtimes: &mut Vec<MwndGlyphLayerRuntime>,
        vertical: bool,
    ) {
        if runtimes.len() < glyphs.len() {
            runtimes.resize_with(glyphs.len(), MwndGlyphLayerRuntime::default);
        }

        for idx in 0..runtimes.len() {
            let runtime = &mut runtimes[idx];
            let Some(glyph) = glyphs.get(idx).filter(|glyph| glyph.moji_type == 0) else {
                runtime.source_index = None;
                runtime.shadow_image = None;
                runtime.fuchi_image = None;
                runtime.body_image = None;
                runtime.shadow_offset = (0, 0);
                runtime.fuchi_offset = (0, 0);
                runtime.body_offset = (0, 0);
                continue;
            };

            runtime.source_index = Some(idx);
            let positioned = PositionedTextGlyph {
                ch: glyph.ch,
                x: 0,
                y: 0,
                size: glyph.size.max(1) as f32,
                vertical,
                style: TextStyle {
                    color: glyph.color,
                    shadow_color: glyph.shadow_color,
                    fuchi_color: glyph.fuchi_color,
                    shadow_mode: glyph.shadow_mode,
                    shadow: glyph.shadow,
                    fuchi: glyph.fuchi,
                    bold: glyph.bold,
                },
            };

            if glyph.shadow {
                if let Some(render) = font_cache.render_single_glyph_layer_into(
                    images,
                    runtime.shadow_image.clone(),
                    positioned,
                    TextSpriteLayer::Shadow,
                ) {
                    runtime.shadow_image = Some(render.image);
                    runtime.shadow_offset = (render.offset_x, render.offset_y);
                } else {
                    runtime.shadow_image = None;
                    runtime.shadow_offset = (0, 0);
                }
            } else {
                runtime.shadow_image = None;
                runtime.shadow_offset = (0, 0);
            }

            if glyph.fuchi {
                if let Some(render) = font_cache.render_single_glyph_layer_into(
                    images,
                    runtime.fuchi_image.clone(),
                    positioned,
                    TextSpriteLayer::Fuchi,
                ) {
                    runtime.fuchi_image = Some(render.image);
                    runtime.fuchi_offset = (render.offset_x, render.offset_y);
                } else {
                    runtime.fuchi_image = None;
                    runtime.fuchi_offset = (0, 0);
                }
            } else {
                runtime.fuchi_image = None;
                runtime.fuchi_offset = (0, 0);
            }

            if let Some(render) = font_cache.render_single_glyph_layer_into(
                images,
                runtime.body_image.clone(),
                positioned,
                TextSpriteLayer::Body,
            ) {
                runtime.body_image = Some(render.image);
                runtime.body_offset = (render.offset_x, render.offset_y);
            } else {
                runtime.body_image = None;
                runtime.body_offset = (0, 0);
            }
        }
    }

    fn refresh_text_images(
        &mut self,
        images: &mut crate::image_manager::ImageManager,
        w: u32,
        h: u32,
    ) {
        let msg_style = self.mwnd_message_text_style();
        let name_style = self.mwnd_name_text_style();
        if self.mwnd.msg.text_dirty {
            let (_, _, mw, mh) = self.msg_rect(w, h);
            if self.mwnd.msg.glyphs.is_empty() {
                let font_size = self.message_font_px() as f32;
                let visible_text = self.visible_message_text();
                self.mwnd.msg.shadow_image = if msg_style.shadow {
                    self.font_cache.render_mwnd_text_layer_styled_into(
                        images,
                        self.mwnd.msg.shadow_image.clone(),
                        &visible_text,
                        font_size,
                        mw,
                        mh,
                        self.mwnd.window.moji_space,
                        msg_style,
                        self.mwnd.window.vertical_writing,
                        TextSpriteLayer::Shadow,
                    )
                } else {
                    None
                };
                self.mwnd.msg.fuchi_image = if msg_style.fuchi {
                    self.font_cache.render_mwnd_text_layer_styled_into(
                        images,
                        self.mwnd.msg.fuchi_image.clone(),
                        &visible_text,
                        font_size,
                        mw,
                        mh,
                        self.mwnd.window.moji_space,
                        msg_style,
                        self.mwnd.window.vertical_writing,
                        TextSpriteLayer::Fuchi,
                    )
                } else {
                    None
                };
                self.mwnd.msg.text_image = self.font_cache.render_mwnd_text_layer_styled_into(
                    images,
                    self.mwnd.msg.text_image.clone(),
                    &visible_text,
                    font_size,
                    mw,
                    mh,
                    self.mwnd.window.moji_space,
                    msg_style,
                    self.mwnd.window.vertical_writing,
                    TextSpriteLayer::Body,
                );
                self.mwnd.msg.glyph_offset = (0, 0);
                for runtime in &mut self.mwnd.msg.glyph_layers {
                    runtime.source_index = None;
                }
            } else {
                // C_elm_mwnd_msg::get_sprite_tree appends every character's
                // shadow tree, then fuchi tree, then body tree. Keep the image
                // and sprite identities per glyph; reveal only changes sprite
                // visibility and no longer forces a whole-line rerasterization.
                Self::refresh_projected_glyph_layers(
                    &self.font_cache,
                    images,
                    &self.mwnd.msg.glyphs,
                    &mut self.mwnd.msg.glyph_layers,
                    self.mwnd.window.vertical_writing,
                );
                self.mwnd.msg.shadow_image = None;
                self.mwnd.msg.fuchi_image = None;
                self.mwnd.msg.text_image = None;
                self.mwnd.msg.glyph_offset = (0, 0);
            }
            self.mwnd.msg.text_dirty = false;
        }

        if self.mwnd.name.text_dirty {
            let ((_, _, mw, mh), _) = self.name_layout(w, h);
            if self.mwnd.name.glyphs.is_empty() {
                let font_size = self.name_font_px() as f32;
                let name_text = self.mwnd.name.text.as_deref().unwrap_or("");
                self.mwnd.name.shadow_image = if name_style.shadow {
                    self.font_cache.render_mwnd_text_layer_styled_into(
                        images,
                        self.mwnd.name.shadow_image.clone(),
                        name_text,
                        font_size,
                        mw,
                        mh,
                        self.mwnd.window.moji_space,
                        name_style,
                        self.mwnd.window.vertical_writing,
                        TextSpriteLayer::Shadow,
                    )
                } else {
                    None
                };
                self.mwnd.name.fuchi_image = if name_style.fuchi {
                    self.font_cache.render_mwnd_text_layer_styled_into(
                        images,
                        self.mwnd.name.fuchi_image.clone(),
                        name_text,
                        font_size,
                        mw,
                        mh,
                        self.mwnd.window.moji_space,
                        name_style,
                        self.mwnd.window.vertical_writing,
                        TextSpriteLayer::Fuchi,
                    )
                } else {
                    None
                };
                self.mwnd.name.text_image = self.font_cache.render_mwnd_text_layer_styled_into(
                    images,
                    self.mwnd.name.text_image.clone(),
                    name_text,
                    font_size,
                    mw,
                    mh,
                    self.mwnd.window.moji_space,
                    name_style,
                    self.mwnd.window.vertical_writing,
                    TextSpriteLayer::Body,
                );
                for runtime in &mut self.mwnd.name.glyph_layers {
                    runtime.source_index = None;
                }
            } else {
                Self::refresh_projected_glyph_layers(
                    &self.font_cache,
                    images,
                    &self.mwnd.name.glyphs,
                    &mut self.mwnd.name.glyph_layers,
                    self.mwnd.window.vertical_writing,
                );
                self.mwnd.name.shadow_image = None;
                self.mwnd.name.fuchi_image = None;
                self.mwnd.name.text_image = None;
            }
            self.mwnd.name.text_dirty = false;
        }
    }

    pub(super) fn sync_editbox_overlay(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        editbox_lists: &HashMap<u32, EditBoxListState>,
        focused_editbox: Option<(u32, usize)>,
    ) {
        let ui_layer = Self::ensure_layer(layers, &mut self.editbox.layer);
        if self.editbox.bg_image.is_none() {
            self.editbox.bg_image = Some(images.solid_rgba((128, 128, 128, 255)));
        }
        if self.editbox.focused_bg_image.is_none() {
            self.editbox.focused_bg_image = Some(images.solid_rgba((0, 120, 215, 255)));
        }

        let normal_bg_image = &self.editbox.bg_image;
        let focused_bg_image = &self.editbox.focused_bg_image;
        let mut active_keys: Vec<(u32, usize)> = Vec::new();
        for (form_id, list) in editbox_lists.iter() {
            for (idx, eb) in list.boxes.iter().enumerate() {
                let key = (*form_id, idx);
                if !eb.created || !eb.visible || eb.window_w <= 0 || eb.window_h <= 0 {
                    continue;
                }
                active_keys.push(key);
                let focused = focused_editbox == Some(key);
                let entry = self.editbox.entries.entry(key).or_default();
                let bg_sprite = Self::ensure_text_sprite(layers, ui_layer, &mut entry.bg_sprite);
                let text_sprite =
                    Self::ensure_text_sprite(layers, ui_layer, &mut entry.text_sprite);
                let w = eb.window_w.max(1) as u32;
                let h = eb.window_h.max(1) as u32;
                let font_px = eb.window_moji_size.max(1) as u32;
                let selection = eb.selection_range();
                let activity_changed = entry.last_text != eb.text
                    || entry.last_cursor_pos != eb.cursor_pos
                    || entry.last_selection != selection
                    || entry.last_composition_text != eb.composition_text
                    || entry.last_composition_cursor != eb.composition_cursor
                    || entry.last_composition_range != eb.composition_range
                    || entry.last_scroll_x_px != eb.scroll_x_px;
                if focused {
                    if !entry.last_focused || activity_changed {
                        entry.caret_blink_started_at = Some(Instant::now());
                    }
                } else {
                    entry.caret_blink_started_at = None;
                }
                let caret_visible = focused
                    && entry
                        .caret_blink_started_at
                        .map(|started| started.elapsed().as_millis() % 1000 < 500)
                        .unwrap_or(true);
                let rendered_selection = if focused { selection } else { None };

                if entry.text_image.is_none()
                    || activity_changed
                    || entry.last_caret_visible != caret_visible
                    || entry.last_w != w
                    || entry.last_h != h
                    || entry.last_font_px != font_px
                    || entry.last_focused != focused
                {
                    entry.text_image = self.font_cache.render_editbox_into(
                        images,
                        entry.text_image.clone(),
                        &eb.text,
                        eb.cursor_pos,
                        rendered_selection,
                        &eb.composition_text,
                        eb.composition_cursor,
                        eb.composition_range,
                        eb.scroll_x_px,
                        caret_visible,
                        font_px as f32,
                        w.saturating_sub(2).max(1),
                        h.saturating_sub(2).max(1),
                    );
                    entry.last_text = eb.text.clone();
                    entry.last_cursor_pos = eb.cursor_pos;
                    entry.last_selection = selection;
                    entry.last_composition_text = eb.composition_text.clone();
                    entry.last_composition_cursor = eb.composition_cursor;
                    entry.last_composition_range = eb.composition_range;
                    entry.last_scroll_x_px = eb.scroll_x_px;
                    entry.last_caret_visible = caret_visible;
                    entry.last_w = w;
                    entry.last_h = h;
                    entry.last_font_px = font_px;
                    entry.last_focused = focused;
                }

                if let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(bg_sprite))
                {
                    s.visible = true;
                    s.image_id = if focused {
                        focused_bg_image.clone()
                    } else {
                        normal_bg_image.clone()
                    };
                    s.fit = SpriteFit::PixelRect;
                    s.size_mode = SpriteSizeMode::Explicit {
                        width: w,
                        height: h,
                    };
                    s.x = eb.window_x;
                    s.y = eb.window_y;
                    s.order = 1_950_000 + idx as i32 * 2;
                    s.alpha = 255;
                }
                if let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(text_sprite))
                {
                    s.visible = entry.text_image.is_some();
                    s.image_id = entry.text_image.clone();
                    s.fit = SpriteFit::PixelRect;
                    if entry.text_image.is_some() {
                        s.size_mode = SpriteSizeMode::Intrinsic;
                    } else {
                        s.size_mode = SpriteSizeMode::Explicit {
                            width: w.saturating_sub(2).max(1),
                            height: h.saturating_sub(2).max(1),
                        };
                    }
                    s.x = eb.window_x.saturating_add(1);
                    s.y = eb.window_y.saturating_add(1);
                    s.order = 1_950_001 + idx as i32 * 2;
                    s.alpha = 255;
                }
            }
        }

        for (key, entry) in self.editbox.entries.iter_mut() {
            if active_keys.iter().any(|x| x == key) {
                continue;
            }
            entry.last_focused = false;
            entry.last_caret_visible = false;
            entry.caret_blink_started_at = None;
            if let Some(sprite_id) = entry.bg_sprite
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = false;
            }
            if let Some(sprite_id) = entry.text_sprite
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = false;
            }
        }
    }

    pub fn set_msg_back_projection(&mut self, projection: Option<MsgBackUiProjection>) {
        match projection {
            Some(next) => {
                self.msg_back.projection = Some(next);
                self.msg_back.text_dirty = true;
            }
            None => {
                if self.msg_back.projection.is_some() {
                    self.msg_back.projection = None;
                    self.msg_back.text_dirty = true;
                }
            }
        }
    }

    pub fn msg_back_slider_size(&self) -> Option<(u32, u32)> {
        self.msg_back.slider.size
    }

    pub fn msg_back_slider_screen_pos(&self) -> Option<(i32, i32)> {
        let projection = self.msg_back.projection.as_ref()?;
        Some((
            projection.window_x + projection.slider_pos.0,
            projection.window_y + projection.slider_pos.1,
        ))
    }

    pub fn msg_back_hit_action(&self, x: i32, y: i32) -> Option<MsgBackHitAction> {
        let projection = self.msg_back.projection.as_ref()?;
        if let Some(action) = Self::msg_back_button_hit(
            projection,
            &self.msg_back.slider,
            projection.slider_pos,
            x,
            y,
            MsgBackHitAction::Slider,
        ) {
            return Some(action);
        }
        if let Some(action) = Self::msg_back_button_hit(
            projection,
            &self.msg_back.close_btn,
            projection.close_btn_pos,
            x,
            y,
            MsgBackHitAction::Close,
        ) {
            return Some(action);
        }
        if let Some(action) = Self::msg_back_button_hit(
            projection,
            &self.msg_back.msg_up_btn,
            projection.msg_up_btn_pos,
            x,
            y,
            MsgBackHitAction::Up,
        ) {
            return Some(action);
        }
        if let Some(action) = Self::msg_back_button_hit(
            projection,
            &self.msg_back.msg_down_btn,
            projection.msg_down_btn_pos,
            x,
            y,
            MsgBackHitAction::Down,
        ) {
            return Some(action);
        }
        // Entry buttons scroll with the text and use the same clipping rectangle
        // as their sprites. Cached buttons outside the current projection must
        // not remain clickable after scrolling.
        let (dl, dt, dr, db) = projection.disp_margin;
        if x >= projection.window_x + dl as i32
            && x < projection.window_x + projection.window_w as i32 - dr as i32
            && y >= projection.window_y + dt as i32
            && y < projection.window_y + projection.window_h as i32 - db as i32
        {
            for (entry, button) in projection
                .koe_buttons
                .iter()
                .zip(&self.msg_back.koe_buttons)
            {
                if let Some(action) = Self::msg_back_button_hit(
                    projection,
                    button,
                    (entry.x, entry.y),
                    x,
                    y,
                    MsgBackHitAction::ReplayKoe(entry.history_index),
                ) {
                    return Some(action);
                }
            }
            for (entry, button) in projection
                .load_buttons
                .iter()
                .zip(&self.msg_back.load_buttons)
            {
                if let Some(action) = Self::msg_back_button_hit(
                    projection,
                    button,
                    (entry.x, entry.y),
                    x,
                    y,
                    MsgBackHitAction::Load(entry.history_index),
                ) {
                    return Some(action);
                }
            }
        }
        None
    }

    fn msg_back_button_hit(
        projection: &MsgBackUiProjection,
        button: &MsgBackButtonRuntime,
        pos: (i32, i32),
        x: i32,
        y: i32,
        action: MsgBackHitAction,
    ) -> Option<MsgBackHitAction> {
        let (w, h) = button.size?;
        if w == 0 || h == 0 || button.image.is_none() {
            return None;
        }
        let (center_x, center_y) = button.center.unwrap_or((0, 0));
        let left = projection.window_x + pos.0 - center_x;
        let top = projection.window_y + pos.1 - center_y;
        let right = left.saturating_add(w as i32);
        let bottom = top.saturating_add(h as i32);
        (left <= x && x < right && top <= y && y < bottom).then_some(action)
    }

    fn hide_msg_back_sprites(&mut self, layers: &mut crate::layer::LayerManager) {
        let Some(ui_layer) = self.mwnd.layer else {
            return;
        };
        let mut hide = |slot: Option<SpriteId>| {
            if let Some(sprite_id) = slot
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = false;
            }
        };
        hide(self.msg_back.waku_sprite);
        hide(self.msg_back.filter_sprite);
        hide(self.msg_back.text_sprite);
        for entry in &self.msg_back.text_entries {
            hide(entry.sprite);
        }
        for sep in &self.msg_back.separators {
            hide(sep.sprite);
        }
        for button in &self.msg_back.koe_buttons {
            hide(button.sprite);
        }
        for button in &self.msg_back.load_buttons {
            hide(button.sprite);
        }
        hide(self.msg_back.close_btn.sprite);
        hide(self.msg_back.msg_up_btn.sprite);
        hide(self.msg_back.msg_down_btn.sprite);
        hide(self.msg_back.slider.sprite);
        for button in &self.msg_back.ex_buttons {
            hide(button.sprite);
        }
    }

    fn ensure_msg_back_button_sprite(
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
        button: &mut MsgBackButtonRuntime,
    ) -> SpriteId {
        if let Some(id) = button.sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        button.sprite = Some(sprite_id);
        sprite_id
    }

    fn load_msg_back_image(
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
        file: Option<&String>,
        pattern: u32,
    ) -> Option<ImageHandle> {
        let raw = file.map(|s| s.trim()).filter(|s| !s.is_empty())?;
        if let Ok(id) = images.load_g00(raw, pattern) {
            return Some(id);
        }
        if let Ok(id) = images.load_bg_frame(raw, pattern as usize) {
            return Some(id);
        }
        let path = project_dir.join(raw);
        if let Some(path) = crate::resource::resolve_game_file(&path).ok().flatten()
            && let Ok(id) = images.load_file(&path, pattern as usize)
        {
            return Some(id);
        }
        None
    }

    fn refresh_msg_back_button_image(
        button: &mut MsgBackButtonRuntime,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
        file: Option<&String>,
        pattern: u32,
    ) {
        if button.cached_file.as_ref() == file && button.cached_pattern == pattern {
            return;
        }
        button.image = Self::load_msg_back_image(images, project_dir, file, pattern);
        button.size = button
            .image
            .as_ref()
            .and_then(|id| images.get(id).map(|img| (img.width, img.height)));
        button.center = button
            .image
            .as_ref()
            .and_then(|id| images.get(id).map(|img| (img.center_x, img.center_y)));
        button.cached_file = file.cloned();
        button.cached_pattern = pattern;
    }

    fn apply_msg_back_pct_anchor(
        sprite: &mut Sprite,
        images: &crate::image_manager::ImageManager,
        image: Option<ImageHandle>,
    ) {
        if let Some(img) = image.as_ref().and_then(|id| images.get(id)) {
            sprite.object_anchor = true;
            sprite.texture_center_x = img.center_x as f32;
            sprite.texture_center_y = img.center_y as f32;
        } else {
            sprite.object_anchor = false;
            sprite.texture_center_x = 0.0;
            sprite.texture_center_y = 0.0;
        }
    }

    fn sync_msg_back_button_sprite(
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
        images: &crate::image_manager::ImageManager,
        button: &mut MsgBackButtonRuntime,
        projection: &MsgBackUiProjection,
        pos: (i32, i32),
        order: i32,
        visual: MsgBackButtonVisual,
    ) {
        let sprite_id = Self::ensure_msg_back_button_sprite(layers, ui_layer, button);
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(sprite_id))
        {
            s.visible = button.image.is_some();
            s.image_id = button.image.clone();
            s.fit = SpriteFit::PixelRect;
            s.size_mode = SpriteSizeMode::Intrinsic;
            s.x = projection.window_x + pos.0 + visual.dx;
            s.y = projection.window_y + pos.1 + visual.dy;
            s.order = order;
            s.alpha = 255;
            s.tr = visual.tr;
            s.bright = visual.bright;
            s.dark = visual.dark;
            s.alpha_test = true;
            s.alpha_blend = true;
            s.color_rate = 0;
            s.color_add_r = 0;
            s.color_add_g = 0;
            s.color_add_b = 0;
            s.color_r = 0;
            s.color_g = 0;
            s.color_b = 0;
            s.mask_mode = 0;
            Self::apply_msg_back_pct_anchor(s, images, button.image.clone());
            s.dst_clip = None;
            s.src_clip = None;
        }
    }

    fn hide_msg_back_button_sprite(
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
        button: &MsgBackButtonRuntime,
    ) {
        if let Some(sprite_id) = button.sprite
            && let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
        {
            s.visible = false;
        }
    }

    fn sync_msg_back_abs_button_sprite(
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
        images: &crate::image_manager::ImageManager,
        button: &mut MsgBackButtonRuntime,
        pos: (i32, i32),
        order: i32,
        clip: Option<crate::layer::ClipRect>,
        visual: MsgBackButtonVisual,
    ) {
        let sprite_id = Self::ensure_msg_back_button_sprite(layers, ui_layer, button);
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(sprite_id))
        {
            s.visible = button.image.is_some();
            s.image_id = button.image.clone();
            s.fit = SpriteFit::PixelRect;
            s.size_mode = SpriteSizeMode::Intrinsic;
            s.x = pos.0 + visual.dx;
            s.y = pos.1 + visual.dy;
            s.order = order;
            s.alpha = 255;
            s.tr = visual.tr;
            s.bright = visual.bright;
            s.dark = visual.dark;
            s.alpha_test = true;
            s.alpha_blend = true;
            s.color_rate = 0;
            s.color_add_r = 0;
            s.color_add_g = 0;
            s.color_add_b = 0;
            s.color_r = 0;
            s.color_g = 0;
            s.color_b = 0;
            s.mask_mode = 0;
            Self::apply_msg_back_pct_anchor(s, images, button.image.clone());
            s.dst_clip = clip;
            s.src_clip = None;
        }
    }

    fn sync_msg_back_ui(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        project_dir: &Path,
    ) {
        let Some(projection) = self.msg_back.projection.clone() else {
            self.hide_msg_back_sprites(layers);
            return;
        };
        let ui_layer = Self::ensure_layer(layers, &mut self.mwnd.layer);

        let waku_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.msg_back.waku_sprite);
        let filter_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.msg_back.filter_sprite);
        let old_text_sprite =
            Self::ensure_text_sprite(layers, ui_layer, &mut self.msg_back.text_sprite);
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(old_text_sprite))
        {
            s.visible = false;
        }

        if self.msg_back.cached_waku_file.as_ref() != projection.waku_file.as_ref() {
            self.msg_back.waku_image =
                Self::load_msg_back_image(images, project_dir, projection.waku_file.as_ref(), 0);
            self.msg_back.cached_waku_file = projection.waku_file.clone();
        }
        if self.msg_back.cached_filter_file.as_ref() != projection.filter_file.as_ref() {
            self.msg_back.filter_image =
                Self::load_msg_back_image(images, project_dir, projection.filter_file.as_ref(), 0);
            self.msg_back.cached_filter_file = projection.filter_file.clone();
        }
        if self.msg_back.solid_filter_color != Some(projection.filter_rgba) {
            self.msg_back.solid_filter_image = Some(images.solid_rgba(projection.filter_rgba));
            self.msg_back.solid_filter_color = Some(projection.filter_rgba);
        }

        Self::refresh_msg_back_button_image(
            &mut self.msg_back.close_btn,
            images,
            project_dir,
            projection.close_btn_file.as_ref(),
            projection.close_btn_visual.pattern,
        );
        Self::refresh_msg_back_button_image(
            &mut self.msg_back.msg_up_btn,
            images,
            project_dir,
            projection.msg_up_btn_file.as_ref(),
            projection.msg_up_btn_visual.pattern,
        );
        Self::refresh_msg_back_button_image(
            &mut self.msg_back.msg_down_btn,
            images,
            project_dir,
            projection.msg_down_btn_file.as_ref(),
            projection.msg_down_btn_visual.pattern,
        );
        Self::refresh_msg_back_button_image(
            &mut self.msg_back.slider,
            images,
            project_dir,
            projection.slider_file.as_ref(),
            projection.slider_visual.pattern,
        );
        if self.msg_back.ex_buttons.len() < 4 {
            self.msg_back
                .ex_buttons
                .resize_with(4, MsgBackButtonRuntime::default);
        }
        for i in 0..4 {
            Self::refresh_msg_back_button_image(
                &mut self.msg_back.ex_buttons[i],
                images,
                project_dir,
                projection.ex_btn_files[i].as_ref(),
                projection.ex_btn_visuals[i].pattern,
            );
        }

        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(waku_sprite))
        {
            s.visible = self.msg_back.waku_image.is_some();
            s.image_id = self.msg_back.waku_image.clone();
            s.fit = SpriteFit::PixelRect;
            s.size_mode = if self.msg_back.waku_image.is_some() {
                SpriteSizeMode::Intrinsic
            } else {
                SpriteSizeMode::Explicit {
                    width: projection.window_w,
                    height: projection.window_h,
                }
            };
            s.x = projection.window_x;
            s.y = projection.window_y;
            s.order = msg_back_packed_sorter_key(projection.order, projection.waku_layer_rep);
            s.alpha = 255;
            s.tr = 255;
            s.alpha_test = true;
            s.alpha_blend = true;
            s.color_rate = 0;
            s.color_add_r = 0;
            s.color_add_g = 0;
            s.color_add_b = 0;
            s.color_r = 0;
            s.color_g = 0;
            s.color_b = 0;
            s.mask_mode = 0;
            Self::apply_msg_back_pct_anchor(s, images, self.msg_back.waku_image.clone());
            s.dst_clip = None;
            s.src_clip = None;
        }

        let filter_image = self
            .msg_back
            .filter_image
            .clone()
            .or(self.msg_back.solid_filter_image.clone());
        if let Some(s) = layers
            .layer_mut(ui_layer)
            .and_then(|l| l.sprite_mut(filter_sprite))
        {
            let (ml, mt, mr, mb) = projection.filter_margin;
            s.visible = filter_image.is_some();
            s.image_id = filter_image;
            s.fit = SpriteFit::PixelRect;
            if self.msg_back.filter_image.is_some() {
                s.size_mode = SpriteSizeMode::Intrinsic;
                s.x = projection.window_x;
                s.y = projection.window_y;
            } else {
                s.size_mode = SpriteSizeMode::Explicit {
                    width: (projection.window_w as i64 - ml - mr).max(1) as u32,
                    height: (projection.window_h as i64 - mt - mb).max(1) as u32,
                };
                s.x = projection.window_x + ml as i32;
                s.y = projection.window_y + mt as i32;
            }
            s.order = msg_back_packed_sorter_key(projection.order, projection.filter_layer_rep);
            let (cfg_r, cfg_g, cfg_b, cfg_a) = projection.filter_config_rgba;
            s.alpha = 255;
            s.tr = cfg_a;
            s.alpha_test = true;
            s.alpha_blend = true;
            s.color_rate = 0;
            s.color_add_r = cfg_r;
            s.color_add_g = cfg_g;
            s.color_add_b = cfg_b;
            s.color_r = 0;
            s.color_g = 0;
            s.color_b = 0;
            s.mask_mode = 0;
            if self.msg_back.filter_image.is_some() {
                Self::apply_msg_back_pct_anchor(s, images, self.msg_back.filter_image.clone());
            } else {
                s.object_anchor = false;
                s.texture_center_x = 0.0;
                s.texture_center_y = 0.0;
            }
            s.dst_clip = None;
            s.src_clip = None;
        }

        let (dl, dt, dr, db) = projection.disp_margin;
        let clip = crate::layer::ClipRect {
            left: projection.window_x + dl as i32,
            top: projection.window_y + dt as i32,
            right: projection.window_x + projection.window_w as i32 - dr as i32,
            bottom: projection.window_y + projection.window_h as i32 - db as i32,
        };

        if self.msg_back.separators.len() < projection.separators.len() {
            self.msg_back
                .separators
                .resize_with(projection.separators.len(), MsgBackButtonRuntime::default);
        }
        for i in 0..projection.separators.len() {
            let sep = &projection.separators[i];
            Self::refresh_msg_back_button_image(
                &mut self.msg_back.separators[i],
                images,
                project_dir,
                sep.file.as_ref(),
                0,
            );
            Self::sync_msg_back_abs_button_sprite(
                layers,
                ui_layer,
                images,
                &mut self.msg_back.separators[i],
                (projection.window_x + sep.x, projection.window_y + sep.y),
                msg_back_packed_sorter_key(projection.order, projection.waku_layer_rep),
                Some(clip),
                MsgBackButtonVisual::default(),
            );
        }
        for i in projection.separators.len()..self.msg_back.separators.len() {
            Self::hide_msg_back_button_sprite(layers, ui_layer, &self.msg_back.separators[i]);
        }

        if self.msg_back.text_entries.len() < projection.text_entries.len() {
            self.msg_back
                .text_entries
                .resize_with(projection.text_entries.len(), MsgBackTextRuntime::default);
        }
        for i in 0..projection.text_entries.len() {
            let entry = &projection.text_entries[i];
            let runtime = &mut self.msg_back.text_entries[i];
            let sprite_id = Self::ensure_text_sprite(layers, ui_layer, &mut runtime.sprite);
            let render_text = entry.text.replace('\u{0007}', "\n");
            runtime.image = self.font_cache.render_mwnd_text_styled_into(
                images,
                runtime.image.clone(),
                &render_text,
                projection.moji_size.max(1) as f32,
                entry.width.max(1),
                entry.height.max(1),
                projection.moji_space,
                entry.style,
            );
            if let Some(s) = layers
                .layer_mut(ui_layer)
                .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = runtime.image.is_some();
                s.image_id = runtime.image.clone();
                s.fit = SpriteFit::PixelRect;
                if runtime.image.is_some() {
                    s.size_mode = SpriteSizeMode::Intrinsic;
                } else {
                    s.size_mode = SpriteSizeMode::Explicit {
                        width: entry.width.max(1),
                        height: entry.height.max(1),
                    };
                }
                s.x = projection.window_x + entry.x;
                s.y = projection.window_y + entry.y;
                // C_elm_msg_back::frame gives the message container layer 0 and
                // C_elm_mwnd_msg::add_msg_sub offsets each glyph by
                // MWND.MOJI_LAYER_REP, so the final sorter is (order,
                // moji_layer_rep).  Drawing at layer 0 would put the text
                // underneath the background/filter sprites and tint its colour.
                s.order = msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep);
                s.alpha = 255;
                s.tr = 255;
                s.alpha_test = false;
                s.alpha_blend = true;
                s.color_rate = 0;
                s.color_add_r = 0;
                s.color_add_g = 0;
                s.color_add_b = 0;
                s.color_r = 0;
                s.color_g = 0;
                s.color_b = 0;
                s.mask_mode = 0;
                s.src_clip = None;
                s.dst_clip = Some(clip);
            }
        }
        for i in projection.text_entries.len()..self.msg_back.text_entries.len() {
            if let Some(sprite_id) = self.msg_back.text_entries[i].sprite
                && let Some(s) = layers
                    .layer_mut(ui_layer)
                    .and_then(|l| l.sprite_mut(sprite_id))
            {
                s.visible = false;
            }
        }

        if self.msg_back.koe_buttons.len() < projection.koe_buttons.len() {
            self.msg_back
                .koe_buttons
                .resize_with(projection.koe_buttons.len(), MsgBackButtonRuntime::default);
        }
        for i in 0..projection.koe_buttons.len() {
            let btn = &projection.koe_buttons[i];
            Self::refresh_msg_back_button_image(
                &mut self.msg_back.koe_buttons[i],
                images,
                project_dir,
                btn.file.as_ref(),
                btn.visual.pattern,
            );
            Self::sync_msg_back_abs_button_sprite(
                layers,
                ui_layer,
                images,
                &mut self.msg_back.koe_buttons[i],
                (projection.window_x + btn.x, projection.window_y + btn.y),
                msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
                Some(clip),
                btn.visual,
            );
        }
        for i in projection.koe_buttons.len()..self.msg_back.koe_buttons.len() {
            Self::hide_msg_back_button_sprite(layers, ui_layer, &self.msg_back.koe_buttons[i]);
        }

        if self.msg_back.load_buttons.len() < projection.load_buttons.len() {
            self.msg_back
                .load_buttons
                .resize_with(projection.load_buttons.len(), MsgBackButtonRuntime::default);
        }
        for i in 0..projection.load_buttons.len() {
            let btn = &projection.load_buttons[i];
            Self::refresh_msg_back_button_image(
                &mut self.msg_back.load_buttons[i],
                images,
                project_dir,
                btn.file.as_ref(),
                btn.visual.pattern,
            );
            Self::sync_msg_back_abs_button_sprite(
                layers,
                ui_layer,
                images,
                &mut self.msg_back.load_buttons[i],
                (projection.window_x + btn.x, projection.window_y + btn.y),
                msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
                Some(clip),
                btn.visual,
            );
        }
        for i in projection.load_buttons.len()..self.msg_back.load_buttons.len() {
            Self::hide_msg_back_button_sprite(layers, ui_layer, &self.msg_back.load_buttons[i]);
        }

        Self::sync_msg_back_button_sprite(
            layers,
            ui_layer,
            images,
            &mut self.msg_back.close_btn,
            &projection,
            projection.close_btn_pos,
            msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
            projection.close_btn_visual,
        );
        Self::sync_msg_back_button_sprite(
            layers,
            ui_layer,
            images,
            &mut self.msg_back.msg_up_btn,
            &projection,
            projection.msg_up_btn_pos,
            msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
            projection.msg_up_btn_visual,
        );
        Self::sync_msg_back_button_sprite(
            layers,
            ui_layer,
            images,
            &mut self.msg_back.msg_down_btn,
            &projection,
            projection.msg_down_btn_pos,
            msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
            projection.msg_down_btn_visual,
        );
        Self::sync_msg_back_button_sprite(
            layers,
            ui_layer,
            images,
            &mut self.msg_back.slider,
            &projection,
            projection.slider_pos,
            msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
            projection.slider_visual,
        );
        for i in 0..4 {
            let button = &mut self.msg_back.ex_buttons[i];
            Self::sync_msg_back_button_sprite(
                layers,
                ui_layer,
                images,
                button,
                &projection,
                projection.ex_btn_pos[i],
                msg_back_packed_sorter_key(projection.order, projection.moji_layer_rep),
                projection.ex_btn_visuals[i],
            );
        }
    }

    fn sync_sys_overlay(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        images: &mut crate::image_manager::ImageManager,
        w: u32,
        h: u32,
    ) {
        if !self.sys.active {
            if let Some(ui_layer) = self.mwnd.layer {
                if let Some(sprite_id) = self.sys.bg_sprite
                    && let Some(s) = layers
                        .layer_mut(ui_layer)
                        .and_then(|l| l.sprite_mut(sprite_id))
                {
                    s.visible = false;
                }
                if let Some(sprite_id) = self.sys.text_sprite
                    && let Some(s) = layers
                        .layer_mut(ui_layer)
                        .and_then(|l| l.sprite_mut(sprite_id))
                {
                    s.visible = false;
                }
            }
            return;
        }
        let ui_layer = Self::ensure_layer(layers, &mut self.mwnd.layer);
        let bg = self.ensure_sys_bg_sprite(layers, ui_layer);
        let text = Self::ensure_text_sprite(layers, ui_layer, &mut self.sys.text_sprite);

        if self.sys.bg_image.is_none() {
            self.sys.bg_image = Some(images.solid_rgba((0, 0, 0, 180)));
        }

        if let Some(s) = layers.layer_mut(ui_layer).and_then(|l| l.sprite_mut(bg)) {
            s.visible = self.sys.active;
            s.image_id = self.sys.bg_image.clone();
            s.fit = SpriteFit::PixelRect;
            s.size_mode = SpriteSizeMode::Explicit {
                width: w,
                height: h,
            };
            s.x = 0;
            s.y = 0;
            s.order = 2_000_000;
        }

        if let Some(s) = layers.layer_mut(ui_layer).and_then(|l| l.sprite_mut(text)) {
            s.visible = self.sys.active && self.sys.text_image.is_some();
            s.image_id = self.sys.text_image.clone();
            s.fit = SpriteFit::PixelRect;
            s.size_mode = SpriteSizeMode::Explicit {
                width: w.saturating_sub(80),
                height: h.saturating_sub(80),
            };
            s.x = SYS_OVERLAY_TEXT_X;
            s.y = SYS_OVERLAY_TEXT_Y;
            s.order = 2_000_010;
        }

        if self.sys.text_dirty {
            let (line_count, line_pitch) = self.font_cache.text_line_metrics(
                &self.sys.text,
                24.0,
                w.saturating_sub(80),
                h.saturating_sub(80),
            );
            self.sys.line_count = line_count;
            self.sys.line_pitch = line_pitch;
            self.sys.text_image = self.font_cache.render_text_into(
                images,
                self.sys.text_image.clone(),
                &self.sys.text,
                24.0,
                w.saturating_sub(80),
                h.saturating_sub(80),
            );
            self.sys.text_dirty = false;
        }
        if let Some(s) = layers.layer_mut(ui_layer).and_then(|l| l.sprite_mut(text)) {
            s.visible = self.sys.active && self.sys.text_image.is_some();
            s.image_id = self.sys.text_image.clone();
        }
    }

    fn ensure_sys_bg_sprite(
        &mut self,
        layers: &mut crate::layer::LayerManager,
        ui_layer: LayerId,
    ) -> SpriteId {
        if let Some(id) = self.sys.bg_sprite
            && layers.layer(ui_layer).and_then(|l| l.sprite(id)).is_some()
        {
            return id;
        }
        let sprite_id = layers
            .layer_mut(ui_layer)
            .expect("ui_layer exists")
            .create_sprite();
        self.sys.bg_sprite = Some(sprite_id);
        sprite_id
    }
}

fn auto_mode_timing(script: &ScriptRuntimeState, syscom: &SyscomRuntimeState) -> (i64, i64) {
    let moji_wait = if script.auto_mode_moji_wait >= 0 {
        script.auto_mode_moji_wait
    } else {
        syscom.auto_mode_moji_wait()
    };
    let min_wait = if script.auto_mode_min_wait >= 0 {
        script.auto_mode_min_wait
    } else {
        syscom.auto_mode_min_wait()
    };
    let moji_wait = if moji_wait >= 0 { moji_wait } else { 80 };
    let min_wait = if min_wait >= 0 { min_wait } else { 0 };
    (moji_wait, min_wait)
}

fn message_speed_ms(script: &ScriptRuntimeState, syscom: &SyscomRuntimeState) -> Option<u64> {
    const GET_MESSAGE_SPEED: i32 = crate::runtime::constants::elm_value::SYSCOM_GET_MESSAGE_SPEED;

    if script.msg_nowait || syscom.message_speed_nowait() {
        return None;
    }
    let speed = if script.msg_speed >= 0 {
        script.msg_speed
    } else {
        *syscom.config_int.get(&GET_MESSAGE_SPEED).unwrap_or(&20)
    };
    if speed <= 0 { None } else { Some(speed as u64) }
}

impl UiRuntime {
    fn scan_font_dir(&mut self, project_dir: &Path) {
        if self.font_scanned {
            return;
        }
        self.font_scanned = true;
        for dir in [project_dir.join("font"), project_dir.join("fonts")] {
            let Some(dir) = crate::resource::resolve_game_path(&dir).ok().flatten() else {
                continue;
            };
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext == "ttf" || ext == "otf" || ext == "ttc" {
                    self.font_paths.push(path);
                }
            }
        }
    }
}

#[cfg(test)]
mod projection_dirty_tests {
    use super::*;

    #[test]
    fn cropped_waku_and_filter_share_intrinsic_geometry_and_animation_origin() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        ui.apply_mwnd_projection(&MwndProjectionState {
            window_pos: Some((0, 640)),
            window_size: Some((1280, 320)),
            ..Default::default()
        });
        ui.show_message_bg(true);
        let image = images.insert_image(crate::assets::RgbaImage {
            width: 1240,
            height: 240,
            center_x: -40,
            center_y: -80,
            rgba: vec![255; 1240 * 240 * 4],
        });
        ui.set_message_bg(image.clone());
        ui.set_message_filter(Some(image));
        ui.refresh_waku_images(&mut images, Path::new("."));

        // Repeated layouts, including a surface resize, must not accumulate
        // the G00 cut offset or stretch the cut to WINDOW_SIZE.
        for (w, h) in [(1280, 960), (1920, 1080), (1280, 960)] {
            ui.sync_layout(&mut layers, w, h);
            let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
            for id in [ui.mwnd.waku.bg_sprite, ui.mwnd.waku.filter_sprite] {
                let sprite = layer.sprite(id.unwrap()).unwrap();
                assert!(matches!(sprite.size_mode, SpriteSizeMode::Intrinsic));
                assert_eq!((sprite.x, sprite.y), (40, 720));
                assert_eq!((sprite.pivot_x, sprite.pivot_y), (600.0, 80.0));
                let mut scaled = sprite.clone();
                scaled.scale_x = 0.5;
                scaled.scale_y = 0.5;
                let quad = crate::render_math::sprite_quad_points(
                    &scaled, 40.0, 720.0, 1240.0, 240.0, w as f32, h as f32,
                )
                .unwrap();
                assert_eq!((quad[0].x, quad[0].y), (340.0, 760.0));
                assert_eq!((quad[2].x, quad[2].y), (960.0, 880.0));
            }
        }

        // A solid filter uses the window margins and no previous cut offset.
        ui.set_message_filter(None);
        ui.mwnd.waku.filter_margin = (4, 5, 6, 7);
        ui.refresh_waku_images(&mut images, Path::new("."));
        ui.sync_layout(&mut layers, 1280, 960);
        let filter = layers
            .layer(ui.mwnd.layer.unwrap())
            .unwrap()
            .sprite(ui.mwnd.waku.filter_sprite.unwrap())
            .unwrap();
        assert_eq!((filter.x, filter.y), (4, 645));
        assert!(matches!(
            filter.size_mode,
            SpriteSizeMode::Explicit {
                width: 1270,
                height: 308,
            }
        ));
    }

    #[test]
    fn name_waku_uses_the_name_window_rect_and_filter_margins() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        ui.apply_mwnd_projection(&MwndProjectionState {
            window_pos: Some((0, 640)),
            window_size: Some((1280, 320)),
            name_waku_no: Some(0),
            name_window_pos: (10, -50),
            name_window_rect: (0, 0, 300, 100),
            name_filter_margin: Some((0, 0, 0, 0)),
            ..Default::default()
        });
        let image = images.insert_image(crate::assets::RgbaImage {
            width: 300,
            height: 100,
            center_x: -10,
            center_y: -20,
            rgba: vec![255; 300 * 100 * 4],
        });
        ui.mwnd.name.waku.bg_image = Some(image.clone());
        ui.mwnd.name.waku.filter_image = Some(image);
        ui.refresh_waku_images(&mut images, Path::new("."));
        ui.sync_layout(&mut layers, 1280, 960);

        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let bg = layer.sprite(ui.mwnd.name.waku.bg_sprite.unwrap()).unwrap();
        assert_eq!((bg.x, bg.y), (20, 610));
        assert!(matches!(bg.size_mode, SpriteSizeMode::Intrinsic));
        let filter = layer
            .sprite(ui.mwnd.name.waku.filter_sprite.unwrap())
            .unwrap();
        assert_eq!((filter.x, filter.y), (20, 610));

        // Without a filter texture the solid filter is inset by the record's
        // FILTER_MARGIN inside the name window rect.
        ui.mwnd.name.waku.filter_image = None;
        ui.mwnd.name.waku.solid_filter_image = None;
        ui.mwnd.name.waku.filter_margin = (4, 5, 6, 7);
        ui.refresh_waku_images(&mut images, Path::new("."));
        ui.sync_layout(&mut layers, 1280, 960);
        let filter = layers
            .layer(ui.mwnd.layer.unwrap())
            .unwrap()
            .sprite(ui.mwnd.name.waku.filter_sprite.unwrap())
            .unwrap();
        assert_eq!((filter.x, filter.y), (14, 595));
        assert!(matches!(
            filter.size_mode,
            SpriteSizeMode::Explicit {
                width: 290,
                height: 88,
            }
        ));
    }

    #[test]
    fn centered_name_waku_aligns_using_loaded_waku_texture_width() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        let mut projection = MwndProjectionState {
            window_pos: Some((7, 727)),
            window_size: Some((1906, 353)),
            name_waku_no: Some(1),
            name_extend_type: 0,
            name_window_align: 1,
            name_window_pos: (618, 39),
            name_window_size: (556, 54),
            name_window_rect: (-278, 0, 278, 54),
            name_message_pos: (0, 9),
            name_filter_margin: Some((0, 0, 0, 0)),
            ..Default::default()
        };
        ui.apply_mwnd_projection(&projection);
        let short_img = images.insert_image(crate::assets::RgbaImage {
            width: 276,
            height: 54,
            center_x: 0,
            center_y: 0,
            rgba: vec![0; 276 * 54 * 4],
        });
        ui.mwnd.name.waku.bg_image = Some(short_img.clone());
        ui.mwnd.name.waku.filter_image = Some(short_img);
        ui.refresh_waku_images(&mut images, Path::new("."));
        ui.sync_layout(&mut layers, 1920, 1080);

        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let bg = layer.sprite(ui.mwnd.name.waku.bg_sprite.unwrap()).unwrap();
        let filter = layer
            .sprite(ui.mwnd.name.waku.filter_sprite.unwrap())
            .unwrap();
        // base_x = 7 + 618 = 625; 276px waku centered on 625 => left = 625 - 138 = 487.
        assert_eq!((bg.x, bg.y), (487, 766));
        assert_eq!((filter.x, filter.y), (487, 766));

        let long_img = images.insert_image(crate::assets::RgbaImage {
            width: 580,
            height: 54,
            center_x: 0,
            center_y: 0,
            rgba: vec![0; 580 * 54 * 4],
        });
        ui.mwnd.name.waku.bg_image = Some(long_img.clone());
        ui.mwnd.name.waku.filter_image = Some(long_img);
        ui.refresh_waku_images(&mut images, Path::new("."));
        ui.sync_layout(&mut layers, 1920, 1080);

        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let bg = layer.sprite(ui.mwnd.name.waku.bg_sprite.unwrap()).unwrap();
        let filter = layer
            .sprite(ui.mwnd.name.waku.filter_sprite.unwrap())
            .unwrap();
        // 580px waku centered on 625 => left = 625 - 290 = 335.
        assert_eq!((bg.x, bg.y), (335, 766));
        assert_eq!((filter.x, filter.y), (335, 766));

        projection.name_waku_extend_type = 1;
        ui.apply_mwnd_projection(&projection);
        assert_eq!(ui.name_layout(1920, 1080).0, (347, 766, 556, 54));
    }

    #[test]
    fn projected_name_window_respects_the_saved_visibility_flag() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        let mut projection = MwndProjectionState {
            open: true,
            name_waku_no: Some(0),
            name_text: "Speaker".to_string(),
            ..Default::default()
        };
        let script = ScriptRuntimeState::default();
        let syscom = SyscomRuntimeState::default();
        for appear in [false, true] {
            projection.name_appear = appear;
            ui.apply_mwnd_projection(&projection);
            ui.tick_mwnd_only(
                &mut layers,
                &mut images,
                Path::new("."),
                1280,
                720,
                &script,
                &syscom,
            );
            let filter = layers
                .layer(ui.mwnd.layer.unwrap())
                .unwrap()
                .sprite(ui.mwnd.name.waku.filter_sprite.unwrap())
                .unwrap();
            assert_eq!(filter.visible, appear);
        }
    }

    #[test]
    fn promoted_message_window_has_one_reveal_clock() {
        let mut ui = UiRuntime::default();
        let mut layers = crate::layer::LayerManager::new();
        let first = (49, 0, 0);
        let next = (49, 1, 0);
        let projection = || MwndProjectionState {
            open: true,
            msg_text: "abcdefghij".into(),
            ..Default::default()
        };
        ui.apply_mwnd_projection_set(
            &mut layers,
            vec![(first, projection()), (next, projection())],
            Some(first),
        );
        let child = ui.mwnd_instances.get_mut(&next).unwrap();
        child.mwnd.msg.visible_chars = 9;
        ui.apply_mwnd_projection_set(&mut layers, vec![(next, projection())], Some(next));
        assert_eq!(ui.mwnd_reveal_counts(), vec![(next, 0)]);
    }

    #[test]
    fn identical_mwnd_projection_does_not_rasterize_text_again() {
        let mut ui = UiRuntime::default();
        let mut projection = MwndProjectionState {
            window_size: Some((1280, 240)),
            message_pos: Some((40, 32)),
            msg_text: "test".to_string(),
            ..Default::default()
        };

        ui.apply_mwnd_projection(&projection);
        ui.mwnd.msg.text_dirty = false;
        ui.mwnd.name.text_dirty = false;

        ui.apply_mwnd_projection(&projection);

        assert!(!ui.mwnd.msg.text_dirty);
        assert!(!ui.mwnd.name.text_dirty);

        projection.window_size = Some((1024, 240));
        ui.apply_mwnd_projection(&projection);
        assert!(ui.mwnd.msg.text_dirty);
        assert!(ui.mwnd.name.text_dirty);
    }

    #[test]
    fn backlog_text_is_sorted_above_background_and_filter() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        ui.set_msg_back_projection(Some(MsgBackUiProjection {
            window_x: 0,
            window_y: 0,
            window_w: 1280,
            window_h: 720,
            disp_margin: (0, 0, 0, 0),
            msg_pos: 100,
            moji_size: 24,
            moji_space: Some((0, 10)),
            order: 10000,
            // Typical Siglus values: filter 0, frame 10, text 50.
            filter_layer_rep: 0,
            waku_layer_rep: 10,
            moji_layer_rep: 50,
            waku_file: None,
            filter_file: None,
            filter_margin: (0, 0, 0, 0),
            filter_rgba: (0, 0, 0, 0),
            filter_config_rgba: (0, 0, 0, 0),
            text_entries: vec![MsgBackTextProjection {
                history_index: 0,
                text: "backlog".to_string(),
                x: 100,
                y: 0,
                width: 400,
                height: 400,
                style: TextStyle::default(),
            }],
            separators: Vec::new(),
            koe_buttons: Vec::new(),
            load_buttons: Vec::new(),
            close_btn_file: None,
            close_btn_pos: (0, 0),
            msg_up_btn_file: None,
            msg_up_btn_pos: (0, 0),
            msg_down_btn_file: None,
            msg_down_btn_pos: (0, 0),
            slider_file: None,
            slider_rect: (0, 0, 0, 0),
            slider_pos: (0, 0),
            ex_btn_files: [None, None, None, None],
            ex_btn_pos: [(0, 0); 4],
            ..Default::default()
        }));
        ui.sync_msg_back_ui(&mut layers, &mut images, Path::new("."));

        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let waku_order = layer
            .sprite(ui.msg_back.waku_sprite.unwrap())
            .unwrap()
            .order;
        let filter_order = layer
            .sprite(ui.msg_back.filter_sprite.unwrap())
            .unwrap()
            .order;
        let text_order = layer
            .sprite(
                ui.msg_back.text_entries[0]
                    .sprite
                    .expect("backlog text sprite"),
            )
            .unwrap()
            .order;

        // C_elm_msg_back renders glyphs at (MSGBK.ORDER, MWND.MOJI_LAYER_REP).
        assert_eq!(text_order, msg_back_packed_sorter_key(10000, 50));
        assert!(
            text_order > waku_order,
            "backlog text must draw over MSGBK.BACK_FILE"
        );
        assert!(
            text_order > filter_order,
            "backlog text must draw over the filter"
        );
    }

    #[test]
    fn frameless_mwnd_hides_filter_and_skips_solid_fallback() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        let script = crate::runtime::globals::ScriptRuntimeState::default();
        let syscom = crate::runtime::globals::SyscomRuntimeState::default();

        ui.apply_mwnd_projection(&MwndProjectionState {
            msg_waku_no: Some(-1),
            window_pos: Some((0, 0)),
            window_size: Some((1920, 1080)),
            open: true,
            msg_text: "centered novel line".to_string(),
            ..Default::default()
        });
        ui.tick_mwnd_only(
            &mut layers,
            &mut images,
            Path::new("."),
            1920,
            1080,
            &script,
            &syscom,
        );

        assert!(!ui.mwnd.waku_active);
        assert!(ui.mwnd.waku.solid_filter_image.is_none());
        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let filter = layer
            .sprite(ui.mwnd.waku.filter_sprite.unwrap())
            .unwrap();
        assert!(!filter.visible);
    }

    #[test]
    fn zero_alpha_solid_filter_stays_transparent_with_config_tr() {
        let mut ui = UiRuntime::default();
        let mut images = crate::image_manager::ImageManager::new(PathBuf::from("."));
        let mut layers = crate::layer::LayerManager::new();
        let script = crate::runtime::globals::ScriptRuntimeState::default();
        let mut syscom = crate::runtime::globals::SyscomRuntimeState::default();
        syscom.config_int.insert(93, 204); // GET_FILTER_COLOR_A

        ui.apply_mwnd_projection(&MwndProjectionState {
            msg_waku_no: Some(2),
            window_pos: Some((0, 0)),
            window_size: Some((1920, 1080)),
            filter_color: Some((0, 0, 0, 0)),
            filter_config_color: true,
            filter_config_tr: true,
            open: true,
            ..Default::default()
        });
        ui.tick_mwnd_only(
            &mut layers,
            &mut images,
            Path::new("."),
            1920,
            1080,
            &script,
            &syscom,
        );

        assert!(ui.mwnd.waku_active);
        assert!(ui.mwnd.waku.solid_filter_image.is_none());
        let layer = layers.layer(ui.mwnd.layer.unwrap()).unwrap();
        let filter = layer
            .sprite(ui.mwnd.waku.filter_sprite.unwrap())
            .unwrap();
        assert!(!filter.visible);
        assert_eq!(filter.tr, 0);

        // Textured filter with FILTER_CONFIG_TR=1 composes base 255 with config 204 -> 204.
        ui.mwnd.waku.filter_image = Some(images.solid_rgba((255, 255, 255, 255)));
        ui.tick_mwnd_only(
            &mut layers,
            &mut images,
            Path::new("."),
            1920,
            1080,
            &script,
            &syscom,
        );
        let filter = layers
            .layer(ui.mwnd.layer.unwrap())
            .unwrap()
            .sprite(ui.mwnd.waku.filter_sprite.unwrap())
            .unwrap();
        assert!(filter.visible);
        assert_eq!(filter.tr, 204);
    }
}
