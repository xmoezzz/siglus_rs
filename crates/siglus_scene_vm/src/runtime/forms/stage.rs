//! Global Stage form handler aligned to the original C++ Stage/Object/MWND/Group/BTNSELITEM split.
//!
//! This module uses explicit selector and operation dispatch only.

use crate::runtime::wait::CounterOwner;
use anyhow::Result;

use crate::runtime::globals::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::image_manager::ImageHandle;
use crate::layer::{LayerId, SpriteFit, SpriteId, SpriteSizeMode};
use crate::mesh3d::load_mesh_asset;
use crate::runtime::Value;
use crate::runtime::constants;
use crate::runtime::globals::{
    BtnSelItemState, GroupListOpKind, GroupOpKind, GroupState, MsgBackState, MwndGlyphState,
    MwndListOpKind, MwndMessageButtonState, MwndMessagePageState, MwndOpKind, MwndRubyPendingState,
    MwndSelectionChoice, MwndSelectionState, MwndState, OBJECT_NESTED_SLOT_KEY, ObjectBackend,
    ObjectEventTarget, ObjectFrameActionState, ObjectListOpKind, ObjectOpKind, ObjectState,
    ObjectWeatherParam, PendingFrameActionFinish, ScreenEffectState, ScreenQuakeState,
    StageFormState, WorldState,
};
use crate::runtime::int_event::IntEvent;
use crate::text_render::TextSpriteLayer;

use super::super::CommandContext;
use super::codes::{int_event_list_op, int_event_op, intlist_op};
use super::int_list;
use super::prop_access;
use super::syscom;

#[derive(Debug, Clone)]
struct ResolvedGameexeNamae {
    display: String,
    color_mod: Option<i64>,
    moji_color_no: Option<i64>,
    shadow_color_no: Option<i64>,
    fuchi_color_no: Option<i64>,
}

fn non_negative_color_no(v: i64) -> Option<i64> {
    (v >= 0).then_some(v)
}

fn resolve_gameexe_namae(
    tables: &crate::runtime::tables::AssetTables,
    raw: &str,
) -> ResolvedGameexeNamae {
    for ent in &tables.namae_entries {
        if ent.source == raw {
            return ResolvedGameexeNamae {
                display: ent.display.clone(),
                color_mod: Some(ent.color_mod),
                moji_color_no: Some(if ent.moji_color_no >= 0 {
                    ent.moji_color_no
                } else {
                    tables.mwnd_render.moji_color
                }),
                shadow_color_no: Some(if ent.shadow_color_no >= 0 {
                    ent.shadow_color_no
                } else {
                    tables.mwnd_render.shadow_color
                }),
                fuchi_color_no: Some(if ent.fuchi_color_no >= 0 {
                    ent.fuchi_color_no
                } else {
                    tables.mwnd_render.fuchi_color
                }),
            };
        }
    }
    ResolvedGameexeNamae {
        display: raw.to_string(),
        color_mod: None,
        moji_color_no: None,
        shadow_color_no: None,
        fuchi_color_no: None,
    }
}

fn global_stage_alias_to_index(form_id: u32) -> Option<i64> {
    if form_id == constants::global_form::BACK {
        Some(0)
    } else if form_id == constants::global_form::FRONT {
        Some(1)
    } else if form_id == constants::global_form::NEXT {
        Some(2)
    } else {
        None
    }
}

pub(crate) fn is_stage_form_id(ctx: &CommandContext, form_id: i32) -> bool {
    let primary = ctx.ids.form_global_stage as i32;
    let canonical = crate::runtime::forms::codes::FORM_GLOBAL_STAGE as i32;
    let primary_local = if primary != 0 { primary ^ 0x4000 } else { 0 };
    let canonical_local = canonical ^ 0x4000;
    (primary != 0 && form_id == primary)
        || form_id == canonical
        || (primary != 0 && form_id == primary_local)
        || form_id == canonical_local
        || form_id == crate::runtime::constants::global_form::STAGE_DEFAULT as i32
        || form_id == crate::runtime::constants::global_form::BACK as i32
        || form_id == crate::runtime::constants::global_form::FRONT as i32
        || form_id == crate::runtime::constants::global_form::NEXT as i32
        || form_id == crate::runtime::constants::global_form::STAGE_ALIAS_37 as i32
        || form_id == crate::runtime::constants::global_form::STAGE_ALIAS_38 as i32
}

pub(crate) fn normal_stage_form_id(ctx: &CommandContext) -> u32 {
    if ctx.ids.form_global_stage != 0 {
        ctx.ids.form_global_stage
    } else {
        crate::runtime::forms::codes::FORM_GLOBAL_STAGE
    }
}

pub(crate) fn stage_storage_form_id(ctx: &CommandContext, raw_form_id: i32) -> u32 {
    let normal = normal_stage_form_id(ctx);
    let local = normal ^ EXCALL_LOCAL_NS_XOR;
    let canonical_local = crate::runtime::forms::codes::FORM_GLOBAL_STAGE ^ EXCALL_LOCAL_NS_XOR;
    if raw_form_id == local as i32 || raw_form_id == canonical_local as i32 {
        local
    } else {
        // BACK/FRONT/NEXT and old aliases all address the ordinary global
        // stage container, just as in C++ C_elm_excall only gets its own
        // container through the EXCALL child forwarding path.
        normal
    }
}

pub(crate) fn current_stage_form_id(ctx: &CommandContext) -> u32 {
    ctx.vm_call
        .as_ref()
        .and_then(|meta| meta.element.first().copied())
        .map(|raw| stage_storage_form_id(ctx, raw))
        .unwrap_or_else(|| normal_stage_form_id(ctx))
}

fn mark_cgtable_look_from_object_create(
    tables: &mut crate::runtime::tables::AssetTables,
    disabled: bool,
    name: &str,
) {
    if disabled {
        return;
    }

    // Original tnm_load_pct_d3d_sub() marks every source G00 in a composed
    // descriptor, not the descriptor string itself.
    if let Some(component_names) = crate::image_manager::g00_composite_component_names(name) {
        for component_name in component_names {
            mark_cgtable_look_from_object_create(tables, false, &component_name);
        }
        return;
    }

    let flag_no = tables
        .cgtable
        .as_ref()
        .and_then(|t| t.get_sub_from_name(name))
        .map(|e| e.flag_no);
    let Some(flag_no) = flag_no else {
        return;
    };
    if flag_no < 0 {
        return;
    }
    let idx = flag_no as usize;
    let want = tables.cgtable_flag_cnt.unwrap_or(0).max(idx + 1);
    if tables.cg_flags.len() < want {
        tables.cg_flags.resize(want, 0);
    }
    tables.cg_flags[idx] = 1;
}

fn parse_tonecurve_suffix_like_cpp(value: &str) -> Option<i64> {
    // tona3 str_to_int() accepts an optional sign followed by the leading decimal
    // run; trailing characters do not invalidate the parsed integer.
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let mut pos = 0usize;
    let mut sign = 1i64;
    match bytes[0] {
        b'+' => pos = 1,
        b'-' => {
            sign = -1;
            pos = 1;
        }
        _ => {}
    }
    if pos >= bytes.len() || !bytes[pos].is_ascii_digit() {
        return None;
    }

    let mut number = 0i64;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        number = number
            .saturating_mul(10)
            .saturating_add((bytes[pos] - b'0') as i64);
        pos += 1;
    }
    let number = number.saturating_mul(sign);
    (number > 0).then_some(number)
}

fn split_create_pct_file_name_like_cpp(file_name: &str) -> (&str, Option<i64>) {
    // C_elm_object::create_pct() treats the first `?` as a tone-curve suffix.
    // Only the text before it becomes m_op.file_path and reaches restruct_pct().
    if let Some(pos) = file_name.find('?') {
        (
            &file_name[..pos],
            parse_tonecurve_suffix_like_cpp(&file_name[pos + 1..]),
        )
    } else {
        (file_name, None)
    }
}

#[cfg(test)]
mod create_pct_file_name_tests {
    use super::split_create_pct_file_name_like_cpp;

    #[test]
    fn strips_tonecurve_suffix_from_pct_resource_name() {
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?3"),
            ("cg/foo", Some(3))
        );
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?+12tail"),
            ("cg/foo", Some(12))
        );
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?3?4"),
            ("cg/foo", Some(3))
        );
    }

    #[test]
    fn keeps_resource_split_even_when_tonecurve_is_not_positive() {
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?0"),
            ("cg/foo", None)
        );
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?-2"),
            ("cg/foo", None)
        );
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo?bad"),
            ("cg/foo", None)
        );
        assert_eq!(
            split_create_pct_file_name_like_cpp("cg/foo"),
            ("cg/foo", None)
        );
    }
}

#[derive(Debug, Clone)]
enum StageTarget {
    StageCount,
    StageOp {
        stage: i64,
        op: i64,
    },
    ChildListOp {
        stage: i64,
        child: i32,
        op: i64,
    },
    ChildItemOp {
        stage: i64,
        child: i32,
        idx: i64,
        op: i64,
        tail: Vec<i32>,
    },
    ChildItemRef {
        stage: i64,
        child: i32,
        idx: i64,
    },
}

fn load_thumb_image_id(ctx: &mut CommandContext, idx: i64) -> Option<ImageHandle> {
    let dir = crate::original_save::save_dir(&ctx.project_dir);
    for path in super::syscom::thumb_candidate_paths(&dir, idx) {
        if let Some(path) = crate::resource::resolve_game_file(&path).ok().flatten() {
            // Save thumbnails are mutable on-disk files (overwritten, copied,
            // swapped, or deleted while front-stage objects still hold the
            // previous ImageHandle). Always invalidate the path cache entry so
            // back-stage rebuilds pick up the updated thumbnail immediately.
            ctx.images.invalidate_file(&path);
            if let Ok(img_id) = ctx.images.load_file(&path, 0) {
                return Some(img_id);
            }
        }
    }
    None
}

fn insert_capture_image_id(
    ctx: &mut CommandContext,
    prefer_object_capture: bool,
) -> anyhow::Result<ImageHandle> {
    if prefer_object_capture && let Some(img) = ctx.globals.capture_for_object_image.clone() {
        return Ok(ctx.images.insert_image(img));
    }
    // Tweet and save-thumbnail captures are separate C++ texture channels and
    // must never leak into OBJECT.CREATE_CAPTURE.
    let cap = ctx.capture_frame_rgba()?;
    Ok(ctx.images.insert_image(cap))
}

fn parse_mwnd_selection_args(
    script_args: &[Value],
    rhs: Option<&Value>,
) -> Vec<MwndSelectionChoice> {
    let mut choices = Vec::new();
    let mut field = 0;
    for arg in script_args
        .iter()
        .chain(rhs.filter(|_| script_args.is_empty()))
    {
        match arg.unwrap_named() {
            Value::Str(text) => {
                choices.push(MwndSelectionChoice {
                    text: text.clone(),
                    ..Default::default()
                });
                field = 1;
            }
            Value::Int(v) => {
                if let Some(item) = choices.last_mut() {
                    match field {
                        1 => item.kind = *v,
                        2 => item.color = *v,
                        _ => {}
                    }
                }
                field += 1;
            }
            Value::List(items) => {
                choices.extend(parse_mwnd_selection_args(items, None));
                field = 0;
            }
            _ => {}
        }
    }
    choices
}

pub(crate) fn clear_after_selection(ctx: &mut CommandContext, target: (u32, i64, usize)) {
    let (form, stage, window) = target;
    with_stage_state(ctx, form, |ctx, st| {
        let Some(m) = st
            .mwnd_lists
            .get_mut(&stage)
            .and_then(|list| list.get_mut(window))
        else {
            return;
        };
        if m.novel_mode == 1 {
            apply_mwnd_novel_clear(ctx, m);
        } else {
            mark_mwnd_clear_ready(ctx, m);
        }
    });
}

fn choice_grid(m: &MwndState, count: usize) -> (i64, i64, i64) {
    let (width, height) = mwnd_message_extent(m);
    let size = mwnd_current_moji_size(m);
    let sy = m.moji_space.unwrap_or((-1, 10)).1;
    let step = (size + sy).max(1);
    let rows = ((height - m.cursor_pos.1 + sy) / step).max(1);
    let columns = ((count as i64 - 1) / rows + 1).max(1);
    (rows, width / columns, step)
}

fn layout_mwnd_choices(ctx: &CommandContext, m: &MwndState, items: &mut [MwndSelectionChoice]) {
    let (rows, column_width, step) = choice_grid(m, items.len());
    let size = mwnd_current_moji_size(m);
    let sx = m.moji_space.unwrap_or((-1, 10)).0;
    let top = m.cursor_pos.1;
    let profile = ctx.font_cache.layout_profile();
    let mut slot = 0;
    for item in items {
        if item.kind == 0 {
            continue;
        }
        let mut line = MwndState {
            default_moji_color: if item.color >= 0 {
                item.color
            } else {
                m.default_moji_color
            },
            default_shadow_color: m.default_shadow_color,
            default_fuchi_color: m.default_fuchi_color,
            ..Default::default()
        };
        let mut x = 0;
        for token in mwnd_text_tokens(&item.text, profile) {
            mwnd_append_glyph(
                ctx,
                &mut line,
                token.moji_type,
                token.code,
                token.ch,
                false,
                x,
                0,
                size,
            );
            x += if token.moji_type != 0 {
                size
            } else if profile.uses_font_metrics(token.ch) {
                ctx.font_cache.display_cell_width(token.ch, size)
            } else {
                match profile.columns(token.ch) {
                    0 => 0,
                    1 => size / 2,
                    _ => size,
                }
            };
        }
        item.glyphs = line.glyphs;
        item.size = ((x - sx).max(0), size);
        item.pos = if m.mwnd_extend_type == 1 {
            (0, top + slot * step)
        } else {
            (slot / rows * column_width, top + slot % rows * step)
        };
        slot += 1;
    }
}

pub(crate) fn mwnd_selection_hit(m: &MwndState, x: i64, y: i64) -> Option<usize> {
    let sel = m.selection.as_ref()?;
    let (_, column_width, step) = choice_grid(m, sel.choices.len());
    let w = if m.mwnd_extend_type == 1 {
        sel.choices.iter().map(|c| c.size.0).max().unwrap_or(0)
    } else {
        column_width
    };
    sel.choices.iter().position(|c| {
        c.kind == 1 && (0..w).contains(&(x - c.pos.0)) && (0..step).contains(&(y - c.pos.1))
    })
}

/// Stage aliases address a concrete list without an explicit stage index.
fn parse_alias_list_size(chain: &[i32], object: i32) -> Option<StageTarget> {
    let [alias, child, op] = *chain else {
        return None;
    };
    let is_object_size = child == object && op == constants::OBJECTLIST_GET_SIZE;
    let is_effect_size =
        child == super::codes::STAGE_ELM_EFFECT && op == constants::EFFECTLIST_GET_SIZE;
    if !is_object_size && !is_effect_size {
        return None;
    }
    Some(StageTarget::ChildListOp {
        stage: global_stage_alias_to_index(alias as u32)?,
        child,
        op: i64::from(op),
    })
}

#[cfg(test)]
mod alias_object_list_tests {
    use super::*;
    use crate::runtime::VmCallMeta;

    fn context_with_object_lists(lens: [usize; 3]) -> CommandContext {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        let form_id = normal_stage_form_id(&ctx);
        let st = stage_state_mut(&mut ctx, form_id);
        st.initialized_from_gameexe = true;
        for (stage, len) in lens.into_iter().enumerate() {
            st.object_lists
                .insert(stage as i64, vec![ObjectState::default(); len]);
        }
        ctx
    }

    fn call(ctx: &mut CommandContext, element: Vec<i32>) -> Result<bool> {
        ctx.vm_call = Some(VmCallMeta {
            element,
            al_id: 0,
            ret_form: crate::runtime::forms::prop_access::FM_INT,
        });
        dispatch(ctx, &[])
    }

    #[test]
    fn alias_object_list_size_reads_the_alias_stage() {
        let object = crate::runtime::forms::codes::STAGE_ELM_OBJECT;
        let get_size = constants::OBJECTLIST_GET_SIZE;
        for (alias, len) in [
            (constants::global_form::BACK, 4),
            (constants::global_form::FRONT, 5),
            (constants::global_form::NEXT, 6),
        ] {
            let mut ctx = context_with_object_lists([4, 5, 6]);
            assert!(call(&mut ctx, vec![alias as i32, object, get_size]).unwrap());
            assert!(matches!(ctx.stack.pop(), Some(Value::Int(n)) if n == len));
            assert!(ctx.stack.is_empty());
        }
    }
}

fn parse_target(ctx: &CommandContext, chain: &[i32]) -> Option<StageTarget> {
    if let Some((_stage_form_id, translated)) = super::excall::translate_stage_element(ctx, chain) {
        return parse_target(ctx, &translated);
    }
    if chain.is_empty() || !is_stage_form_id(ctx, chain[0]) {
        return None;
    }
    if chain.len() == 1 {
        return Some(StageTarget::StageCount);
    }
    let elm_array = if ctx.ids.elm_array != 0 {
        ctx.ids.elm_array
    } else {
        crate::runtime::forms::codes::ELM_ARRAY
    };
    let stage_object = if ctx.ids.stage_elm_object != 0 {
        ctx.ids.stage_elm_object
    } else {
        crate::runtime::forms::codes::STAGE_ELM_OBJECT
    };
    let objectlist_get_size = constants::OBJECTLIST_GET_SIZE;
    let objectlist_resize = constants::OBJECTLIST_RESIZE;
    if let Some(target) = parse_alias_list_size(chain, stage_object) {
        return Some(target);
    }
    if chain.len() < 4 || chain[1] != elm_array {
        // Global aliases are concrete stages in the original engine:
        // BACK=0, FRONT=1, NEXT=2. Do not collapse FRONT/NEXT into BACK.
        if chain.len() >= 4
            && chain[2] == elm_array
            && let Some(stage) = global_stage_alias_to_index(chain[0] as u32)
        {
            if chain.len() == 4 {
                return Some(StageTarget::ChildItemRef {
                    stage,
                    child: chain[1],
                    idx: chain[3] as i64,
                });
            }
            return Some(StageTarget::ChildItemOp {
                stage,
                child: chain[1],
                idx: chain[3] as i64,
                op: chain[4] as i64,
                tail: chain.get(5..).unwrap_or(&[]).to_vec(),
            });
        }
        // Same-version decomp-confirmed testcase shape:
        // [FORM_STAGE_ALIAS, child_code, ELM_ARRAY, stage_idx, ...]
        if chain.len() >= 4 && chain[2] == elm_array {
            let child = chain[1];
            let stage = chain[3] as i64;
            if chain.len() == 4 {
                return Some(StageTarget::ChildListOp {
                    stage,
                    child,
                    op: 0,
                });
            }
            if child == stage_object && chain.len() >= 5 {
                let op = chain[4] as i64;
                let tail = chain.get(5..).unwrap_or(&[]).to_vec();
                if chain.len() == 5
                    && (op as i32 == objectlist_get_size || op as i32 == objectlist_resize)
                {
                    return Some(StageTarget::ChildListOp { stage, child, op });
                }
                return Some(StageTarget::ChildItemOp {
                    stage,
                    child,
                    idx: 0,
                    op,
                    tail,
                });
            }
            if chain.len() == 5 {
                return Some(StageTarget::ChildListOp {
                    stage,
                    child,
                    op: chain[4] as i64,
                });
            }
            if chain.len() >= 7 && chain[5] == elm_array {
                return Some(StageTarget::ChildItemOp {
                    stage,
                    child,
                    idx: chain[6] as i64,
                    op: chain[4] as i64,
                    tail: chain.get(7..).unwrap_or(&[]).to_vec(),
                });
            }
        }
        return None;
    }
    let stage = chain[2] as i64;
    if chain.len() == 4 {
        return Some(StageTarget::StageOp {
            stage,
            op: chain[3] as i64,
        });
    }
    let child = chain[3];
    if chain.len() == 5 {
        return Some(StageTarget::ChildListOp {
            stage,
            child,
            op: chain[4] as i64,
        });
    }
    if chain.len() >= 7 && chain[4] == elm_array {
        return Some(StageTarget::ChildItemOp {
            stage,
            child,
            idx: chain[5] as i64,
            op: chain[6] as i64,
            tail: chain.get(7..).unwrap_or(&[]).to_vec(),
        });
    }
    if chain.len() == 6 && chain[4] == elm_array {
        return Some(StageTarget::ChildItemRef {
            stage,
            child,
            idx: chain[5] as i64,
        });
    }
    None
}

fn as_i64(v: &Value) -> Option<i64> {
    v.as_i64()
}

fn as_str(v: &Value) -> Option<&str> {
    v.as_str()
}

fn positional_i64(args: &[Value], idx: usize) -> Option<i64> {
    args.iter()
        .filter(|v| !matches!(v, Value::NamedArg { .. }))
        .filter_map(Value::as_i64)
        .nth(idx)
}

fn named_i64(args: &[Value], id: i32) -> Option<i64> {
    args.iter().find_map(|v| match v {
        Value::NamedArg { id: got, value } if *got == id => value.as_i64(),
        _ => None,
    })
}

fn env_flag_true(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

fn sg_debug_enabled_local() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| env_is_set!("SG_DEBUG"))
}

fn config_button_trace_enabled_local() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| env_flag_true("SG_CONFIG_BUTTON_TRACE"))
}

fn sg_title_hit_trace_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| env_is_set!("SG_TITLE_HIT_TRACE"))
}

fn trace_object_slot_enabled(slot: usize) -> bool {
    static SLOTS: OnceLock<Vec<usize>> = OnceLock::new();
    SLOTS
        .get_or_init(|| {
            std::env::var("SG_TRACE_OBJECT_SLOT")
                .ok()
                .map(|raw| {
                    raw.split(',')
                        .filter_map(|s| s.trim().parse::<usize>().ok())
                        .collect()
                })
                .unwrap_or_default()
        })
        .contains(&slot)
}

macro_rules! sg_debug_stage {
    ($($arg:tt)*) => {{
        if sg_debug_enabled_local() {
            eprintln!("[SG_DEBUG][STAGE] {}", format_args!($($arg)*));
        }
    }};
}

fn sg_mwnd_object_trace_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| env_flag_true("SG_MWND_OBJECT_TRACE"))
}

macro_rules! sg_mwnd_object_trace {
    ($($arg:tt)*) => {{
        if sg_mwnd_object_trace_enabled() {
            eprintln!(
                "[SG_DEBUG][MWND_OBJECT_TRACE][STAGE] {}",
                format_args!($($arg)*)
            );
        }
    }};
}

macro_rules! sg_cgm_coord_trace {
    ($ctx:expr, $($arg:tt)*) => {{
        if sg_debug_enabled_local() {
            let scene = $ctx.current_scene_name.as_deref().unwrap_or("<none>");
            let scene_no = $ctx
                .current_scene_no
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".to_string());
            eprintln!(
                "[SG_DEBUG][CGM_COORD_TRACE][STAGE] scene={} scene_no={} line={} {}",
                scene,
                scene_no,
                $ctx.current_line_no,
                format_args!($($arg)*)
            );
        }
    }};
}

fn config_tr_write_trace_file(file: Option<&str>) -> bool {
    let Some(name) = file else {
        return false;
    };
    name.starts_with("mn_sm_menu_cbox")
        || name.starts_with("mn_cfa_tab_pbtn")
        || name.starts_with("mn_cfb_")
        || name.starts_with("mn_cfe_")
        || name.starts_with("mn_tt_menu")
        || name.starts_with("mn_tt_copy")
}

fn config_tr_write_trace_object(obj_idx: usize, obj: &ObjectState) -> bool {
    if !sg_debug_enabled_local() {
        return false;
    }
    let slot = obj.runtime_slot_or(obj_idx);
    (100057..=100067).contains(&slot) || config_tr_write_trace_file(obj.file_name.as_deref())
}

fn config_tr_file_label(obj: &ObjectState) -> &str {
    obj.file_name.as_deref().unwrap_or("-")
}

fn config_tr_write_trace(ctx: &CommandContext, msg: impl AsRef<str>) {
    if sg_debug_enabled_local() {
        let scene = ctx.current_scene_name.as_deref().unwrap_or("<none>");
        let scene_no = ctx
            .current_scene_no
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".to_string());
        eprintln!(
            "[SG_DEBUG][CONFIG_TR_WRITE_TRACE] scene={} scene_no={} line={} {}",
            scene,
            scene_no,
            ctx.current_line_no,
            msg.as_ref()
        );
    }
}

fn trace_config_visual_prop_write(
    ctx: &CommandContext,
    stage_idx: i64,
    obj_idx: usize,
    runtime_slot: usize,
    obj: &ObjectState,
    prop: &str,
    old_value: i64,
    new_value: i64,
    reason: &str,
) {
    if config_tr_write_trace_object(obj_idx, obj) {
        config_tr_write_trace(
            ctx,
            format!(
                "kind=PROP_WRITE reason={} stage={} obj_idx={} runtime_slot={} file={} prop={} old={} new={} disp={} tr={} alpha={} backend={:?} used={} children={}",
                reason,
                stage_idx,
                obj_idx,
                runtime_slot,
                config_tr_file_label(obj),
                prop,
                old_value,
                new_value,
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
                obj.backend,
                obj.used,
                obj.runtime.child_objects.len(),
            ),
        );
    }
}

fn trace_config_event_subop(
    ctx: &CommandContext,
    stage_idx: i64,
    obj_idx: usize,
    runtime_slot: usize,
    obj: &ObjectState,
    op: i32,
    subop: i32,
    script_args: &[Value],
    ev: &IntEvent,
    reason: &str,
) {
    if !config_tr_write_trace_object(obj_idx, obj) {
        return;
    }
    let prop = if ctx.ids.obj_tr_eve != 0 && op == ctx.ids.obj_tr_eve {
        "TR_EVE"
    } else if ctx.ids.obj_tr_rep_eve != 0 && op == ctx.ids.obj_tr_rep_eve {
        "TR_REP_EVE"
    } else {
        return;
    };
    config_tr_write_trace(
        ctx,
        format!(
            "kind=EVENT_SUBOP reason={} stage={} obj_idx={} runtime_slot={} file={} op={} prop={} subop={} args={:?} event=[{}] base_disp={} base_tr={} base_alpha={}",
            reason,
            stage_idx,
            obj_idx,
            runtime_slot,
            config_tr_file_label(obj),
            op,
            prop,
            subop,
            script_args,
            stage_event_state(ev),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
        ),
    );
}

fn trace_config_event_subop_raw(
    ctx: &CommandContext,
    stage_idx: i64,
    obj_idx: usize,
    runtime_slot: usize,
    file_label: &str,
    op: i32,
    subop: i32,
    script_args: &[Value],
    ev: &IntEvent,
    base_disp: i64,
    base_tr: i64,
    base_alpha: i64,
    reason: &str,
) {
    if !sg_debug_enabled_local() {
        return;
    }
    let prop = if ctx.ids.obj_tr_eve != 0 && op == ctx.ids.obj_tr_eve {
        "TR_EVE"
    } else if ctx.ids.obj_tr_rep_eve != 0 && op == ctx.ids.obj_tr_rep_eve {
        "TR_REP_EVE"
    } else {
        return;
    };
    config_tr_write_trace(
        ctx,
        format!(
            "kind=EVENT_SUBOP reason={} stage={} obj_idx={} runtime_slot={} file={} op={} prop={} subop={} args={:?} event=[{}] base_disp={} base_tr={} base_alpha={}",
            reason,
            stage_idx,
            obj_idx,
            runtime_slot,
            file_label,
            op,
            prop,
            subop,
            script_args,
            stage_event_state(ev),
            base_disp,
            base_tr,
            base_alpha,
        ),
    );
}

fn mwnd_state_trace_event(
    ctx: &CommandContext,
    reason: &str,
    stage_idx: i64,
    mwnd_idx: usize,
    old_open: bool,
    new_open: bool,
    m: &MwndState,
) {
    if !sg_debug_enabled_local() {
        return;
    }
    let scene = ctx.current_scene_name.as_deref().unwrap_or("<none>");
    let scene_no = ctx
        .current_scene_no
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".to_string());
    eprintln!(
        "[SG_DEBUG][MWND_STATE_TRACE] scene={} scene_no={} line={} reason={} stage={} mwnd={} old_open={} new_open={} buttons={} faces={} objects={} waku={} filter={} pos={:?} size={:?} open_anim=({}, {}) close_anim=({}, {}) selection={} msg_len={} name_len={}",
        scene,
        scene_no,
        ctx.current_line_no,
        reason,
        stage_idx,
        mwnd_idx,
        old_open,
        new_open,
        m.button_list.len(),
        m.face_list.len(),
        m.object_list.len(),
        if m.waku_file.is_empty() {
            "-"
        } else {
            m.waku_file.as_str()
        },
        if m.filter_file.is_empty() {
            "-"
        } else {
            m.filter_file.as_str()
        },
        m.window_pos,
        m.window_size,
        m.open_anime_type,
        m.open_anime_time,
        m.close_anime_type,
        m.close_anime_time,
        m.selection.is_some(),
        m.msg_text.len(),
        m.name_text.len(),
    );
}

fn mwnd_state_trace_copy(
    ctx: &CommandContext,
    reason: &str,
    dst_stage: i64,
    mwnd_idx: usize,
    dst_old_open: bool,
    src: &MwndState,
) {
    if !sg_debug_enabled_local() {
        return;
    }
    let scene = ctx.current_scene_name.as_deref().unwrap_or("<none>");
    let scene_no = ctx
        .current_scene_no
        .map(|v| v.to_string())
        .unwrap_or_else(|| "-".to_string());
    eprintln!(
        "[SG_DEBUG][MWND_STATE_TRACE][COPY] scene={} scene_no={} line={} reason={} dst_stage={} mwnd={} dst_old_open={} dst_new_open={} src_buttons={} src_faces={} src_objects={} src_waku={} src_filter={} src_pos={:?} src_size={:?}",
        scene,
        scene_no,
        ctx.current_line_no,
        reason,
        dst_stage,
        mwnd_idx,
        dst_old_open,
        src.open,
        src.button_list.len(),
        src.face_list.len(),
        src.object_list.len(),
        if src.waku_file.is_empty() {
            "-"
        } else {
            src.waku_file.as_str()
        },
        if src.filter_file.is_empty() {
            "-"
        } else {
            src.filter_file.as_str()
        },
        src.window_pos,
        src.window_size,
    );
}

fn stage_event_state(ev: &IntEvent) -> String {
    format!(
        "value={} cur={} start={} end={} cur_time={} end_time={} delay={} loop_type={} speed={} real={} active={}",
        ev.value,
        ev.cur_value,
        ev.start_value,
        ev.end_value,
        ev.cur_time,
        ev.end_time,
        ev.delay_time,
        ev.loop_type,
        ev.speed_type,
        ev.real_flag,
        ev.check_event(),
    )
}

fn object_file_is_cgm(file: &str) -> bool {
    file.to_ascii_lowercase().contains("cgm_")
}

fn default_for_ret_form(ret_form: i64) -> Value {
    if prop_access::ret_form_is_string(ret_form) {
        Value::Str(String::new())
    } else {
        Value::Int(0)
    }
}

fn push_ok(ctx: &mut CommandContext, ret_form: Option<i64>) {
    match ret_form {
        Some(0) | None => ctx.stack.push(Value::Int(0)),
        Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
    }
}

fn stage_effect_event_mut<'a>(
    ids: &crate::runtime::constants::RuntimeConstants,
    effect: &'a mut ScreenEffectState,
    op: i32,
) -> Option<&'a mut IntEvent> {
    match op {
        s if s == ids.effect_x || s == ids.effect_x_eve => Some(&mut effect.x),
        s if s == ids.effect_y || s == ids.effect_y_eve => Some(&mut effect.y),
        s if s == ids.effect_z || s == ids.effect_z_eve => Some(&mut effect.z),
        s if s == ids.effect_mono || s == ids.effect_mono_eve => Some(&mut effect.mono),
        s if s == ids.effect_reverse || s == ids.effect_reverse_eve => Some(&mut effect.reverse),
        s if s == ids.effect_bright || s == ids.effect_bright_eve => Some(&mut effect.bright),
        s if s == ids.effect_dark || s == ids.effect_dark_eve => Some(&mut effect.dark),
        s if s == ids.effect_color_r || s == ids.effect_color_r_eve => Some(&mut effect.color_r),
        s if s == ids.effect_color_g || s == ids.effect_color_g_eve => Some(&mut effect.color_g),
        s if s == ids.effect_color_b || s == ids.effect_color_b_eve => Some(&mut effect.color_b),
        s if s == ids.effect_color_rate || s == ids.effect_color_rate_eve => {
            Some(&mut effect.color_rate)
        }
        s if s == ids.effect_color_add_r || s == ids.effect_color_add_r_eve => {
            Some(&mut effect.color_add_r)
        }
        s if s == ids.effect_color_add_g || s == ids.effect_color_add_g_eve => {
            Some(&mut effect.color_add_g)
        }
        s if s == ids.effect_color_add_b || s == ids.effect_color_add_b_eve => {
            Some(&mut effect.color_add_b)
        }
        _ => None,
    }
}

fn stage_effect_prop_mut<'a>(
    ids: &crate::runtime::constants::RuntimeConstants,
    effect: &'a mut ScreenEffectState,
    op: i32,
) -> Option<&'a mut i32> {
    match op {
        s if s == ids.effect_wipe_copy => Some(&mut effect.wipe_copy),
        s if s == ids.effect_wipe_erase => Some(&mut effect.wipe_erase),
        s if s == ids.effect_begin_order => Some(&mut effect.begin_order),
        s if s == ids.effect_begin_layer => Some(&mut effect.begin_layer),
        s if s == ids.effect_end_order => Some(&mut effect.end_order),
        s if s == ids.effect_end_layer => Some(&mut effect.end_layer),
        _ => None,
    }
}

fn dispatch_stage_effect_op(
    ctx: &mut CommandContext,
    effect: &mut ScreenEffectState,
    stage_form_id: u32,
    stage_idx: i64,
    effect_index: usize,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    let ids = ctx.ids.clone();
    if op == ids.effect_init {
        effect.reinit();
        push_ok(ctx, ret_form);
        return true;
    }

    if !tail.is_empty() {
        if let Some(ev) = stage_effect_event_mut(&ids, effect, op) {
            if let Some(()) =
                dispatch_int_event_arg_slot(ctx, ev, tail, script_args, rhs, al_id, ret_form)
            {
                return true;
            }
            if let Some(action) = dispatch_int_event_subop(ev, tail[0], script_args, al_id) {
                match action {
                    IntEventDispatchAction::Done if tail[0] == int_event_op::CHECK => {
                        ctx.push(Value::Int(i64::from(ev.check_event())));
                    }
                    IntEventDispatchAction::Done => {
                        ctx.stack.push(default_for_ret_form(ret_form.unwrap_or(0)))
                    }
                    IntEventDispatchAction::Wait { key_skip } => {
                        ctx.wait.wait_stage_effect(
                            stage_form_id,
                            stage_idx,
                            effect_index,
                            op,
                            key_skip,
                            key_skip,
                        );
                    }
                }
                return true;
            }
        }
        return false;
    }

    if let Some(ev) = stage_effect_event_mut(&ids, effect, op) {
        match al_id {
            Some(0) => ctx.stack.push(Value::Int(ev.get_value() as i64)),
            Some(1) => {
                let value = crate::runtime::globals::normalize_screen_effect_scalar(
                    &ids,
                    op,
                    rhs.or_else(|| script_args.first())
                        .and_then(as_i64)
                        .unwrap_or(0) as i32,
                );
                ev.set_value(value);
                ev.frame();
                push_ok(ctx, ret_form);
            }
            _ => push_ok(ctx, ret_form),
        }
        return true;
    }

    if let Some(slot) = stage_effect_prop_mut(&ids, effect, op) {
        match al_id {
            Some(0) => ctx.stack.push(Value::Int(*slot as i64)),
            Some(1) => {
                let mut value = rhs
                    .or_else(|| script_args.first())
                    .and_then(as_i64)
                    .unwrap_or(0) as i32;
                if op == ids.effect_wipe_copy || op == ids.effect_wipe_erase {
                    value = if value != 0 { 1 } else { 0 };
                }
                *slot = value;
                push_ok(ctx, ret_form);
            }
            _ => push_ok(ctx, ret_form),
        }
        return true;
    }

    false
}

fn dispatch_stage_effect_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    if op == constants::EFFECTLIST_RESIZE {
        let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
        st.ensure_effect_list(stage_idx, n);
        push_ok(ctx, ret_form);
        return true;
    }
    if op == constants::EFFECTLIST_GET_SIZE {
        let n = st
            .effect_lists
            .get(&stage_idx)
            .map(|v| v.len())
            .unwrap_or(0);
        ctx.stack.push(Value::Int(n as i64));
        return true;
    }
    false
}

fn dispatch_stage_effect_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_form_id: u32,
    stage_idx: i64,
    idx: usize,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    extend_stage_effect_list_at_least(st, stage_idx, idx + 1);
    let list = st.effect_lists.get_mut(&stage_idx).unwrap();
    let effect = &mut list[idx];
    // Bare item references use ChildItemRef. Opcode zero here is EFFECT.X.
    dispatch_stage_effect_op(
        ctx,
        effect,
        stage_form_id,
        stage_idx,
        idx,
        op,
        tail,
        script_args,
        rhs,
        al_id,
        ret_form,
    )
}

fn last_script_list_arg(script_args: &[Value]) -> Option<&Vec<Value>> {
    script_args.last().and_then(|v| match v.unwrap_named() {
        Value::List(list) => Some(list),
        _ => None,
    })
}

fn quake_start_kind(op: i32) -> Option<(bool, bool, bool)> {
    match op {
        constants::QUAKE_START => Some((false, false, false)),
        constants::QUAKE_START_WAIT => Some((false, true, false)),
        constants::QUAKE_START_WAIT_KEY => Some((false, true, true)),
        constants::QUAKE_START_NOWAIT => Some((false, false, false)),
        constants::QUAKE_START_ALL => Some((true, false, false)),
        constants::QUAKE_START_ALL_WAIT => Some((true, true, false)),
        constants::QUAKE_START_ALL_WAIT_KEY => Some((true, true, true)),
        constants::QUAKE_START_ALL_NOWAIT => Some((true, false, false)),
        _ => None,
    }
}

fn dispatch_stage_quake_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    idx: usize,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    extend_stage_quake_list_at_least(st, stage_idx, idx + 1);
    let list = st.quake_lists.get_mut(&stage_idx).unwrap();
    let quake: &mut ScreenQuakeState = &mut list[idx];

    if let Some((all_range, wait_flag, key_flag)) = quake_start_kind(op) {
        let quake_type = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
        let time = script_args.get(1).and_then(as_i64).unwrap_or(1000);
        let cnt = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
        let end_cnt = script_args.get(3).and_then(as_i64).unwrap_or(0) as i32;
        quake.begin_order = if all_range { i32::MIN } else { 0 };
        quake.end_order = if all_range { i32::MAX } else { 0 };
        if script_args.len() >= 6 {
            quake.begin_order = script_args
                .get(4)
                .and_then(as_i64)
                .unwrap_or(quake.begin_order as i64) as i32;
            quake.end_order = script_args
                .get(5)
                .and_then(as_i64)
                .unwrap_or(quake.end_order as i64) as i32;
        }
        let opt = last_script_list_arg(script_args);
        quake.power = opt
            .and_then(|list| list.first())
            .and_then(as_i64)
            .unwrap_or(0) as i32;
        if quake_type == 2 {
            quake.center_x = opt
                .and_then(|list| list.get(1))
                .and_then(as_i64)
                .unwrap_or(0) as i32;
            quake.center_y = opt
                .and_then(|list| list.get(2))
                .and_then(as_i64)
                .unwrap_or(0) as i32;
            quake.vec = 0;
        } else {
            quake.vec = opt
                .and_then(|list| list.get(1))
                .and_then(as_i64)
                .unwrap_or(0) as i32;
            quake.center_x = 0;
            quake.center_y = 0;
        }
        quake.start_kind(quake_type, time, cnt, end_cnt);
        if wait_flag {
            ctx.wait.wait_quake(
                crate::runtime::wait::QuakeWait::Stage {
                    stage_form_id: current_stage_form_id(ctx),
                    stage_idx,
                    index: idx,
                },
                key_flag,
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }

    match op {
        constants::QUAKE_END => {
            quake.end_ms(script_args.first().and_then(as_i64).unwrap_or(0));
            push_ok(ctx, ret_form);
            true
        }
        constants::QUAKE_WAIT => {
            ctx.wait.wait_quake(
                crate::runtime::wait::QuakeWait::Stage {
                    stage_form_id: current_stage_form_id(ctx),
                    stage_idx,
                    index: idx,
                },
                false,
            );
            push_ok(ctx, ret_form);
            true
        }
        constants::QUAKE_WAIT_KEY => {
            ctx.wait.wait_quake(
                crate::runtime::wait::QuakeWait::Stage {
                    stage_form_id: current_stage_form_id(ctx),
                    stage_idx,
                    index: idx,
                },
                true,
            );
            push_ok(ctx, ret_form);
            true
        }
        constants::QUAKE_CHECK => {
            ctx.stack.push(Value::Int(quake.check_value() as i64));
            true
        }
        _ => false,
    }
}

fn dispatch_int_event_like(
    ev: &mut IntEvent,
    params: &[Value],
    ret_form: Option<i64>,
) -> Option<Value> {
    match params.len() {
        0 => {
            if ret_form.unwrap_or(0) != 0 {
                return Some(Value::Int(if ev.check_event() { 1 } else { 0 }));
            }
            ev.end_event();
            return Some(Value::Int(0));
        }
        4 => {
            let value = params.first().and_then(as_i64).unwrap_or(0) as i32;
            let total_time = params.get(1).and_then(as_i64).unwrap_or(0) as i32;
            let delay_time = params.get(2).and_then(as_i64).unwrap_or(0) as i32;
            let speed_type = params.get(3).and_then(as_i64).unwrap_or(0) as i32;
            ev.set_event(value, total_time, delay_time, speed_type, 0);
            return Some(Value::Int(0));
        }
        5 => {
            let start_value = params.first().and_then(as_i64).unwrap_or(0) as i32;
            let end_value = params.get(1).and_then(as_i64).unwrap_or(0) as i32;
            let loop_time = params.get(2).and_then(as_i64).unwrap_or(0) as i32;
            let delay_time = params.get(3).and_then(as_i64).unwrap_or(0) as i32;
            let speed_type = params.get(4).and_then(as_i64).unwrap_or(0) as i32;
            ev.loop_event(start_value, end_value, loop_time, delay_time, speed_type, 0);
            return Some(Value::Int(0));
        }
        _ => {}
    }
    None
}

enum IntEventDispatchAction {
    Done,
    Wait { key_skip: bool },
}

fn is_element_array_marker(ctx: &CommandContext, code: i32) -> bool {
    code == ctx.ids.elm_array || code == super::codes::ELM_ARRAY || code == -1
}

fn split_property_list_tail<'a>(
    ctx: &CommandContext,
    tail: &'a [i32],
    al_id: Option<i64>,
    ret_form: Option<i64>,
    rhs: Option<&Value>,
    script_args: &[Value],
) -> (Option<i64>, &'a [i32]) {
    if tail.len() >= 2 && is_element_array_marker(ctx, tail[0]) {
        return (Some(tail[1] as i64), &tail[2..]);
    }

    // Some recovered Siglus scripts use a compact element chain for list
    // properties under OBJECT/CHILD, e.g. OBJECT.X_REP[2] appears as
    // [..., OBJECT_X_REP, 2] instead of [..., OBJECT_X_REP, ELM_ARRAY, 2].
    // Treat the compact form as an index access for assignments, reads, or
    // nested sub-operations. Plain void calls with one script argument stay as
    // list commands such as RESIZE.
    if let Some(&first) = tail.first() {
        let looks_like_index_access = first >= 0
            && (al_id == Some(1)
                || rhs.is_some()
                || matches!(ret_form, Some(rf) if rf != 0)
                || tail.len() >= 2
                || script_args.is_empty());
        if looks_like_index_access {
            return (Some(first as i64), &tail[1..]);
        }
    }

    (None, tail)
}

fn int_event_command_arg_slot_tail(ctx: &CommandContext, tail: &[i32]) -> Option<(i32, i32)> {
    if tail.len() >= 3 && is_element_array_marker(ctx, tail[1]) {
        Some((tail[0], tail[2]))
    } else {
        None
    }
}

fn int_event_arg_slot_value<'a>(
    rhs: Option<&'a Value>,
    script_args: &'a [Value],
    al_id: Option<i64>,
) -> Option<&'a Value> {
    rhs.or_else(|| {
        if al_id == Some(1) && script_args.len() == 1 {
            script_args.first()
        } else {
            None
        }
    })
}

fn dispatch_int_event_arg_slot(
    ctx: &mut CommandContext,
    ev: &mut IntEvent,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> Option<()> {
    let (subop, arg_slot) = int_event_command_arg_slot_tail(ctx, tail)?;

    if let Some(v) = int_event_arg_slot_value(rhs, script_args, al_id).and_then(as_i64) {
        // C++ handles INTEVENT.SET named argument id 0 as "start": it changes
        // the current/base event value before set_event() uses it.
        if (subop == int_event_op::SET || subop == int_event_op::SET_REAL) && arg_slot == 0 {
            ev.set_value(v as i32);
            sg_debug_stage!(
                "INTEVENT.SET named start={} applied through arg slot tail={:?}",
                v,
                tail
            );
        } else {
            sg_debug_stage!(
                "INTEVENT arg slot assignment ignored subop={} slot={} value={} tail={:?}",
                subop,
                arg_slot,
                v,
                tail
            );
        }
        push_ok(ctx, ret_form);
    } else if matches!(ret_form, Some(rf) if rf == 0) {
        // A void access to a command argument slot is bookkeeping, not an event command.
        push_ok(ctx, ret_form);
    } else {
        // Property-style reads of a command argument slot must not execute SET/LOOP/TURN.
        ctx.stack.push(Value::Int(ev.get_value() as i64));
    }
    Some(())
}

fn dispatch_int_event_subop(
    ev: &mut IntEvent,
    subop: i32,
    script_args: &[Value],
    _al_id: Option<i64>,
) -> Option<IntEventDispatchAction> {
    match subop {
        int_event_op::SET | int_event_op::SET_REAL => {
            super::int_event::apply_named_event_start(ev, script_args);
            if script_args.len() >= 4 {
                let value = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
                let total_time = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
                let delay_time = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
                let speed_type = script_args.get(3).and_then(as_i64).unwrap_or(0) as i32;

                let real_flag = if subop == int_event_op::SET_REAL {
                    1
                } else {
                    0
                };
                ev.set_event(value, total_time, delay_time, speed_type, real_flag);
                sg_debug_stage!(
                    "INTEVENT.SET subop={} value={} total_time={} delay_time={} speed_type={} real={} start={} cur={} active={}",
                    subop,
                    value,
                    total_time,
                    delay_time,
                    speed_type,
                    real_flag,
                    ev.start_value,
                    ev.cur_value,
                    ev.check_event(),
                );
            } else {
                sg_debug_stage!(
                    "INTEVENT.SET subop={} ignored: argc={} args={:?}",
                    subop,
                    script_args.len(),
                    script_args,
                );
            }
            Some(IntEventDispatchAction::Done)
        }
        int_event_op::LOOP | int_event_op::LOOP_REAL => {
            if script_args.len() >= 5 {
                let start_value = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
                let end_value = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
                let loop_time = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
                let delay_time = script_args.get(3).and_then(as_i64).unwrap_or(0) as i32;
                let speed_type = script_args.get(4).and_then(as_i64).unwrap_or(0) as i32;

                let real_flag = if subop == int_event_op::LOOP_REAL {
                    1
                } else {
                    0
                };
                ev.loop_event(
                    start_value,
                    end_value,
                    loop_time,
                    delay_time,
                    speed_type,
                    real_flag,
                );
                sg_debug_stage!(
                    "INTEVENT.LOOP subop={} start={} end={} loop_time={} delay_time={} speed_type={} real={} active={}",
                    subop,
                    start_value,
                    end_value,
                    loop_time,
                    delay_time,
                    speed_type,
                    real_flag,
                    ev.check_event(),
                );
            } else {
                sg_debug_stage!(
                    "INTEVENT.LOOP subop={} ignored: argc={} args={:?}",
                    subop,
                    script_args.len(),
                    script_args,
                );
            }
            Some(IntEventDispatchAction::Done)
        }
        int_event_op::TURN | int_event_op::TURN_REAL => {
            if script_args.len() >= 5 {
                let start_value = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
                let end_value = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
                let loop_time = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
                let delay_time = script_args.get(3).and_then(as_i64).unwrap_or(0) as i32;
                let speed_type = script_args.get(4).and_then(as_i64).unwrap_or(0) as i32;

                let real_flag = if subop == int_event_op::TURN_REAL {
                    1
                } else {
                    0
                };
                ev.turn_event(
                    start_value,
                    end_value,
                    loop_time,
                    delay_time,
                    speed_type,
                    real_flag,
                );
                sg_debug_stage!(
                    "INTEVENT.TURN subop={} start={} end={} loop_time={} delay_time={} speed_type={} real={} active={}",
                    subop,
                    start_value,
                    end_value,
                    loop_time,
                    delay_time,
                    speed_type,
                    real_flag,
                    ev.check_event(),
                );
            } else {
                sg_debug_stage!(
                    "INTEVENT.TURN subop={} ignored: argc={} args={:?}",
                    subop,
                    script_args.len(),
                    script_args,
                );
            }
            Some(IntEventDispatchAction::Done)
        }
        int_event_op::END => {
            ev.end_event();
            Some(IntEventDispatchAction::Done)
        }
        int_event_op::WAIT => Some(IntEventDispatchAction::Wait { key_skip: false }),
        int_event_op::WAIT_KEY => Some(IntEventDispatchAction::Wait { key_skip: true }),
        int_event_op::CHECK => Some(IntEventDispatchAction::Done),
        _ => None,
    }
}

fn try_set_ui_bg_from_name(ctx: &mut CommandContext, name: &str) {
    if name.is_empty() {
        return;
    }

    // Conservative: try direct file, then g00, then bg.
    if ctx
        .images
        .load_file(Path::new(name), 0)
        .map(|id| {
            ctx.ui.set_message_bg(id);
        })
        .is_ok()
    {
        return;
    }
    if ctx
        .images
        .load_g00(name, 0)
        .map(|id| {
            ctx.ui.set_message_bg(id);
        })
        .is_ok()
    {
        return;
    }
    let _ = ctx.images.load_bg(name).map(|id| {
        ctx.ui.set_message_bg(id);
    });
}

fn try_set_ui_filter_from_name(ctx: &mut CommandContext, name: &str) {
    if name.is_empty() {
        ctx.ui.set_message_filter(None);
        return;
    }
    if let Some(path) = resolve_filter_path(&ctx.project_dir, name)
        && let Ok(id) = ctx.images.load_file(&path, 0)
    {
        ctx.ui.set_message_filter(Some(id));
        return;
    }
    ctx.ui.set_message_filter(None);
}

const TNM_STAGE_BACK: i64 = 0;
const TNM_STAGE_FRONT: i64 = 1;
const TNM_STAGE_NEXT: i64 = 2;
const TNM_STAGE_CNT: i64 = 3;

// GfxRuntime is shared by the ordinary and EXCALL C_elm_stage_list mirrors.
// C++ owns two independent object arrays, so keep their backend slots disjoint.
// GfxRuntime stores these sparsely; large namespace offsets do not allocate gaps.
const EXCALL_BACKEND_SLOT_BASE: usize = 1_000_000;
const NESTED_OBJECT_SLOT_OFFSET: usize = 100_000;
const EMBEDDED_OBJECT_SLOT_OFFSET: usize = 200_000;

const INIDEF_OBJECT_CNT: usize = 256;
const INIMAX_OBJECT_CNT: usize = 1024;
const INIDEF_BTN_GROUP_CNT: usize = 4;
const INIMAX_BTN_GROUP_CNT: usize = 256;
const INIDEF_WORLD_CNT: usize = 1;
const INIMAX_WORLD_CNT: usize = 256;
pub(super) const INIDEF_EFFECT_CNT: usize = 4;
const INIMAX_EFFECT_CNT: usize = 256;
const INIDEF_QUAKE_CNT: usize = 16;
const INIMAX_QUAKE_CNT: usize = 256;

fn parse_i64_local(s: &str) -> Option<i64> {
    let t = s.trim().trim_matches('"');
    t.parse::<i64>().ok()
}

fn cfg_usize_or(ctx: &CommandContext, key: &str, default_value: usize, max_value: usize) -> usize {
    ctx.tables
        .gameexe
        .as_ref()
        .and_then(|cfg| cfg.get_usize(key))
        .unwrap_or(default_value)
        .min(max_value)
}

fn cfg_usize_or_any(
    ctx: &CommandContext,
    keys: &[&str],
    default_value: usize,
    max_value: usize,
) -> usize {
    if let Some(cfg) = ctx.tables.gameexe.as_ref() {
        for key in keys {
            if let Some(v) = cfg.get_usize(key) {
                return v.min(max_value);
            }
        }
    }
    default_value.min(max_value)
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct ObjectDisplay {
    pub flag: Option<usize>,
    pub space_hide: bool,
}

pub(crate) fn object_display_defaults(ctx: &CommandContext) -> Vec<ObjectDisplay> {
    let Some(config) = ctx.tables.gameexe.as_ref() else {
        return Vec::new();
    };
    let count = cfg_usize_or(ctx, "OBJECT.CNT", INIDEF_OBJECT_CNT, INIMAX_OBJECT_CNT);
    let mut slots = vec![ObjectDisplay::default(); count];
    for entry in &config.entries {
        let [prefix, indices, key] = entry.key_parts.as_slice() else {
            continue;
        };
        if prefix != "OBJECT" || !matches!(key.as_str(), "OBJECT_DISP_NO" | "SPACE_HIDE") {
            continue;
        }
        let (first, last) = indices.split_once('-').unwrap_or((indices, indices));
        let (Ok(first), Ok(last)) = (first.trim().parse::<usize>(), last.trim().parse::<usize>())
        else {
            continue;
        };
        let Some(value) = parse_i64_local(&entry.value) else {
            continue;
        };
        for slot in slots.iter_mut().take(last.saturating_add(1)).skip(first) {
            if key == "SPACE_HIDE" {
                slot.space_hide = value != 0;
            } else {
                slot.flag = usize::try_from(value).ok().filter(|&n| n < count);
            }
        }
    }
    slots
}

fn stage_object_use_flags(ctx: &CommandContext, object_cnt: usize) -> Vec<bool> {
    let mut out = vec![true; object_cnt];
    let Some(cfg) = ctx.tables.gameexe.as_ref() else {
        return out;
    };
    for i in 0..object_cnt {
        if let Some(v) = cfg
            .get_indexed_field("OBJECT", i, "USE")
            .and_then(parse_i64_local)
        {
            out[i] = v != 0;
        }
    }
    out
}

fn extend_stage_object_list_with_use_flags(
    st: &mut StageFormState,
    stage_idx: i64,
    object_use: &[bool],
) {
    let entry = st.object_lists.entry(stage_idx).or_default();
    let old_len = entry.len();
    if old_len < object_use.len() {
        entry.reserve(object_use.len() - old_len);
        for _ in &object_use[old_len..] {
            // C++ use_flag belongs to the list slot definition, not the
            // mutable object payload.  A freshly initialized slot has
            // type=NONE regardless of whether the slot itself is enabled.
            entry.push(ObjectState::default());
        }
    }

    let slot_use = st.object_slot_use.entry(stage_idx).or_default();
    if slot_use.len() < object_use.len() {
        slot_use.extend_from_slice(&object_use[slot_use.len()..]);
    }
}

fn resize_stage_object_slot_use_like_cpp(
    ctx: &CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    new_len: usize,
) {
    let excall_use_ini_false = st.backend_slot_base != 0;
    let slot_use = st.object_slot_use.entry(stage_idx).or_default();
    let old_len = slot_use.len();
    if new_len < old_len {
        slot_use.truncate(new_len);
    } else if new_len > old_len {
        for i in old_len..new_len {
            slot_use.push(if excall_use_ini_false {
                true
            } else {
                stage_object_use_at(ctx, i)
            });
        }
    }
}

fn stage_object_slot_use_at(
    ctx: &CommandContext,
    st: &StageFormState,
    stage_idx: i64,
    idx: usize,
) -> bool {
    st.object_slot_use
        .get(&stage_idx)
        .and_then(|flags| flags.get(idx))
        .copied()
        .unwrap_or_else(|| {
            if st.backend_slot_base != 0 {
                true
            } else {
                stage_object_use_at(ctx, idx)
            }
        })
}

fn stage_object_use_at(ctx: &CommandContext, idx: usize) -> bool {
    ctx.tables
        .gameexe
        .as_ref()
        .and_then(|cfg| cfg.get_indexed_field("OBJECT", idx, "USE"))
        .and_then(parse_i64_local)
        .map(|v| v != 0)
        .unwrap_or(true)
}

fn push_stage_object_initialized_from_gameexe(
    _ctx: &CommandContext,
    list: &mut Vec<ObjectState>,
    _idx: usize,
) {
    // `Gp_ini->object[i].use` is stored in StageFormState::object_slot_use.
    // The object payload itself starts as type NONE.
    list.push(ObjectState::default());
}

fn resize_stage_object_list_like_cpp(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    new_len: usize,
) {
    let old_len = st.object_list_len(stage_idx);
    if new_len < old_len {
        if let Some(list) = st.object_lists.get_mut(&stage_idx) {
            for i in new_len..old_len {
                let obj = &mut list[i];
                object_clear_backend_recursive(ctx, obj, stage_idx, i);
            }
            list.truncate(new_len);
        }
    } else if new_len > old_len {
        let excall_use_ini_false = st.backend_slot_base != 0;
        let list = st.object_lists.entry(stage_idx).or_default();
        list.reserve(new_len - old_len);
        for i in old_len..new_len {
            if excall_use_ini_false {
                // C_elm_object_list::_init(): use_flag defaults to true when
                // m_use_ini is false, but that fixed flag lives in
                // object_slot_use rather than ObjectState.
                list.push(ObjectState::default());
            } else {
                push_stage_object_initialized_from_gameexe(ctx, list, i);
            }
        }
    }
    let backend_slot_base = st.backend_slot_base;
    if backend_slot_base != 0
        && let Some(list) = st.object_lists.get_mut(&stage_idx)
    {
        for (idx, obj) in list.iter_mut().enumerate() {
            obj.backend_runtime_slot = Some(backend_slot_base + idx);
        }
    }
    resize_stage_object_slot_use_like_cpp(ctx, st, stage_idx, new_len);
    st.object_list_strict.insert(stage_idx, true);
}

fn extend_list_with_default<T: Default>(list: &mut Vec<T>, cnt: usize) {
    if list.len() < cnt {
        list.extend((0..(cnt - list.len())).map(|_| T::default()));
    }
}

fn extend_world_list_with_indices(list: &mut Vec<WorldState>, cnt: usize) {
    while list.len() < cnt {
        list.push(WorldState::new(list.len() as i32));
    }
}

fn ensure_stage_form_initialized_from_gameexe(
    ctx: &CommandContext,
    form_id: u32,
    st: &mut StageFormState,
) {
    let normal_form_id = normal_stage_form_id(ctx);
    st.backend_slot_base = if form_id == (normal_form_id ^ EXCALL_LOCAL_NS_XOR) {
        EXCALL_BACKEND_SLOT_BASE
    } else {
        0
    };
    if st.initialized_from_gameexe {
        return;
    }

    // Original C++ initializes both stage-list variants from the same Gp_ini
    // list counts. The ordinary list uses use_ini=true; C_elm_excall uses
    // use_ini=false, which only changes per-object USE/template flags.
    // C++ constructs BACK/FRONT/NEXT eagerly before any script can touch a stage.
    // This Rust port creates the state lazily, so BACK may already contain objects
    // by the time this initialization runs.  Preserve the original invariant by
    // sizing every stage object list to at least the largest list that already
    // exists, then use the C++ object.use defaults for newly materialized peers.
    let cfg_object_cnt = cfg_usize_or(ctx, "OBJECT.CNT", INIDEF_OBJECT_CNT, INIMAX_OBJECT_CNT);
    let existing_object_cnt = st
        .object_lists
        .values()
        .map(|list| list.len())
        .max()
        .unwrap_or(0)
        .min(INIMAX_OBJECT_CNT);
    let object_cnt = cfg_object_cnt
        .max(existing_object_cnt)
        .min(INIMAX_OBJECT_CNT);
    let use_ini = st.backend_slot_base == 0;
    let object_use = if use_ini {
        stage_object_use_flags(ctx, object_cnt)
    } else {
        // C_elm_excall constructs m_stage_list with use_ini=false.
        // C_elm_object_list::_init() therefore enables every fixed object slot
        // instead of inheriting #OBJECT.*.USE from the gameplay stage.
        vec![true; object_cnt]
    };
    let group_cnt = cfg_usize_or_any(
        ctx,
        &["OBJBTNGROUP.CNT", "BUTTON.GROUP.CNT"],
        INIDEF_BTN_GROUP_CNT,
        INIMAX_BTN_GROUP_CNT,
    );
    let mwnd_cnt = ctx.tables.mwnd_templates.len();
    let world_cnt = cfg_usize_or(ctx, "WORLD.CNT", INIDEF_WORLD_CNT, INIMAX_WORLD_CNT);
    let effect_cnt = cfg_usize_or(ctx, "EFFECT.CNT", INIDEF_EFFECT_CNT, INIMAX_EFFECT_CNT);
    let quake_cnt = cfg_usize_or(ctx, "QUAKE.CNT", INIDEF_QUAKE_CNT, INIMAX_QUAKE_CNT);

    let backend_slot_base = st.backend_slot_base;
    for stage_idx in TNM_STAGE_BACK..TNM_STAGE_CNT {
        extend_stage_object_list_with_use_flags(st, stage_idx, &object_use);
        if backend_slot_base != 0
            && let Some(objects) = st.object_lists.get_mut(&stage_idx)
        {
            for (idx, obj) in objects.iter_mut().enumerate() {
                obj.backend_runtime_slot = Some(backend_slot_base + idx);
            }
        }

        let groups = st.group_lists.entry(stage_idx).or_default();
        extend_list_with_default(groups, group_cnt);

        let mwnds = st.mwnd_lists.entry(stage_idx).or_default();
        extend_list_with_default(mwnds, mwnd_cnt);

        let worlds = st.world_lists.entry(stage_idx).or_default();
        extend_world_list_with_indices(worlds, world_cnt);

        let effects = st.effect_lists.entry(stage_idx).or_default();
        extend_list_with_default(effects, effect_cnt);

        let quakes = st.quake_lists.entry(stage_idx).or_default();
        extend_list_with_default(quakes, quake_cnt);
    }

    st.initialized_from_gameexe = true;
}

fn stage_state_mut(ctx: &mut CommandContext, form_id: u32) -> &mut StageFormState {
    ctx.globals.stage_forms.entry(form_id).or_default()
}

fn with_stage_state<R>(
    ctx: &mut CommandContext,
    form_id: u32,
    f: impl FnOnce(&mut CommandContext, &mut StageFormState) -> R,
) -> R {
    let mut st = ctx.globals.stage_forms.remove(&form_id).unwrap_or_default();
    ensure_stage_form_initialized_from_gameexe(ctx, form_id, &mut st);
    let r = f(ctx, &mut st);
    ctx.globals.stage_forms.insert(form_id, st);
    r
}

fn sorter_le(lhs_order: i64, lhs_layer: i64, rhs_order: i64, rhs_layer: i64) -> bool {
    lhs_order < rhs_order || (lhs_order == rhs_order && lhs_layer <= rhs_layer)
}

fn sorter_in_range(
    order: i64,
    layer: i64,
    begin_order: i32,
    begin_layer: i32,
    end_order: i32,
    end_layer: i32,
) -> bool {
    sorter_le(begin_order as i64, begin_layer as i64, order, layer)
        && sorter_le(order, layer, end_order as i64, end_layer as i64)
}

fn object_sorter(ctx: &CommandContext, obj: &ObjectState) -> (i64, i64) {
    let order = if ctx.ids.obj_order != 0 {
        obj.get_int_prop(&ctx.ids, ctx.ids.obj_order)
    } else {
        obj.base.order
    };
    let layer = if ctx.ids.obj_layer != 0 {
        obj.get_int_prop(&ctx.ids, ctx.ids.obj_layer)
    } else {
        obj.base.layer
    };
    (order, layer)
}

fn extend_stage_object_list_at_least(
    ctx: &CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    cnt: usize,
) {
    let backend_slot_base = st.backend_slot_base;
    let entry = st.object_lists.entry(stage_idx).or_default();
    if entry.len() < cnt {
        entry.extend((0..(cnt - entry.len())).map(|_| ObjectState::default()));
    }
    if backend_slot_base != 0 {
        for (idx, obj) in entry.iter_mut().enumerate() {
            obj.backend_runtime_slot = Some(backend_slot_base + idx);
        }
    }

    // Object-list growth must preserve the same fixed slot definition as
    // C_elm_object_list::_init(): normal STAGE uses Gp_ini->object[i].use,
    // EXCALL (use_ini=false) enables every allocated slot.
    let slot_use = st.object_slot_use.entry(stage_idx).or_default();
    if slot_use.len() < cnt {
        for idx in slot_use.len()..cnt {
            slot_use.push(if backend_slot_base != 0 {
                true
            } else {
                stage_object_use_at(ctx, idx)
            });
        }
    }
}

fn extend_stage_mwnd_list_at_least(st: &mut StageFormState, stage_idx: i64, cnt: usize) {
    let entry = st.mwnd_lists.entry(stage_idx).or_default();
    if entry.len() < cnt {
        entry.extend((0..(cnt - entry.len())).map(|_| MwndState::default()));
    }
}

fn extend_stage_group_list_at_least(st: &mut StageFormState, stage_idx: i64, cnt: usize) {
    let entry = st.group_lists.entry(stage_idx).or_default();
    if entry.len() < cnt {
        entry.extend((0..(cnt - entry.len())).map(|_| GroupState::default()));
    }
}

fn extend_stage_world_list_at_least(st: &mut StageFormState, stage_idx: i64, cnt: usize) {
    let list = st.world_lists.entry(stage_idx).or_default();
    if list.len() < cnt {
        for i in list.len()..cnt {
            list.push(WorldState::new(i as i32));
        }
    }
}

fn extend_stage_effect_list_at_least(st: &mut StageFormState, stage_idx: i64, cnt: usize) {
    let entry = st.effect_lists.entry(stage_idx).or_default();
    if entry.len() < cnt {
        entry.extend((0..(cnt - entry.len())).map(|_| ScreenEffectState::default()));
    }
}

fn extend_stage_quake_list_at_least(st: &mut StageFormState, stage_idx: i64, cnt: usize) {
    let entry = st.quake_lists.entry(stage_idx).or_default();
    if entry.len() < cnt {
        entry.extend((0..(cnt - entry.len())).map(|_| ScreenQuakeState::default()));
    }
}

fn object_is_prepared_for_stage_wipe(obj: &ObjectState) -> bool {
    // Exact C++ C_elm_stage_list::wipe() predicate:
    //   p_back_object->get_type() != TNM_OBJECT_TYPE_NONE
    //       || p_back_object->get_child_cnt() > 0
    // A stale renderer backend is not object state in the original engine and
    // must not make BACK count as prepared.
    obj.object_type != 0 || !obj.runtime.child_objects.is_empty()
}

fn object_slot_is_enabled_for_stage_wipe(
    ctx: &CommandContext,
    st: &StageFormState,
    idx: usize,
) -> bool {
    // Exact C++ semantics:
    //   if (p_front_object->is_use()) { ... }
    // `is_use()` returns the immutable destination-slot use_flag.  BACK/NEXT
    // payload state must never override that gate.
    stage_object_slot_use_at(ctx, st, TNM_STAGE_FRONT, idx)
}

fn object_wipe_copy_value(ctx: &CommandContext, obj: &ObjectState) -> i64 {
    if ctx.ids.obj_wipe_copy != 0 {
        obj.get_int_prop(&ctx.ids, ctx.ids.obj_wipe_copy)
    } else {
        obj.base.wipe_copy
    }
}

fn object_wipe_erase_value(ctx: &CommandContext, obj: &ObjectState) -> i64 {
    if ctx.ids.obj_wipe_erase != 0 {
        obj.get_int_prop(&ctx.ids, ctx.ids.obj_wipe_erase)
    } else {
        obj.base.wipe_erase
    }
}

fn clear_root_object_for_stage_wipe(
    ctx: &mut CommandContext,
    list: &mut Vec<ObjectState>,
    stage_idx: i64,
    idx: usize,
) {
    if list.len() <= idx {
        list.resize_with(idx + 1, ObjectState::default);
    }
    let backend_runtime_slot = list[idx].backend_runtime_slot;
    if config_button_trace_enabled_local() {
        let obj = &list[idx];
        eprintln!(
            "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] clear_root stage={} idx={} runtime_slot={} file={} used={} type={} backend={:?} disp={} pos=({}, {}) tr={} layer={} button_enabled={} button_no={} action_no={}",
            stage_idx,
            idx,
            obj.runtime_slot_or(idx),
            obj.file_name.as_deref().unwrap_or("-"),
            obj.used,
            obj.object_type,
            obj.backend,
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_x),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_y),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
            obj.get_int_prop(&ctx.ids, ctx.ids.obj_layer),
            obj.button.enabled,
            obj.button.button_no,
            obj.button.action_no
        );
    }
    object_clear_backend_recursive(ctx, &mut list[idx], stage_idx, idx);
    list[idx] = ObjectState::default();
    list[idx].backend_runtime_slot = backend_runtime_slot;
}

fn copy_root_object_for_stage_wipe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    dst_stage: i64,
    dst_idx: usize,
    src: &ObjectState,
) {
    extend_stage_object_list_at_least(ctx, st, dst_stage, dst_idx + 1);
    let mut copy = src.clone();
    if config_button_trace_enabled_local() {
        eprintln!(
            "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] copy_root dst_stage={} dst_idx={} src_runtime_slot={} src_file={} src_used={} src_type={} src_backend={:?} src_disp={} src_pos=({}, {}) src_tr={} src_layer={} src_button_enabled={} src_button_no={} src_action_no={}",
            dst_stage,
            dst_idx,
            src.runtime_slot_or(dst_idx),
            src.file_name.as_deref().unwrap_or("-"),
            src.used,
            src.object_type,
            src.backend,
            src.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
            src.get_int_prop(&ctx.ids, ctx.ids.obj_x),
            src.get_int_prop(&ctx.ids, ctx.ids.obj_y),
            src.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
            src.get_int_prop(&ctx.ids, ctx.ids.obj_layer),
            src.button.enabled,
            src.button.button_no,
            src.button.action_no
        );
    }
    let mut old = {
        let list = st.object_lists.get_mut(&dst_stage).unwrap();
        std::mem::take(&mut list[dst_idx])
    };
    object_clear_backend_recursive(ctx, &mut old, dst_stage, dst_idx);
    copy.backend_runtime_slot =
        (st.backend_slot_base != 0).then_some(st.backend_slot_base + dst_idx);
    copy.nested_runtime_slot = None;
    assign_copy_runtime_slots(st, dst_stage, &mut copy, None);
    let backend_slot = copy.runtime_slot_or(dst_idx);
    duplicate_object_tree_backends_for_copy(ctx, st, false, dst_stage, &mut copy, backend_slot);
    let list = st.object_lists.get_mut(&dst_stage).unwrap();
    list[dst_idx] = copy;
}

fn clear_embedded_objects_for_stage_wipe(
    ctx: &mut CommandContext,
    list: &mut Vec<ObjectState>,
    stage_idx: i64,
) {
    for (idx, obj) in list.iter_mut().enumerate() {
        let slot = obj.runtime_slot_or(idx);
        if config_button_trace_enabled_local() {
            eprintln!(
                "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] clear_embedded stage={} idx={} slot={} file={} used={} type={} backend={:?} disp={} pos=({}, {}) tr={} button_enabled={} button_no={} action_no={}",
                stage_idx,
                idx,
                slot,
                obj.file_name.as_deref().unwrap_or("-"),
                obj.used,
                obj.object_type,
                obj.backend,
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_x),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_y),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                obj.button.enabled,
                obj.button.button_no,
                obj.button.action_no
            );
        }
        object_clear_backend_recursive(ctx, obj, stage_idx, slot);
    }
    list.clear();
}

fn clone_embedded_objects_for_stage_wipe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    dst_stage: i64,
    src: &[ObjectState],
) -> Vec<ObjectState> {
    let mut out = Vec::with_capacity(src.len());
    for (src_idx, src_obj) in src.iter().enumerate() {
        if config_button_trace_enabled_local() {
            eprintln!(
                "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] clone_embedded dst_stage={} src_idx={} src_runtime_slot={} file={} used={} type={} backend={:?} disp={} pos=({}, {}) tr={} button_enabled={} button_no={} action_no={} children={}",
                dst_stage,
                src_idx,
                src_obj.runtime_slot_or(src_idx),
                src_obj.file_name.as_deref().unwrap_or("-"),
                src_obj.used,
                src_obj.object_type,
                src_obj.backend,
                src_obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                src_obj.get_int_prop(&ctx.ids, ctx.ids.obj_x),
                src_obj.get_int_prop(&ctx.ids, ctx.ids.obj_y),
                src_obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                src_obj.button.enabled,
                src_obj.button.button_no,
                src_obj.button.action_no,
                src_obj.runtime.child_objects.len()
            );
        }
        let mut copy = src_obj.clone();
        copy.backend_runtime_slot = None;
        copy.nested_runtime_slot = None;
        let slot = nested_object_slot(st, dst_stage, &mut copy);
        assign_copy_runtime_slots(st, dst_stage, &mut copy, Some(slot));
        duplicate_object_tree_backends_for_copy(ctx, st, true, dst_stage, &mut copy, slot);
        out.push(copy);
    }
    out
}

fn clear_mwnd_embedded_objects_for_stage_wipe(
    ctx: &mut CommandContext,
    mwnd: &mut MwndState,
    stage_idx: i64,
) {
    clear_embedded_objects_for_stage_wipe(ctx, &mut mwnd.button_list, stage_idx);
    clear_embedded_objects_for_stage_wipe(ctx, &mut mwnd.face_list, stage_idx);
    clear_embedded_objects_for_stage_wipe(ctx, &mut mwnd.object_list, stage_idx);
}

fn copy_mwnd_for_stage_wipe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    dst_stage: i64,
    dst_idx: usize,
    src: &MwndState,
) {
    extend_stage_mwnd_list_at_least(st, dst_stage, dst_idx + 1);
    if config_button_trace_enabled_local() {
        eprintln!(
            "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] copy_mwnd dst_stage={} dst_idx={} src_open={} src_order={} src_layer={} buttons={} faces={} objects={} waku={} filter={} pos={:?} size={:?}",
            dst_stage,
            dst_idx,
            src.open,
            src.order,
            src.layer,
            src.button_list.len(),
            src.face_list.len(),
            src.object_list.len(),
            if src.waku_file.is_empty() {
                "-"
            } else {
                src.waku_file.as_str()
            },
            if src.filter_file.is_empty() {
                "-"
            } else {
                src.filter_file.as_str()
            },
            src.window_pos,
            src.window_size
        );
    }
    let mut old = {
        let list = st.mwnd_lists.get_mut(&dst_stage).unwrap();
        std::mem::take(&mut list[dst_idx])
    };
    mwnd_state_trace_copy(
        ctx,
        "STAGE_WIPE_COPY_MWND",
        dst_stage,
        dst_idx,
        old.open,
        src,
    );
    // Replacing a destination MWND runs its finish boundary in the original
    // list implementation, which commits any stockpiled read flags first.
    mwnd_commit_read_flags(ctx, &mut old);
    clear_mwnd_embedded_objects_for_stage_wipe(ctx, &mut old, dst_stage);

    let mut copy = src.clone();
    copy.button_list = clone_embedded_objects_for_stage_wipe(ctx, st, dst_stage, &src.button_list);
    copy.face_list = clone_embedded_objects_for_stage_wipe(ctx, st, dst_stage, &src.face_list);
    copy.object_list = clone_embedded_objects_for_stage_wipe(ctx, st, dst_stage, &src.object_list);

    let list = st.mwnd_lists.get_mut(&dst_stage).unwrap();
    list[dst_idx] = copy;
}

fn reset_mwnd_for_stage_wipe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    idx: usize,
) {
    extend_stage_mwnd_list_at_least(st, stage_idx, idx + 1);
    if config_button_trace_enabled_local()
        && let Some(old) = st.mwnd_lists.get(&stage_idx).and_then(|list| list.get(idx))
    {
        eprintln!(
            "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] reset_mwnd stage={} idx={} old_open={} old_buttons={} old_faces={} old_objects={} old_waku={} old_filter={} old_pos={:?} old_size={:?}",
            stage_idx,
            idx,
            old.open,
            old.button_list.len(),
            old.face_list.len(),
            old.object_list.len(),
            if old.waku_file.is_empty() {
                "-"
            } else {
                old.waku_file.as_str()
            },
            if old.filter_file.is_empty() {
                "-"
            } else {
                old.filter_file.as_str()
            },
            old.window_pos,
            old.window_size
        );
    }
    let mut old = {
        let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
        std::mem::take(&mut list[idx])
    };
    let default_mwnd = MwndState::default();
    mwnd_state_trace_event(
        ctx,
        "STAGE_WIPE_RESET_MWND",
        stage_idx,
        idx,
        old.open,
        default_mwnd.open,
        &old,
    );
    mwnd_commit_read_flags(ctx, &mut old);
    clear_mwnd_embedded_objects_for_stage_wipe(ctx, &mut old, stage_idx);
    let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
    list[idx] = default_mwnd;
    ensure_mwnd(ctx, st, stage_idx, idx);
}

fn clear_btnselitem_list_for_stage_wipe(
    ctx: &mut CommandContext,
    list: &mut Vec<BtnSelItemState>,
    stage_idx: i64,
) {
    for item in list.iter_mut() {
        clear_embedded_objects_for_stage_wipe(ctx, &mut item.generated_objects, stage_idx);
        clear_embedded_objects_for_stage_wipe(ctx, &mut item.object_list, stage_idx);
    }
    list.clear();
}

fn clone_btnselitem_list_for_stage_wipe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    dst_stage: i64,
    src: &[BtnSelItemState],
) -> Vec<BtnSelItemState> {
    let mut out = Vec::with_capacity(src.len());
    for src_item in src {
        let mut copy = src_item.clone();
        copy.generated_objects =
            clone_embedded_objects_for_stage_wipe(ctx, st, dst_stage, &src_item.generated_objects);
        copy.object_list =
            clone_embedded_objects_for_stage_wipe(ctx, st, dst_stage, &src_item.object_list);
        out.push(copy);
    }
    out
}

fn stage_wipe_object_lists(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    begin_order: i32,
    end_order: i32,
    begin_layer: i32,
    end_layer: i32,
) {
    let front_len = st.object_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_object_list_at_least(ctx, st, 0, front_len);
    extend_stage_object_list_at_least(ctx, st, 2, front_len);

    for idx in 0..front_len {
        let Some(front) = st
            .object_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
        else {
            continue;
        };
        if !object_slot_is_enabled_for_stage_wipe(ctx, st, idx) {
            continue;
        }

        let back = st
            .object_lists
            .get(&0)
            .and_then(|list| list.get(idx))
            .cloned()
            .unwrap_or_default();
        let (front_order, front_layer) = object_sorter(ctx, &front);
        let back_prepared = object_is_prepared_for_stage_wipe(&back);
        if sorter_in_range(
            front_order,
            front_layer,
            begin_order,
            begin_layer,
            end_order,
            end_layer,
        ) || back_prepared
        {
            if config_button_trace_enabled_local() {
                eprintln!(
                    "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] object_slot idx={} front_file={} front_order={} front_layer={} back_file={} back_prepared={} front_wipe_copy={} back_wipe_erase={} range=({},{})->({},{})",
                    idx,
                    front.file_name.as_deref().unwrap_or("-"),
                    front_order,
                    front_layer,
                    back.file_name.as_deref().unwrap_or("-"),
                    back_prepared,
                    object_wipe_copy_value(ctx, &front),
                    object_wipe_erase_value(ctx, &back),
                    begin_order,
                    begin_layer,
                    end_order,
                    end_layer
                );
            }
            copy_root_object_for_stage_wipe(ctx, st, 2, idx, &front);

            if object_wipe_copy_value(ctx, &front) == 0
                || back_prepared
                || object_wipe_erase_value(ctx, &back) == 1
            {
                copy_root_object_for_stage_wipe(ctx, st, 1, idx, &back);
                let list = st.object_lists.get_mut(&0).unwrap();
                clear_root_object_for_stage_wipe(ctx, list, 0, idx);
            }
        }
    }
}

fn stage_wipe_mwnd_lists(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    begin_order: i32,
    end_order: i32,
    begin_layer: i32,
    end_layer: i32,
) {
    let front_len = st.mwnd_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_mwnd_list_at_least(st, 0, front_len);
    extend_stage_mwnd_list_at_least(st, 2, front_len);

    for idx in 0..front_len {
        ensure_mwnd(ctx, st, 1, idx);
        ensure_mwnd(ctx, st, 0, idx);
        ensure_mwnd(ctx, st, 2, idx);
        let Some(front) = st
            .mwnd_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
        else {
            continue;
        };
        if sorter_in_range(
            front.order,
            front.layer,
            begin_order,
            begin_layer,
            end_order,
            end_layer,
        ) {
            if config_button_trace_enabled_local() {
                eprintln!(
                    "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] mwnd_slot idx={} front_open={} front_order={} front_layer={} front_buttons={} front_objects={} front_waku={} front_filter={} range=({},{})->({},{})",
                    idx,
                    front.open,
                    front.order,
                    front.layer,
                    front.button_list.len(),
                    front.object_list.len(),
                    if front.waku_file.is_empty() {
                        "-"
                    } else {
                        front.waku_file.as_str()
                    },
                    if front.filter_file.is_empty() {
                        "-"
                    } else {
                        front.filter_file.as_str()
                    },
                    begin_order,
                    begin_layer,
                    end_order,
                    end_layer
                );
            }
            let back = st
                .mwnd_lists
                .get(&0)
                .and_then(|list| list.get(idx))
                .cloned()
                .unwrap_or_default();
            copy_mwnd_for_stage_wipe(ctx, st, 2, idx, &front);
            copy_mwnd_for_stage_wipe(ctx, st, 1, idx, &back);
            reset_mwnd_for_stage_wipe(ctx, st, 0, idx);
        }
    }
}

fn stage_wipe_group_lists(
    st: &mut StageFormState,
    begin_order: i32,
    end_order: i32,
    begin_layer: i32,
    end_layer: i32,
) {
    let front_len = st.group_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_group_list_at_least(st, 0, front_len);
    extend_stage_group_list_at_least(st, 2, front_len);

    for idx in 0..front_len {
        let Some(front) = st
            .group_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
        else {
            continue;
        };
        if sorter_in_range(
            front.order,
            front.layer,
            begin_order,
            begin_layer,
            end_order,
            end_layer,
        ) {
            let back = st
                .group_lists
                .get(&0)
                .and_then(|list| list.get(idx))
                .cloned()
                .unwrap_or_default();
            if let Some(list) = st.group_lists.get_mut(&2) {
                list[idx] = front;
            }
            if let Some(list) = st.group_lists.get_mut(&1) {
                list[idx] = back;
            }
            if let Some(list) = st.group_lists.get_mut(&0) {
                list[idx].reinit();
            }
        }
    }
}

fn stage_wipe_btnselitem_lists(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    sync_global_front: bool,
) {
    if sync_global_front {
        st.btn_select_states.insert(1, ctx.globals.selbtn.clone());
    }

    let front = st.btnselitem_lists.get(&1).cloned().unwrap_or_default();
    let back = st.btnselitem_lists.get(&0).cloned().unwrap_or_default();
    let front_state = st.btn_select_states.get(&1).cloned().unwrap_or_default();
    let back_state = st.btn_select_states.get(&0).cloned().unwrap_or_default();

    let mut old_next = st.btnselitem_lists.remove(&2).unwrap_or_default();
    clear_btnselitem_list_for_stage_wipe(ctx, &mut old_next, 2);
    let next_copy = clone_btnselitem_list_for_stage_wipe(ctx, st, 2, &front);

    let front_copy = clone_btnselitem_list_for_stage_wipe(ctx, st, 1, &back);

    let mut old_front = st.btnselitem_lists.remove(&1).unwrap_or_default();
    clear_btnselitem_list_for_stage_wipe(ctx, &mut old_front, 1);

    let mut old_back = st.btnselitem_lists.remove(&0).unwrap_or_default();
    clear_btnselitem_list_for_stage_wipe(ctx, &mut old_back, 0);

    st.btnselitem_lists.insert(2, next_copy);
    st.btnselitem_lists.insert(1, front_copy);
    st.btnselitem_lists.insert(0, Vec::new());
    st.btn_select_states.insert(2, front_state);
    st.btn_select_states.insert(1, back_state.clone());
    st.btn_select_states
        .insert(0, crate::runtime::globals::BtnSelectRuntimeState::default());

    if sync_global_front {
        ctx.globals.selbtn = back_state;
    }
}

fn stage_wipe_world_lists(
    st: &mut StageFormState,
    begin_order: i32,
    end_order: i32,
    begin_layer: i32,
    end_layer: i32,
) {
    let front_len = st.world_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_world_list_at_least(st, 0, front_len);
    extend_stage_world_list_at_least(st, 2, front_len);

    for idx in 0..front_len {
        let Some(front) = st
            .world_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
        else {
            continue;
        };
        if sorter_in_range(
            front.order as i64,
            front.layer as i64,
            begin_order,
            begin_layer,
            end_order,
            end_layer,
        ) {
            let back = st
                .world_lists
                .get(&0)
                .and_then(|list| list.get(idx))
                .cloned()
                .unwrap_or_else(|| WorldState::new(idx as i32));
            if let Some(list) = st.world_lists.get_mut(&2) {
                list[idx] = front.clone();
            }
            if front.wipe_copy == 0 || back.wipe_erase == 1 {
                if let Some(list) = st.world_lists.get_mut(&1) {
                    list[idx] = back;
                }
                if let Some(list) = st.world_lists.get_mut(&0) {
                    list[idx].reinit();
                }
            }
        }
    }
}

fn stage_wipe_effect_lists(st: &mut StageFormState) {
    let front_len = st.effect_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_effect_list_at_least(st, 0, front_len);
    extend_stage_effect_list_at_least(st, 2, front_len);
    for idx in 0..front_len {
        let front = st
            .effect_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
            .unwrap_or_default();
        let back = st
            .effect_lists
            .get(&0)
            .and_then(|list| list.get(idx))
            .cloned()
            .unwrap_or_default();
        if let Some(list) = st.effect_lists.get_mut(&2) {
            list[idx] = front.clone();
        }
        if front.wipe_copy == 0 || back.wipe_erase == 1 {
            if let Some(list) = st.effect_lists.get_mut(&1) {
                list[idx] = back;
            }
            if let Some(list) = st.effect_lists.get_mut(&0) {
                list[idx].reinit();
            }
        }
    }
}

fn stage_wipe_quake_lists(st: &mut StageFormState) {
    let front_len = st.quake_lists.get(&1).map(|v| v.len()).unwrap_or(0);
    extend_stage_quake_list_at_least(st, 0, front_len);
    extend_stage_quake_list_at_least(st, 2, front_len);
    for idx in 0..front_len {
        let front = st
            .quake_lists
            .get(&1)
            .and_then(|list| list.get(idx))
            .cloned()
            .unwrap_or_default();
        let back = st
            .quake_lists
            .get(&0)
            .and_then(|list| list.get(idx))
            .cloned()
            .unwrap_or_default();
        if let Some(list) = st.quake_lists.get_mut(&2) {
            list[idx] = front;
        }
        if let Some(list) = st.quake_lists.get_mut(&1) {
            list[idx] = back;
        }
        if let Some(list) = st.quake_lists.get_mut(&0) {
            list[idx].reinit();
        }
    }
}

const EXCALL_LOCAL_NS_XOR: u32 = 0x4000;

fn active_wipe_stage_form_id(ctx: &CommandContext) -> u32 {
    let normal = normal_stage_form_id(ctx);
    // Original cmd_wipe.cpp selects the EXCALL wipe range solely from
    // Gp_excall->is_ready().  ex_call_flag describes the current script call
    // context, not ownership of the allocated EXCALL stage.
    if ctx.excall_state.ready {
        normal ^ EXCALL_LOCAL_NS_XOR
    } else {
        normal
    }
}

pub fn apply_stage_wipe(
    ctx: &mut CommandContext,
    begin_order: i32,
    end_order: i32,
    begin_layer: i32,
    end_layer: i32,
) -> u32 {
    let normal_form_id = normal_stage_form_id(ctx);
    let form_id = active_wipe_stage_form_id(ctx);
    if config_button_trace_enabled_local() {
        eprintln!(
            "[SG_DEBUG][CONFIG_BUTTON_TRACE][STAGE_WIPE] apply form={} range=({},{})->({},{})",
            form_id, begin_order, begin_layer, end_order, end_layer
        );
    }
    with_stage_state(ctx, form_id, |ctx, st| {
        stage_wipe_object_lists(ctx, st, begin_order, end_order, begin_layer, end_layer);
        stage_wipe_mwnd_lists(ctx, st, begin_order, end_order, begin_layer, end_layer);
        stage_wipe_group_lists(st, begin_order, end_order, begin_layer, end_layer);
        stage_wipe_btnselitem_lists(ctx, st, form_id == normal_form_id);
        stage_wipe_world_lists(st, begin_order, end_order, begin_layer, end_layer);
        stage_wipe_effect_lists(st);
        stage_wipe_quake_lists(st);
    });
    form_id
}

pub(crate) fn ensure_stage_form_allocated(ctx: &mut CommandContext, form_id: u32) {
    with_stage_state(ctx, form_id, |_ctx, _st| {});
}

/// Collect C_elm_object::finish()-equivalent frame-action callbacks for one
/// stage-form tree without mutating it. EXCALL.FREE drains these callbacks
/// before releasing the stage list, matching C_elm_excall::free() -> finish().
pub(crate) fn queue_stage_form_finishes(ctx: &mut CommandContext, form_id: u32) {
    fn collect_object_finishes(
        obj: &ObjectState,
        object_chain: &[i32],
        out: &mut Vec<PendingFrameActionFinish>,
    ) {
        let push = |fa: &ObjectFrameActionState,
                    frame_action_chain: Vec<i32>,
                    out: &mut Vec<PendingFrameActionFinish>| {
            if fa.cmd_name.is_empty() {
                return;
            }
            out.push(PendingFrameActionFinish {
                frame_action_chain,
                object_chain: Some(object_chain.to_vec()),
                snapshot: fa.clone(),
                reinit_after_finish: false,
                scn_name: fa.scn_name.clone(),
                cmd_name: fa.cmd_name.clone(),
                end_time: fa.end_time,
                args: fa.args.clone(),
            });
        };

        let mut root_fa = object_chain.to_vec();
        root_fa.push(crate::runtime::forms::codes::elm_value::OBJECT_FRAME_ACTION);
        push(&obj.frame_action, root_fa, out);

        for (ch_idx, fa) in obj.frame_action_ch.iter().enumerate() {
            let mut ch = object_chain.to_vec();
            ch.push(crate::runtime::forms::codes::elm_value::OBJECT_FRAME_ACTION_CH);
            ch.push(crate::runtime::forms::codes::ELM_ARRAY);
            ch.push(ch_idx as i32);
            push(fa, ch, out);
        }

        for (child_idx, child) in obj.runtime.child_objects.iter().enumerate() {
            let mut child_chain = object_chain.to_vec();
            child_chain.push(crate::runtime::forms::codes::elm_value::OBJECT_CHILD);
            child_chain.push(crate::runtime::forms::codes::ELM_ARRAY);
            child_chain.push(child_idx as i32);
            collect_object_finishes(child, &child_chain, out);
        }
    }

    let Some(st) = ctx.globals.stage_forms.get(&form_id) else {
        return;
    };
    let mut pending = Vec::new();

    for stage_idx in TNM_STAGE_BACK..TNM_STAGE_CNT {
        if let Some(objects) = st.object_lists.get(&stage_idx) {
            for (obj_idx, obj) in objects.iter().enumerate() {
                let chain = vec![
                    form_id as i32,
                    crate::runtime::forms::codes::ELM_ARRAY,
                    stage_idx as i32,
                    crate::runtime::forms::codes::elm_value::STAGE_OBJECT,
                    crate::runtime::forms::codes::ELM_ARRAY,
                    obj_idx as i32,
                ];
                collect_object_finishes(obj, &chain, &mut pending);
            }
        }

        if let Some(mwnds) = st.mwnd_lists.get(&stage_idx) {
            for (mwnd_idx, mwnd) in mwnds.iter().enumerate() {
                for (selector, list) in [
                    (
                        crate::runtime::forms::codes::elm_value::MWND_BUTTON,
                        &mwnd.button_list,
                    ),
                    (
                        crate::runtime::forms::codes::elm_value::MWND_FACE,
                        &mwnd.face_list,
                    ),
                    (
                        crate::runtime::forms::codes::elm_value::MWND_OBJECT,
                        &mwnd.object_list,
                    ),
                ] {
                    for (obj_idx, obj) in list.iter().enumerate() {
                        let chain = vec![
                            form_id as i32,
                            crate::runtime::forms::codes::ELM_ARRAY,
                            stage_idx as i32,
                            crate::runtime::forms::codes::elm_value::STAGE_MWND,
                            crate::runtime::forms::codes::ELM_ARRAY,
                            mwnd_idx as i32,
                            selector,
                            crate::runtime::forms::codes::ELM_ARRAY,
                            obj_idx as i32,
                        ];
                        collect_object_finishes(obj, &chain, &mut pending);
                    }
                }
            }
        }

        if let Some(items) = st.btnselitem_lists.get(&stage_idx) {
            for (item_idx, item) in items.iter().enumerate() {
                for (obj_idx, obj) in item.object_list.iter().enumerate() {
                    let chain = vec![
                        form_id as i32,
                        crate::runtime::forms::codes::ELM_ARRAY,
                        stage_idx as i32,
                        crate::runtime::forms::codes::elm_value::STAGE_BTNSELITEM,
                        crate::runtime::forms::codes::ELM_ARRAY,
                        item_idx as i32,
                        crate::runtime::forms::codes::elm_value::BTNSELITEM_OBJECT,
                        crate::runtime::forms::codes::ELM_ARRAY,
                        obj_idx as i32,
                    ];
                    collect_object_finishes(obj, &chain, &mut pending);
                }
            }
        }
    }

    ctx.globals.pending_frame_action_finishes.extend(pending);
}

/// Release one complete C_elm_stage_list mirror.  C_elm_excall::free() calls
/// m_stage_list.finish() and then clear(); unlike a plain HashMap removal this
/// must tear down every backend/UI projection owned by BACK/FRONT/NEXT first.
pub(crate) fn free_stage_form(ctx: &mut CommandContext, form_id: u32) {
    let Some(mut st) = ctx.globals.stage_forms.remove(&form_id) else {
        return;
    };

    for stage_idx in TNM_STAGE_BACK..TNM_STAGE_CNT {
        if let Some(objects) = st.object_lists.get_mut(&stage_idx) {
            for (idx, obj) in objects.iter_mut().enumerate() {
                object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, idx);
            }
        }

        let mwnd_len = st
            .mwnd_lists
            .get(&stage_idx)
            .map(|list| list.len())
            .unwrap_or(0);
        for idx in 0..mwnd_len {
            reset_mwnd_for_stage_wipe(ctx, &mut st, stage_idx, idx);
        }

        if let Some(mut items) = st.btnselitem_lists.remove(&stage_idx) {
            clear_btnselitem_list_for_stage_wipe(ctx, &mut items, stage_idx);
        }
        st.btn_select_states.remove(&stage_idx);

        if let Some(groups) = st.group_lists.get_mut(&stage_idx) {
            for group in groups {
                group.reinit();
            }
        }
        if let Some(worlds) = st.world_lists.get_mut(&stage_idx) {
            for world in worlds {
                world.reinit();
            }
        }
        if let Some(effects) = st.effect_lists.get_mut(&stage_idx) {
            for effect in effects {
                effect.reinit();
            }
        }
        if let Some(quakes) = st.quake_lists.get_mut(&stage_idx) {
            for quake in quakes {
                quake.reinit();
            }
        }

        if let Some(&layer_id) = st.rect_layers.get(&stage_idx) {
            ctx.layers.clear_layer(layer_id);
        }
        {
            let (ui, layers) = (&mut ctx.ui, &mut ctx.layers);
            ui.clear_mwnd_stage_projection(layers, form_id, stage_idx);
        }
    }

    if ctx
        .globals
        .focused_stage_mwnd
        .is_some_and(|(focused_form, _, _)| focused_form == form_id)
    {
        ctx.globals.focused_stage_mwnd = None;
    }
    if ctx
        .globals
        .focused_stage_group
        .is_some_and(|(focused_form, _, _)| focused_form == form_id)
    {
        ctx.globals.focused_stage_group = None;
    }
}

/// Rust equivalent of `C_elm_stage::reinit(false)` for the NEXT stage that
/// belongs to a completed wipe.
///
/// This must release every backend owned by NEXT before resetting logical
/// state.  Merely removing `WipeState` leaves cloned sprites, embedded MWND
/// objects, active IntEvents, worlds/effects/quakes, and BTNSELITEM-generated
/// objects alive for the next partial wipe.
pub(crate) fn reinit_wipe_next_stage(ctx: &mut CommandContext, form_id: u32) {
    const NEXT_STAGE: i64 = 2;

    let Some(mut st) = ctx.globals.stage_forms.remove(&form_id) else {
        return;
    };

    if let Some(objects) = st.object_lists.get_mut(&NEXT_STAGE) {
        for (idx, obj) in objects.iter_mut().enumerate() {
            // C_elm_object_list::_reinit() calls object.reinit(true) for every
            // fixed slot.  Preserve the slot's immutable USE configuration and
            // structural identity; only release its object tree/type and reset
            // runtime parameters.
            object_reinit_finish_free_like_cpp(ctx, obj, NEXT_STAGE, idx);
        }
    }

    let mwnd_len = st
        .mwnd_lists
        .get(&NEXT_STAGE)
        .map(|list| list.len())
        .unwrap_or(0);
    for idx in 0..mwnd_len {
        reset_mwnd_for_stage_wipe(ctx, &mut st, NEXT_STAGE, idx);
    }

    if let Some(mut items) = st.btnselitem_lists.remove(&NEXT_STAGE) {
        clear_btnselitem_list_for_stage_wipe(ctx, &mut items, NEXT_STAGE);
        st.btnselitem_lists.insert(NEXT_STAGE, Vec::new());
    }
    st.btn_select_states.remove(&NEXT_STAGE);

    if let Some(groups) = st.group_lists.get_mut(&NEXT_STAGE) {
        for group in groups {
            group.reinit();
        }
    }
    if let Some(worlds) = st.world_lists.get_mut(&NEXT_STAGE) {
        for world in worlds {
            world.reinit();
        }
    }
    if let Some(effects) = st.effect_lists.get_mut(&NEXT_STAGE) {
        for effect in effects {
            effect.reinit();
        }
    }
    if let Some(quakes) = st.quake_lists.get_mut(&NEXT_STAGE) {
        for quake in quakes {
            quake.reinit();
        }
    }

    // Standalone RECT/STRING/NUMBER/WEATHER/MOVIE copies share one stage-local
    // storage layer.  All logical owners above have been reset, so the whole
    // NEXT layer can be cleared and shrunk without retaining stale sprites.
    if let Some(&layer_id) = st.rect_layers.get(&NEXT_STAGE) {
        ctx.layers.reset_layer(layer_id);
    }

    st.clear_embedded_object_slots_for_stage(NEXT_STAGE);
    st.next_embedded_object_slot.remove(&NEXT_STAGE);
    st.next_nested_object_slot.remove(&NEXT_STAGE);

    // The UI projection owns a separate layer-backed representation of every
    // MWND.  Tear down NEXT synchronously as C_elm_mwnd::finish/reinit does;
    // otherwise a second WIPE started in the same VM drain can render the old
    // NEXT window once before the next projection-sync tick.
    {
        let (ui, layers) = (&mut ctx.ui, &mut ctx.layers);
        ui.clear_mwnd_stage_projection(layers, form_id, NEXT_STAGE);
    }

    if ctx
        .globals
        .focused_stage_mwnd
        .is_some_and(|(focused_form, stage_idx, _)| {
            focused_form == form_id && stage_idx == NEXT_STAGE
        })
    {
        ctx.globals.focused_stage_mwnd = None;
    }
    if ctx
        .globals
        .focused_stage_group
        .is_some_and(|(focused_form, stage_idx, _)| {
            focused_form == form_id && stage_idx == NEXT_STAGE
        })
    {
        ctx.globals.focused_stage_group = None;
    }

    ctx.globals.stage_forms.insert(form_id, st);
}

fn msgbk_state_mut(ctx: &mut CommandContext) -> Option<&mut MsgBackState> {
    let form_id = ctx.ids.form_global_msgbk;
    if form_id == 0 {
        return None;
    }
    Some(ctx.globals.msgbk_forms.entry(form_id).or_default())
}

fn msgbk_scene_line(ctx: &CommandContext) -> (i64, i64) {
    let scn_no = ctx.current_scene_no.unwrap_or(-1);
    let line_no = if ctx.current_line_no > 0 {
        ctx.current_line_no
    } else {
        -1
    };
    (scn_no, line_no)
}

fn msgbk_add_text(ctx: &mut CommandContext, s: &str) {
    if ctx.globals.script.msg_back_off {
        return;
    }
    if s.is_empty() {
        return;
    }
    let (scn_no, line_no) = msgbk_scene_line(ctx);
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.add_msg(s, s, scn_no, line_no);
    ctx.mark_backlog_message();
}

fn msgbk_add_name(ctx: &mut CommandContext, s: &str) {
    if ctx.globals.script.msg_back_off {
        return;
    }
    let (scn_no, line_no) = msgbk_scene_line(ctx);
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.add_name(s, s, scn_no, line_no);
}

fn msgbk_add_koe(ctx: &mut CommandContext, koe_no: i64, chara_no: i64) {
    if ctx.globals.script.msg_back_off {
        return;
    }
    let (scn_no, line_no) = msgbk_scene_line(ctx);
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.add_koe(koe_no, chara_no, scn_no, line_no);
}

fn msgbk_add_new_line_indent(ctx: &mut CommandContext) {
    let (scn_no, line_no) = msgbk_scene_line(ctx);
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.add_new_line_indent(scn_no, line_no);
}

fn msgbk_add_new_line_no_indent(ctx: &mut CommandContext) {
    let (scn_no, line_no) = msgbk_scene_line(ctx);
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.add_new_line_no_indent(scn_no, line_no);
}

fn msgbk_next(ctx: &mut CommandContext) {
    let Some(st) = msgbk_state_mut(ctx) else {
        return;
    };
    st.next();
}

fn ensure_group_in_list(
    group_lists: &mut HashMap<i64, Vec<GroupState>>,
    stage_idx: i64,
    group_idx: usize,
) {
    let list = group_lists.entry(stage_idx).or_default();
    if list.len() <= group_idx {
        list.resize_with(group_idx + 1, GroupState::default);
    }
    let g = &mut list[group_idx];
    // On first touch, initialize to the same "empty" defaults used by the original engine.
    if g.hit_button_no == 0
        && g.pushed_button_no == 0
        && g.decided_button_no == 0
        && g.result == 0
        && g.result_button_no == 0
    {
        g.init_sel();
        g.order = 0;
        g.layer = 0;
        g.cancel_priority = 0;
    }
}

fn ensure_group(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    group_idx: usize,
) {
    let _ = ctx;
    ensure_group_in_list(&mut st.group_lists, stage_idx, group_idx);
}

#[cfg(test)]
mod mwnd_color_tests {
    use super::*;
    use crate::runtime::tables::MwndTemplate;

    #[test]
    fn message_glyphs_inherit_global_colors_when_window_colors_are_unset() {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        ctx.tables.mwnd_templates = vec![MwndTemplate::default()];
        // Summer Pockets RB leaves MWND.000 colors unset and sets black
        // edges globally. Use a nonzero body color to check its inheritance too.
        ctx.tables.mwnd_render.moji_color = 2;
        ctx.tables.mwnd_render.shadow_color = 1;
        ctx.tables.mwnd_render.fuchi_color = 1;
        let mut stage = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut stage, 0, 0);
        let m = &mut stage.mwnd_lists.get_mut(&0).unwrap()[0];
        assert!(mwnd_append_styled_text(&ctx, m, "夏").is_empty());
        let glyph = &m.glyphs[0];
        assert_eq!(glyph.moji_color_no, 2);
        assert_eq!(glyph.shadow_color_no, 1);
        assert_eq!(glyph.fuchi_color_no, 1);
    }

    #[test]
    fn clearing_message_block_clears_name_glyphs_for_subsequent_narration() {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        ctx.tables.mwnd_templates = vec![MwndTemplate {
            name_waku_no: 0,
            ..Default::default()
        }];
        let mut stage = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut stage, 1, 0);
        {
            let m = &mut stage.mwnd_lists.get_mut(&1).unwrap()[0];
            m.name_text = "稲荷".to_string();
            m.name_appear = true;
            mwnd_rebuild_name_glyphs(&ctx, m, 0, "稲荷");
            assert!(!m.name_glyphs.is_empty());

            clear_mwnd_message_block_now(&mut ctx, 1, m);
            assert!(m.name_text.is_empty());
            assert!(m.name_glyphs.is_empty());
            assert!(!m.name_appear);
        }
    }

    #[test]
    fn name_waku_template_and_set_waku_populate_the_name_window_frame() {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        ctx.tables.mwnd_templates = vec![MwndTemplate {
            name_waku_no: 0,
            ..Default::default()
        }];
        ctx.tables.waku_templates = vec![
            crate::runtime::tables::WakuTemplate {
                waku_file: "msg_frame".to_string(),
                filter_file: "msg_filter".to_string(),
                ..Default::default()
            },
            crate::runtime::tables::WakuTemplate {
                waku_file: "name_frame".to_string(),
                filter_file: "name_filter".to_string(),
                filter_margin: (1, 2, 3, 4),
                filter_color: (10, 20, 30, 40),
                filter_config_color: false,
                filter_config_tr: true,
                ..Default::default()
            },
        ];

        let mut stage = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut stage, 0, 0);
        let m = &stage.mwnd_lists[&0][0];
        assert_eq!(m.msg_waku_no, Some(0));
        assert_eq!(m.waku_file, "msg_frame");
        assert_eq!(m.name_waku_no, Some(0));
        assert_eq!(m.name_waku_file, "msg_frame");
        assert_eq!(m.name_filter_file, "msg_filter");

        // set_waku(msg, name) switches both frames independently.
        apply_mwnd_waku_from_gameexe(&mut ctx, &mut stage, 0, 0, Some(0));
        apply_mwnd_name_waku_from_gameexe(&ctx, &mut stage, 0, 0, Some(1));
        let m = &stage.mwnd_lists[&0][0];
        assert_eq!(m.msg_waku_no, Some(0));
        assert_eq!(m.name_waku_no, Some(1));
        assert_eq!(m.name_waku_file, "name_frame");
        assert_eq!(m.name_filter_file, "name_filter");
        assert_eq!(m.name_filter_margin, Some((1, 2, 3, 4)));
        assert_eq!(m.name_filter_color, Some((10, 20, 30, 40)));
        assert!(!m.name_filter_config_color);
        assert!(m.name_filter_config_tr);

        // -1 explicitly removes the name frame (the manual's "no frame").
        apply_mwnd_name_waku_from_gameexe(&ctx, &mut stage, 0, 0, Some(-1));
        let m = &stage.mwnd_lists[&0][0];
        assert_eq!(m.name_waku_no, None);
        assert!(m.name_waku_file.is_empty());
    }

    #[test]
    fn name_waku_without_a_template_clears_the_frame() {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        ctx.tables.mwnd_templates = vec![MwndTemplate::default()];
        let mut stage = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut stage, 0, 0);
        assert_eq!(stage.mwnd_lists[&0][0].name_waku_no, None);

        apply_mwnd_name_waku_from_gameexe(&ctx, &mut stage, 0, 0, Some(7));
        let m = &stage.mwnd_lists[&0][0];
        assert_eq!(m.name_waku_no, None);
        assert!(m.name_waku_file.is_empty());
    }

    #[test]
    fn message_colors_preserve_window_and_inline_overrides() {
        let mut ctx = CommandContext::new(std::path::PathBuf::from("."));
        ctx.tables.mwnd_templates = vec![MwndTemplate {
            moji_color: 0,
            shadow_color: 3,
            fuchi_color: -1,
            ..Default::default()
        }];
        ctx.tables.mwnd_render.moji_color = 2;
        ctx.tables.mwnd_render.shadow_color = 1;
        ctx.tables.mwnd_render.fuchi_color = 4;
        let mut stage = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut stage, 0, 0);
        let m = &mut stage.mwnd_lists.get_mut(&0).unwrap()[0];
        assert_eq!(mwnd_resolved_color_nos(&ctx, m), (0, 3, 4));
        m.moji_color = Some(5);
        m.shadow_color = Some(6);
        m.fuchi_color = Some(0);
        assert!(mwnd_append_styled_text(&ctx, m, "夏").is_empty());
        let glyph = &m.glyphs[0];
        assert_eq!(glyph.moji_color_no, 5);
        assert_eq!(glyph.shadow_color_no, 6);
        assert_eq!(glyph.fuchi_color_no, 0);
    }
}

fn ensure_mwnd(ctx: &mut CommandContext, st: &mut StageFormState, stage_idx: i64, mwnd_idx: usize) {
    {
        let entry = st.mwnd_lists.entry(stage_idx).or_default();
        if entry.len() <= mwnd_idx {
            entry.resize_with(mwnd_idx + 1, MwndState::default);
        }
    }
    let initialized = st
        .mwnd_lists
        .get(&stage_idx)
        .and_then(|list| list.get(mwnd_idx))
        .map(|m| m.initialized_from_gameexe)
        .unwrap_or(false);
    if initialized {
        return;
    }

    let fallback_waku_nos = if let Some(t) = ctx.tables.mwnd_templates.get(mwnd_idx).cloned() {
        if let Some(list) = st.mwnd_lists.get_mut(&stage_idx)
            && let Some(m) = list.get_mut(mwnd_idx)
        {
            m.order = ctx.tables.mwnd_render.order;
            m.novel_mode = t.novel_mode;
            m.mwnd_extend_type = t.extend_type;
            m.window_pos = Some(t.window_pos);
            m.window_size = (t.window_size.0 > 0 && t.window_size.1 > 0).then_some(t.window_size);
            m.message_pos = Some(t.message_pos);
            m.message_margin = Some(t.message_margin);
            m.window_moji_cnt = (t.moji_cnt.0 > 0 && t.moji_cnt.1 > 0).then_some(t.moji_cnt);
            m.name_disp_mode = t.name_disp_mode;
            m.name_bracket = t.name_bracket;
            m.name_window_pos = t.name_window_pos;
            m.name_window_size = t.name_window_size;
            let name_w = t.name_window_size.0.max(1);
            let name_h = t.name_window_size.1.max(1);
            let name_left = match t.name_window_align {
                1 => -(name_w / 2),
                2 => -name_w,
                _ => 0,
            };
            m.name_window_rect = (name_left, 0, name_left + name_w, name_h);
            m.name_message_pos = t.name_msg_pos;
            m.name_message_pos_rep = t.name_msg_pos_rep;
            m.name_message_margin = t.name_msg_margin;
            m.name_extend_type = t.name_extend_type;
            m.name_window_align = t.name_window_align;
            m.overflow_check_size = t.overflow_check_size;
            m.face_hide_name = t.face_hide_name;
            m.ruby_size = t.ruby_size.max(1);
            m.ruby_space = t.ruby_space;
            m.moji_size = None;
            m.moji_space = Some(t.moji_space);
            m.moji_color = None;
            m.shadow_color = None;
            m.fuchi_color = None;
            m.cursor_pos = (0, 0);
            m.moji_rep_pos = (0, 0);
            m.cur_msg_type = -1;
            m.line_head = true;
            m.window_appear = m.open;
            m.name_moji_color = None;
            m.name_shadow_color = None;
            m.name_fuchi_color = None;
            m.open_anime_type = t.open_anime_type;
            m.open_anime_time = t.open_anime_time;
            m.close_anime_type = t.close_anime_type;
            m.close_anime_time = t.close_anime_time;
        }
        Some((t.waku_no, t.name_waku_no))
    } else {
        None
    };

    if let Some((waku_no, name_waku_no)) = fallback_waku_nos {
        apply_mwnd_waku_from_gameexe(ctx, st, stage_idx, mwnd_idx, Some(waku_no));
        apply_mwnd_name_waku_from_gameexe(ctx, st, stage_idx, mwnd_idx, Some(name_waku_no));
    }

    if let Some(list) = st.mwnd_lists.get_mut(&stage_idx)
        && let Some(m) = list.get_mut(mwnd_idx)
    {
        finish_mwnd_init(ctx, m, mwnd_idx);
    }
}

fn finish_mwnd_init(ctx: &CommandContext, m: &mut MwndState, mwnd_idx: usize) {
    if let Some(t) = ctx.tables.mwnd_templates.get(mwnd_idx) {
        let render = &ctx.tables.mwnd_render;
        m.vertical_writing = render.vertical_writing;
        m.default_moji_size = t.moji_size.max(1);
        // Negative per-window colors inherit the global MWND defaults.
        let color = |value: i64, global| if value < 0 { global } else { value };
        m.default_moji_color = color(t.moji_color, render.moji_color);
        m.default_shadow_color = color(t.shadow_color, render.shadow_color);
        m.default_fuchi_color = color(t.fuchi_color, render.fuchi_color);
        m.default_name_moji_color = color(t.name_moji_color, render.moji_color);
        m.default_name_shadow_color = color(t.name_shadow_color, render.shadow_color);
        m.default_name_fuchi_color = color(t.name_fuchi_color, render.fuchi_color);
    }
    m.initialized_from_gameexe = true;
    // Original saves carry message-window glyph records. Older Rust
    // saves only carried the flat text; rebuild deterministic default
    // glyph records so loaded text still uses the original layout path.
    if m.glyphs.is_empty() && !m.msg_text.is_empty() {
        let saved_text = m.msg_text.clone();
        m.cursor_pos = (0, 0);
        m.line_head = true;
        let _ = mwnd_append_styled_text(ctx, m, &saved_text);
    }
}

fn apply_mwnd_name_waku_template_fields(
    m: &mut crate::runtime::globals::MwndState,
    waku_no: i64,
    waku: &crate::runtime::tables::WakuTemplate,
) {
    m.name_waku_no = Some(waku_no);
    m.name_waku_file = waku.waku_file.clone();
    m.name_filter_file = waku.filter_file.clone();
    m.name_filter_margin = Some(waku.filter_margin);
    m.name_filter_color = Some(waku.filter_color);
    m.name_filter_config_color = waku.filter_config_color;
    m.name_filter_config_tr = waku.filter_config_tr;
}

fn clear_mwnd_name_waku_template_fields(m: &mut crate::runtime::globals::MwndState) {
    m.name_waku_no = None;
    m.name_waku_file.clear();
    m.name_filter_file.clear();
    m.name_filter_margin = None;
    m.name_filter_color = None;
    m.name_filter_config_color = false;
    m.name_filter_config_tr = false;
}

fn clear_mwnd_waku_template_fields(m: &mut crate::runtime::globals::MwndState) {
    m.waku_file.clear();
    m.filter_file.clear();
    m.filter_margin = None;
    m.filter_color = None;
    m.filter_config_color = false;
    m.filter_config_tr = false;
    m.waku_extend_type = 0;
    m.icon_no = -1;
    m.page_icon_no = -1;
    m.key_icon_appear = false;
    m.key_icon_pos = None;
    m.key_icon_mode = 0;
    m.icon_pos_type = 0;
    m.icon_pos_base = 0;
    m.icon_pos = None;
    m.waku_button_layout.clear();
    m.waku_face_pos.clear();
    // Preserve an explicitly disabled frame through INIT_WAKU_FILE and saves.
    m.msg_waku_no = Some(-1);
}

fn init_mwnd_waku_file_from_current_template(
    ctx: &CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
) {
    let fallback = ctx.tables.mwnd_templates.get(mwnd_idx).map(|t| t.waku_no);
    let waku_no = st
        .mwnd_lists
        .get(&stage_idx)
        .and_then(|list| list.get(mwnd_idx))
        .and_then(|m| m.msg_waku_no)
        .or(fallback);
    let Some(waku) = waku_no
        .and_then(|n| (n >= 0).then_some(n as usize))
        .and_then(|idx| ctx.tables.waku_templates.get(idx))
    else {
        return;
    };
    if let Some(m) = st
        .mwnd_lists
        .get_mut(&stage_idx)
        .and_then(|list| list.get_mut(mwnd_idx))
    {
        m.waku_file = waku.waku_file.clone();
    }
}

fn create_mwnd_face_object(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
    face_idx: usize,
    file_name: &str,
    obj: &mut ObjectState,
) {
    let slot_key = format!("mwnd_waku_face_{mwnd_idx}_{face_idx}");
    let slot = obj
        .nested_runtime_slot
        .unwrap_or_else(|| next_embedded_object_slot(st, stage_idx, &slot_key));
    object_clear_backend(ctx, obj, stage_idx, slot);
    obj.nested_runtime_slot = Some(slot);
    obj.init_type_like();
    obj.init_param_like();

    let (resource_file, tonecurve_no) = split_create_pct_file_name_like_cpp(file_name);
    if resource_file.is_empty() {
        return;
    }
    if let Some(tonecurve_no) = tonecurve_no {
        obj.base.tonecurve_no = tonecurve_no;
    }

    let create_result = {
        let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
        gfx.object_create(
            images,
            layers,
            stage_idx,
            slot as i64,
            resource_file,
            1,
            0,
            0,
            0,
        )
    };
    let create_ok = create_result.is_ok();
    if let Err(ref err) = create_result {
        ctx.unknown.record_note(&format!(
            "MWND.WAKU.FACE.CREATE.failed:stage={stage_idx}:mwnd={mwnd_idx}:face={face_idx}:file={file_name}:{err}"
        ));
        log::error!(
            "MWND face PCT load failed: stage={} mwnd={} face={} slot={} file={}: {err:#}",
            stage_idx,
            mwnd_idx,
            face_idx,
            slot,
            file_name
        );
        clear_failed_gfx_backing(ctx, stage_idx, slot, "MWND face PCT load failure");
    }
    if create_ok {
        hide_embedded_gfx_backing(ctx, true, stage_idx, slot);
    }

    obj.used = true;
    obj.backend = if create_ok {
        ObjectBackend::Gfx
    } else {
        ObjectBackend::None
    };
    obj.object_type = 2;
    obj.file_name = create_ok.then(|| resource_file.to_string());
    obj.string_value = None;
    obj.base.disp = 1;
    obj.base.x = 0;
    obj.base.y = 0;
    obj.base.patno = 0;
    obj.base.layer = 0;
    if create_ok {
        mark_cgtable_look_from_object_create(
            &mut ctx.tables,
            ctx.globals.cg_table_off,
            resource_file,
        );
    }
}

fn create_mwnd_template_button_object(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
    btn_idx: usize,
    button: &crate::runtime::tables::WakuButtonTemplate,
    obj: &mut ObjectState,
) {
    if button.file_name.is_empty() {
        return;
    }
    let (resource_file, tonecurve_no) = split_create_pct_file_name_like_cpp(&button.file_name);
    if resource_file.is_empty() {
        return;
    }

    // SET_WAKU resets the contents of each embedded slot but retains its identity.
    let slot = obj.nested_runtime_slot.unwrap_or_else(|| {
        let key = format!("mwnd_waku_button_{mwnd_idx}_{btn_idx}");
        next_embedded_object_slot(st, stage_idx, &key)
    });
    obj.nested_runtime_slot = Some(slot);
    if let Some(tonecurve_no) = tonecurve_no {
        obj.base.tonecurve_no = tonecurve_no;
    }

    let patno = button.cut_no.max(0);
    let create_result = {
        let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
        gfx.object_create(
            images,
            layers,
            stage_idx,
            slot as i64,
            resource_file,
            1,
            0,
            0,
            patno,
        )
    };
    let create_ok = create_result.is_ok();
    if let Err(ref err) = create_result {
        ctx.unknown.record_note(&format!(
            "MWND.WAKU.BTN.CREATE.failed:stage={stage_idx}:mwnd={mwnd_idx}:button={btn_idx}:file={}:patno={patno}:{err}",
            button.file_name
        ));
        log::error!(
            "MWND button PCT load failed: stage={} mwnd={} button={} slot={} file={} patno={}: {err:#}",
            stage_idx,
            mwnd_idx,
            btn_idx,
            slot,
            button.file_name,
            patno
        );
        clear_failed_gfx_backing(ctx, stage_idx, slot, "MWND button PCT load failure");
    }
    if create_ok {
        hide_embedded_gfx_backing(ctx, true, stage_idx, slot);
    }

    obj.used = true;
    obj.backend = if create_ok {
        ObjectBackend::Gfx
    } else {
        ObjectBackend::None
    };
    obj.object_type = 2;
    obj.file_name = create_ok.then(|| resource_file.to_string());
    obj.string_value = None;
    obj.base.disp = 1;
    obj.base.x = 0;
    obj.base.y = 0;
    obj.base.patno = 0;
    obj.base.layer = ctx.tables.mwnd_render.moji_layer_rep;
    obj.button.enabled = true;
    obj.button.button_no = btn_idx as i64;
    obj.button.set_group_no(-1);
    obj.button.cut_no = button.cut_no;
    obj.button.action_no = button.action_no;
    obj.button.se_no = button.se_no;
    if button.sys_type == crate::runtime::TNM_SYSCOM_TYPE_QUICK_LOAD {
        super::syscom::prepare_quick_load_button(ctx, button.sys_type_opt);
    }
    obj.button.sys_type = button.sys_type;
    obj.button.sys_type_opt = button.sys_type_opt;
    obj.button.mode = button.btn_mode;
    obj.button.state = 0;
    obj.button.hit = false;
    obj.button.pushed = false;
    obj.button.decided_action_scn_name = button.scn_name.clone();
    obj.button.decided_action_cmd_name = button.cmd_name.clone();
    obj.button.decided_action_z_no = button.z_no;
    obj.frame_action = ObjectFrameActionState::default();
    if !button.frame_action_cmd_name.is_empty() {
        obj.frame_action.scn_name = button.frame_action_scn_name.clone();
        obj.frame_action.cmd_name = button.frame_action_cmd_name.clone();
        obj.frame_action.end_time = -1;
        obj.frame_action.real_time_flag = false;
        obj.frame_action.end_flag = false;
        obj.frame_action.counter.start();
    }
    if sg_debug_enabled_local() {
        eprintln!(
            "[SG_DEBUG][BUTTON_TRACE][MWND_TEMPLATE] create stage={} mwnd={} button_idx={} runtime_slot={} file={} cut={} action_no={} se_no={} sys_type={} sys_opt={} mode={} enabled={} state={} callback={}::{}/{} frame_action={}::{}",
            stage_idx,
            mwnd_idx,
            btn_idx,
            slot,
            button.file_name,
            obj.button.cut_no,
            obj.button.action_no,
            obj.button.se_no,
            obj.button.sys_type,
            obj.button.sys_type_opt,
            obj.button.mode,
            obj.button.enabled,
            obj.button.state,
            obj.button.decided_action_scn_name,
            obj.button.decided_action_cmd_name,
            obj.button.decided_action_z_no,
            obj.frame_action.scn_name,
            obj.frame_action.cmd_name
        );
    }
    mark_cgtable_look_from_object_create(&mut ctx.tables, ctx.globals.cg_table_off, resource_file);
}

// C_elm_mwnd::set_waku substitutes the Gameexe value only for TNM_USE_DEFAULT.
// An explicit -1 disables the frame, including when a default exists.
fn mwnd_waku_number(requested: Option<i64>, fallback: i64) -> i64 {
    match requested {
        None | Some(-2) => fallback,
        Some(number) => number,
    }
}

fn reinit_mwnd_waku(ctx: &mut CommandContext, stage_idx: i64, m: &mut MwndState) {
    // C_elm_mwnd_waku::reinit runs before the template lookup, even for
    // a frameless window. Each fixed list keeps its slots and loses its children.
    for list in [&mut m.button_list, &mut m.face_list, &mut m.object_list] {
        for (idx, obj) in list.iter_mut().enumerate() {
            let slot = obj.runtime_slot_or(idx);
            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, slot);
            obj.used = false;
        }
    }
    m.face_file.clear();
    m.face_no = 0;
    clear_mwnd_waku_template_fields(m);
}

fn apply_mwnd_waku_from_gameexe(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
    requested_waku_no: Option<i64>,
) {
    let fallback = ctx
        .tables
        .mwnd_templates
        .get(mwnd_idx)
        .map(|t| t.waku_no)
        .unwrap_or(-1);
    let waku_no = mwnd_waku_number(requested_waku_no, fallback);
    let Some(m) = st
        .mwnd_lists
        .get_mut(&stage_idx)
        .and_then(|list| list.get_mut(mwnd_idx))
    else {
        return;
    };
    reinit_mwnd_waku(ctx, stage_idx, m);
    let Some(waku) = usize::try_from(waku_no)
        .ok()
        .and_then(|idx| ctx.tables.waku_templates.get(idx))
        .cloned()
    else {
        return;
    };

    m.msg_waku_no = Some(waku_no);
    m.waku_file = waku.waku_file.clone();
    m.filter_file = waku.filter_file.clone();
    m.filter_margin = Some(waku.filter_margin);
    m.filter_color = Some(waku.filter_color);
    m.filter_config_color = waku.filter_config_color;
    m.filter_config_tr = waku.filter_config_tr;
    rebuild_mwnd_waku_template(ctx, st, stage_idx, mwnd_idx, &waku);
}

// C_elm_mwnd_waku::load rebuilds buttons and layout from the saved template.
// Frame files, filters, faces and embedded objects belong to the save.
fn rebuild_mwnd_waku_template(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
    waku: &crate::runtime::tables::WakuTemplate,
) {
    let m = &mut st.mwnd_lists.get_mut(&stage_idx).unwrap()[mwnd_idx];
    m.waku_extend_type = waku.extend_type;
    m.icon_no = waku.icon_no;
    m.page_icon_no = waku.page_icon_no;
    m.icon_pos_type = waku.icon_pos_type;
    m.icon_pos_base = waku.icon_pos_base;
    m.icon_pos = Some(waku.icon_pos);
    m.waku_button_layout = waku
        .buttons
        .iter()
        .map(|b| (b.pos_base, b.pos.0, b.pos.1))
        .collect();
    m.waku_face_pos = waku.face_pos.clone();
    if m.button_list.len() < waku.buttons.len() {
        m.button_list
            .resize_with(waku.buttons.len(), ObjectState::default);
    }
    if m.face_list.len() < waku.face_pos.len() {
        m.face_list
            .resize_with(waku.face_pos.len(), ObjectState::default);
    }
    if m.object_list.len() < waku.object_cnt {
        m.object_list
            .resize_with(waku.object_cnt, ObjectState::default);
    }
    let mut button_list = std::mem::take(&mut m.button_list);
    for (idx, (button, obj)) in waku.buttons.iter().zip(&mut button_list).enumerate() {
        create_mwnd_template_button_object(ctx, st, stage_idx, mwnd_idx, idx, button, obj);
    }
    st.mwnd_lists.get_mut(&stage_idx).unwrap()[mwnd_idx].button_list = button_list;
}

fn apply_mwnd_name_waku_from_gameexe(
    ctx: &CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    mwnd_idx: usize,
    requested_waku_no: Option<i64>,
) {
    let fallback = ctx
        .tables
        .mwnd_templates
        .get(mwnd_idx)
        .map(|t| t.name_waku_no)
        .unwrap_or(-1);
    let waku_no = mwnd_waku_number(requested_waku_no, fallback);
    let Some(waku) = (waku_no >= 0)
        .then_some(waku_no as usize)
        .and_then(|idx| ctx.tables.waku_templates.get(idx))
        .cloned()
    else {
        if let Some(list) = st.mwnd_lists.get_mut(&stage_idx)
            && let Some(m) = list.get_mut(mwnd_idx)
        {
            clear_mwnd_name_waku_template_fields(m);
        }
        return;
    };

    if let Some(list) = st.mwnd_lists.get_mut(&stage_idx)
        && let Some(m) = list.get_mut(mwnd_idx)
    {
        apply_mwnd_name_waku_template_fields(m, waku_no, &waku);
    }
}

fn ensure_btnselitem(
    _ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    item_idx: usize,
) {
    let list = st.btnselitem_lists.entry(stage_idx).or_default();
    if list.len() <= item_idx {
        list.resize_with(item_idx + 1, BtnSelItemState::default);
    }
}

fn hide_embedded_gfx_backing(
    ctx: &mut CommandContext,
    embedded_tree: bool,
    stage_idx: i64,
    runtime_slot: usize,
) {
    if !embedded_tree {
        return;
    }
    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
    let _ = gfx.object_set_disp(images, layers, stage_idx, runtime_slot as i64, 0);
}

fn next_embedded_object_slot(st: &mut StageFormState, stage_idx: i64, key: &str) -> usize {
    let embedded_object_slot_base = st.backend_slot_base + EMBEDDED_OBJECT_SLOT_OFFSET;

    let full = format!("{stage_idx}:{key}");
    if let Some(&v) = st.embedded_object_slots.get(&full) {
        st.embedded_object_slots_by_stage
            .entry(stage_idx)
            .or_default()
            .insert(v);
        return v;
    }

    let next_entry = st
        .next_embedded_object_slot
        .entry(stage_idx)
        .or_insert(embedded_object_slot_base);
    if *next_entry < embedded_object_slot_base {
        *next_entry = embedded_object_slot_base;
    }
    let slot = *next_entry;
    *next_entry += 1;
    st.register_embedded_object_slot(stage_idx, full, slot);
    slot
}

// -----------------------------------------------------------------------------
// OBJECT / OBJECTLIST
// -----------------------------------------------------------------------------

fn resolve_object_list_op(op: i32) -> ObjectListOpKind {
    if op == crate::runtime::forms::codes::OBJECTLIST_GET_SIZE {
        ObjectListOpKind::GetSize
    } else if op == crate::runtime::forms::codes::OBJECTLIST_RESIZE {
        ObjectListOpKind::Resize
    } else {
        ObjectListOpKind::Unknown
    }
}

fn dispatch_object_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    let k = resolve_object_list_op(op);
    match k {
        ObjectListOpKind::GetSize => {
            ctx.stack
                .push(Value::Int(st.object_list_len(stage_idx) as i64));
            true
        }
        ObjectListOpKind::Resize => {
            let Some(n0) = script_args.first().and_then(as_i64) else {
                push_ok(ctx, ret_form);
                return true;
            };
            let n = if n0 < 0 { 0 } else { n0 as usize };
            sg_debug_stage!("stage={} OBJECTLIST_RESIZE {}", stage_idx, n);

            resize_stage_object_list_like_cpp(ctx, st, stage_idx, n);
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectListOpKind::Unknown => false,
    }
}

fn dispatch_embedded_object_list_op(
    ctx: &mut CommandContext,
    stage_idx: i64,
    list: &mut Vec<ObjectState>,
    strict: &mut bool,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> Option<bool> {
    if op == crate::runtime::forms::codes::OBJECTLIST_GET_SIZE {
        ctx.stack.push(Value::Int(list.len() as i64));
        return Some(true);
    }
    if op == crate::runtime::forms::codes::OBJECTLIST_RESIZE {
        let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
        if n < list.len() {
            clear_embedded_object_list_tail(ctx, list, stage_idx, n);
            list.truncate(n);
        } else if n > list.len() {
            list.resize_with(n, ObjectState::default);
        }
        *strict = true;
        push_ok(ctx, ret_form);
        return Some(true);
    }
    None
}

fn dispatch_embedded_object_item_ref(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    list: &mut Vec<ObjectState>,
    strict: bool,
    child_idx: i64,
    ret_form: Option<i64>,
    al_id: Option<i64>,
    slot_key: &str,
    element_prefix: Vec<i32>,
) -> bool {
    if child_idx < 0 {
        match ret_form {
            Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
            None => ctx.stack.push(Value::Int(0)),
        }
        return true;
    }
    let idx = child_idx as usize;
    if idx >= list.len() {
        if strict {
            match ret_form {
                Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
                None => ctx.stack.push(Value::Int(0)),
            }
            return true;
        }
        list.resize_with(idx + 1, ObjectState::default);
    }

    let indexed_slot_key = format!("{slot_key}_{idx}");
    let allocated_runtime_slot = next_embedded_object_slot(st, stage_idx, &indexed_slot_key);
    let runtime_slot = list[idx]
        .nested_runtime_slot
        .unwrap_or(allocated_runtime_slot);
    sg_mwnd_object_trace!(
        "embedded_item_op resolved idx={} runtime_slot={} allocated_runtime_slot={} indexed_slot_key={} before_child used={} type={} backend={:?} file={} child_len={} nested_slot={:?}",
        idx,
        runtime_slot,
        allocated_runtime_slot,
        indexed_slot_key,
        list[idx].used,
        list[idx].object_type,
        list[idx].backend,
        list[idx].file_name.as_deref().unwrap_or("-"),
        list[idx].runtime.child_objects.len(),
        list[idx].nested_runtime_slot
    );
    if list[idx].nested_runtime_slot.is_none() {
        list[idx].nested_runtime_slot = Some(runtime_slot);
    }

    ctx.globals.current_stage_object = Some((stage_idx, runtime_slot));
    ctx.globals.current_object_chain = Some(element_prefix.clone());

    if al_id == Some(1) {
        ctx.stack.push(Value::Int(0));
    } else {
        ctx.stack.push(Value::Element(element_prefix));
    }
    true
}

fn dispatch_embedded_object_child_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    parent: &mut ObjectState,
    parent_runtime_slot: usize,
    child_idx: i64,
    child_op: i32,
    child_tail: &[i32],
    script_args: &[Value],
    ret_form: Option<i64>,
    rhs: Option<&Value>,
    al_id: Option<i64>,
    parent_prefix: Option<Vec<i32>>,
) -> bool {
    if child_idx < 0 {
        match ret_form {
            Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
            None => ctx.stack.push(Value::Int(0)),
        }
        return true;
    }

    let mut source_snapshot = if object_op_chain_needs_source_snapshot(
        ctx,
        child_op,
        child_tail,
        al_id,
        rhs,
        script_args,
    ) {
        rhs.or_else(|| script_args.first()).and_then(|v| match v {
            Value::Element(e) => clone_object_from_element(ctx, st, e),
            _ => None,
        })
    } else {
        None
    };

    let child_u = child_idx as usize;
    if parent.runtime.child_objects.len() <= child_u {
        parent
            .runtime
            .child_objects
            .resize_with(child_u + 1, ObjectState::default);
    }
    parent.used = true;
    if !parent.has_int_prop(ctx.ids.obj_disp) {
        parent.set_int_prop(&ctx.ids, ctx.ids.obj_disp, 1);
    }

    let child_runtime_slot =
        nested_object_slot(st, stage_idx, &mut parent.runtime.child_objects[child_u]);
    if !parent.runtime.child_objects[child_u].has_int_prop(ctx.ids.obj_disp) {
        parent.runtime.child_objects[child_u].set_int_prop(&ctx.ids, ctx.ids.obj_disp, 1);
    }
    parent.runtime.child_objects[child_u].used = true;

    let prev_stage_object = ctx.globals.current_stage_object;
    let prev_chain = match parent_prefix {
        Some(mut prefix) => {
            prefix.extend([
                crate::runtime::forms::codes::elm_value::OBJECT_CHILD,
                ctx.ids.elm_array,
                child_u as i32,
            ]);
            ctx.globals.current_object_chain.replace(prefix)
        }
        None => ctx.globals.current_object_chain.clone(),
    };
    ctx.globals.current_stage_object = Some((stage_idx, child_runtime_slot));

    sg_mwnd_object_trace!(
        "embedded_child_direct enter parent_slot={} child_idx={} child_runtime_slot={} child_op={} child_tail={:?}",
        parent_runtime_slot,
        child_u,
        child_runtime_slot,
        child_op,
        child_tail
    );

    let handled = {
        let StageFormState {
            backend_slot_base,
            group_lists,
            rect_layers,
            next_nested_object_slot,
            ..
        } = st;
        let mut stage = ObjectDispatchStage {
            backend_slot_base: *backend_slot_base,
            group_lists,
            rect_layers,
            next_nested_object_slot,
            embedded_tree: true,
        };
        dispatch_object_state_op(
            ctx,
            &mut stage,
            stage_idx,
            child_u,
            &mut parent.runtime.child_objects[child_u],
            child_op,
            child_tail,
            script_args,
            ret_form,
            rhs,
            al_id,
            &mut source_snapshot,
        )
    };

    // The chain being replaced is recycled (see `IntVecPool`).
    if let Some(used) = std::mem::replace(&mut ctx.globals.current_object_chain, prev_chain) {
        ctx.int_vec_pool.give(used);
    }
    ctx.globals.current_stage_object = prev_stage_object;

    let child_after = &mut parent.runtime.child_objects[child_u];
    child_after.nested_runtime_slot = Some(child_runtime_slot);

    sg_mwnd_object_trace!(
        "embedded_child_direct exit parent_slot={} child_idx={} child_runtime_slot={} handled={} after_child used={} type={} backend={:?} file={} disp={} pos=({}, {}) tr={} alpha={} nested_slot={:?}",
        parent_runtime_slot,
        child_u,
        child_runtime_slot,
        handled,
        child_after.used,
        child_after.object_type,
        child_after.backend,
        child_after.file_name.as_deref().unwrap_or("-"),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_x),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_y),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
        child_after.nested_runtime_slot
    );

    handled
}

fn dispatch_embedded_object_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    list: &mut Vec<ObjectState>,
    strict: bool,
    child_idx: i64,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    ret_form: Option<i64>,
    rhs: Option<&Value>,
    al_id: Option<i64>,
    slot_key: &str,
    element_prefix: Option<Vec<i32>>,
) -> bool {
    let trace_prefix = element_prefix.clone();
    sg_mwnd_object_trace!(
        "embedded_item_op enter stage={} list_len={} strict={} child_idx={} op={} tail={:?} al_id={:?} ret_form={:?} args={:?} rhs={:?} slot_key={} prefix={:?}",
        stage_idx,
        list.len(),
        strict,
        child_idx,
        op,
        tail,
        al_id,
        ret_form,
        script_args,
        rhs,
        slot_key,
        trace_prefix
    );
    if child_idx < 0 {
        match ret_form {
            Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
            None => ctx.stack.push(Value::Int(0)),
        }
        return true;
    }
    let idx = child_idx as usize;
    if idx >= list.len() {
        if strict {
            match ret_form {
                Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
                None => ctx.stack.push(Value::Int(0)),
            }
            return true;
        }
        list.resize_with(idx + 1, ObjectState::default);
    }
    let indexed_slot_key = format!("{slot_key}_{idx}");
    let original_nested_runtime_slot = list[idx].nested_runtime_slot;
    let allocated_runtime_slot = original_nested_runtime_slot
        .unwrap_or_else(|| next_embedded_object_slot(st, stage_idx, &indexed_slot_key));
    let runtime_slot = allocated_runtime_slot;
    sg_mwnd_object_trace!(
        "embedded_item_op resolved idx={} runtime_slot={} allocated_runtime_slot={} indexed_slot_key={} before_child used={} type={} backend={:?} file={} child_len={} nested_slot={:?}",
        idx,
        runtime_slot,
        allocated_runtime_slot,
        indexed_slot_key,
        list[idx].used,
        list[idx].object_type,
        list[idx].backend,
        list[idx].file_name.as_deref().unwrap_or("-"),
        list[idx].runtime.child_objects.len(),
        list[idx].nested_runtime_slot
    );

    if op == crate::runtime::forms::codes::elm_value::OBJECT_CHILD
        && tail.len() >= 3
        && (tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
    {
        if list[idx].nested_runtime_slot.is_none() {
            list[idx].nested_runtime_slot = Some(runtime_slot);
        }
        let nested_child_idx = tail[1] as i64;
        let nested_child_op = tail[2];
        let nested_child_tail = &tail[3..];
        return dispatch_embedded_object_child_item_op(
            ctx,
            st,
            stage_idx,
            &mut list[idx],
            runtime_slot,
            nested_child_idx,
            nested_child_op,
            nested_child_tail,
            script_args,
            ret_form,
            rhs,
            al_id,
            element_prefix,
        );
    }

    // Embedded MWND/BTNSELITEM objects are C_elm_object instances owned by
    // their respective object lists in the original engine. Dispatch directly
    // against that ObjectState instead of moving it through a top-level scratch
    // stage slot.
    if list[idx].nested_runtime_slot.is_none() {
        list[idx].nested_runtime_slot = Some(runtime_slot);
    }

    let mut source_snapshot =
        if object_op_chain_needs_source_snapshot(ctx, op, tail, al_id, rhs, script_args) {
            rhs.or_else(|| script_args.first()).and_then(|v| match v {
                Value::Element(e) => clone_object_from_element(ctx, st, e),
                _ => None,
            })
        } else {
            None
        };

    let prev_stage_object = ctx.globals.current_stage_object;
    let prev_chain = match element_prefix {
        Some(prefix) => ctx.globals.current_object_chain.replace(prefix),
        None => ctx.globals.current_object_chain.clone(),
    };
    ctx.globals.current_stage_object = Some((stage_idx, runtime_slot));

    let handled = {
        let StageFormState {
            backend_slot_base,
            group_lists,
            rect_layers,
            next_nested_object_slot,
            ..
        } = st;
        let mut stage = ObjectDispatchStage {
            backend_slot_base: *backend_slot_base,
            group_lists,
            rect_layers,
            next_nested_object_slot,
            embedded_tree: true,
        };
        dispatch_object_state_op(
            ctx,
            &mut stage,
            stage_idx,
            idx,
            &mut list[idx],
            op,
            tail,
            script_args,
            ret_form,
            rhs,
            al_id,
            &mut source_snapshot,
        )
    };

    sg_mwnd_object_trace!(
        "embedded_item_op dispatched idx={} runtime_slot={} handled={} op={} tail={:?} current_chain_after_dispatch={:?} current_stage_object_after_dispatch={:?}",
        idx,
        runtime_slot,
        handled,
        op,
        tail,
        ctx.globals.current_object_chain,
        ctx.globals.current_stage_object
    );

    // The chain being replaced is recycled (see `IntVecPool`).
    if let Some(used) = std::mem::replace(&mut ctx.globals.current_object_chain, prev_chain) {
        ctx.int_vec_pool.give(used);
    }
    ctx.globals.current_stage_object = prev_stage_object;

    if let Some(slot) = original_nested_runtime_slot {
        list[idx].nested_runtime_slot = Some(slot);
    } else if list[idx].nested_runtime_slot.is_none() {
        list[idx].nested_runtime_slot = Some(runtime_slot);
    }

    let child_after = &list[idx];
    sg_mwnd_object_trace!(
        "embedded_item_op exit idx={} runtime_slot={} handled={} after_child used={} type={} backend={:?} file={} disp={} pos=({}, {}) tr={} alpha={} child_len={} nested_slot={:?}",
        idx,
        runtime_slot,
        handled,
        child_after.used,
        child_after.object_type,
        child_after.backend,
        child_after.file_name.as_deref().unwrap_or("-"),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_x),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_y),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
        child_after.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
        child_after.runtime.child_objects.len(),
        child_after.nested_runtime_slot
    );

    handled
}

fn embedded_object_op_rebuilds_backend(ids: &constants::RuntimeConstants, op: i32) -> bool {
    match resolve_object_op(ids, op) {
        ObjectOpKind::Init
        | ObjectOpKind::Free
        | ObjectOpKind::CreatePct
        | ObjectOpKind::CreateRect
        | ObjectOpKind::CreateString
        | ObjectOpKind::CreateCopyFrom => return true,
        _ => {}
    }

    op == constants::elm_value::OBJECT_CREATE_NUMBER
        || op == constants::elm_value::OBJECT_CREATE_WEATHER
        || op == constants::elm_value::OBJECT_CREATE_SAVE_THUMB
        || op == constants::elm_value::OBJECT_CREATE_CAPTURE_THUMB
        || op == constants::elm_value::OBJECT_CREATE_CAPTURE
        || op == constants::elm_value::OBJECT_CREATE_FROM_CAPTURE_FILE
        || op == constants::elm_value::OBJECT_CREATE_MOVIE
        || op == constants::elm_value::OBJECT_CREATE_MOVIE_LOOP
        || op == constants::elm_value::OBJECT_CREATE_MOVIE_WAIT
        || op == constants::elm_value::OBJECT_CREATE_MOVIE_WAIT_KEY
        || op == constants::elm_value::OBJECT_CREATE_EMOTE
        || op == constants::elm_value::OBJECT_CREATE_MESH
        || op == constants::elm_value::OBJECT_CREATE_BILLBOARD
}

fn ensure_object_for_access(
    ctx: &CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    obj_idx: usize,
) -> bool {
    let backend_slot_base = st.backend_slot_base;
    let strict = st
        .object_list_strict
        .get(&stage_idx)
        .copied()
        .unwrap_or(false);
    let entry = st.object_lists.entry(stage_idx).or_default();
    if entry.len() <= obj_idx {
        if strict {
            return false;
        }
        entry.extend((0..(obj_idx + 1 - entry.len())).map(|_| ObjectState::default()));
    }
    if backend_slot_base != 0
        && let Some(obj) = entry.get_mut(obj_idx)
    {
        obj.backend_runtime_slot = Some(backend_slot_base + obj_idx);
    }

    let needed = obj_idx + 1;
    let slot_use = st.object_slot_use.entry(stage_idx).or_default();
    if slot_use.len() < needed {
        for idx in slot_use.len()..needed {
            slot_use.push(if backend_slot_base != 0 {
                true
            } else {
                stage_object_use_at(ctx, idx)
            });
        }
    }
    true
}

fn nested_object_slot_with_state(
    backend_slot_base: usize,
    next_nested_object_slot: &mut HashMap<i64, usize>,
    stage_idx: i64,
    obj: &mut ObjectState,
) -> usize {
    let nested_object_slot_base = backend_slot_base + NESTED_OBJECT_SLOT_OFFSET;
    let next_entry = next_nested_object_slot
        .entry(stage_idx)
        .or_insert(nested_object_slot_base);
    if *next_entry < nested_object_slot_base {
        *next_entry = nested_object_slot_base;
    }
    obj.ensure_runtime_slot(next_entry)
}

fn nested_object_slot(st: &mut StageFormState, stage_idx: i64, obj: &mut ObjectState) -> usize {
    nested_object_slot_with_state(
        st.backend_slot_base,
        &mut st.next_nested_object_slot,
        stage_idx,
        obj,
    )
}

fn ensure_rect_layer_in_map(
    ctx: &mut CommandContext,
    rect_layers: &mut HashMap<i64, LayerId>,
    stage_idx: i64,
) -> usize {
    if let Some(&id) = rect_layers.get(&stage_idx) {
        return id;
    }
    let id = ctx.layers.create_layer();
    rect_layers.insert(stage_idx, id);
    id
}

fn ensure_rect_layer(ctx: &mut CommandContext, st: &mut StageFormState, stage_idx: i64) -> usize {
    ensure_rect_layer_in_map(ctx, &mut st.rect_layers, stage_idx)
}

fn load_siglus_emote_runtime(
    ctx: &CommandContext,
    file_name: &str,
) -> Result<crate::emote::SiglusEmoteRuntime> {
    let sources = file_name
        .split('|')
        .map(|name| {
            let path = crate::resource::resolve_emote_psb_path(
                &ctx.project_dir,
                &ctx.globals.append_dir,
                name,
            )?
            .ok_or_else(|| {
                anyhow::anyhow!("Emote PSB not found by tnm_find_psb rules: {name}.psb")
            })?;
            crate::resource::read_file_bytes(&path)
        })
        .collect::<Result<Vec<_>>>()?;
    let slices = sources.iter().map(Vec::as_slice).collect::<Vec<_>>();
    crate::emote::SiglusEmoteRuntime::from_psb_sources(&slices, ctx.emote_key)
        .map_err(|err| anyhow::anyhow!("failed to load Emote {file_name:?}: {err:#}"))
}

fn bind_emote_backend_with_layers(
    ctx: &mut CommandContext,
    rect_layers: &mut HashMap<i64, LayerId>,
    obj: &mut ObjectState,
    stage_idx: i64,
) {
    let width = obj.emote.width.max(1).min(u32::MAX as i64) as u32;
    let height = obj.emote.height.max(1).min(u32::MAX as i64) as u32;
    let layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
    let Some(sprite_id) = ctx
        .layers
        .layer_mut(layer_id)
        .map(|layer| layer.create_sprite())
    else {
        return;
    };
    if let Some(sprite) = ctx
        .layers
        .layer_mut(layer_id)
        .and_then(|layer| layer.sprite_mut(sprite_id))
    {
        sprite.image_id = None;
        sprite.emote_render = obj.emote.runtime.as_ref().map(|runtime| {
            runtime.packet(
                obj.emote.width,
                obj.emote.height,
                obj.emote.rep_x,
                obj.emote.rep_y,
                obj.button.alpha_test,
            )
        });
        sprite.fit = SpriteFit::PixelRect;
        sprite.size_mode = SpriteSizeMode::Explicit { width, height };
        sprite.object_anchor = true;
        sprite.visible = obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp) != 0;
        sprite.alpha_test = true;
        sprite.alpha_blend = true;
        sync_sprite_visual_from_object_props(&ctx.ids, obj, sprite);
    }
    obj.backend = ObjectBackend::Rect {
        layer_id,
        sprite_id,
        width,
        height,
    };
}

fn bind_emote_backend(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    obj: &mut ObjectState,
    stage_idx: i64,
) {
    bind_emote_backend_with_layers(ctx, &mut st.rect_layers, obj, stage_idx);
}

fn refresh_emote_sprite(ctx: &mut CommandContext, obj: &mut ObjectState) {
    if let ObjectBackend::Rect {
        layer_id,
        sprite_id,
        width,
        height,
    } = obj.backend
        && obj.object_type == 12
        && let Some(sprite) = ctx
            .layers
            .layer_mut(layer_id)
            .and_then(|layer| layer.sprite_mut(sprite_id))
    {
        sprite.emote_render = obj.emote.runtime.as_ref().map(|runtime| {
            runtime.packet(
                obj.emote.width,
                obj.emote.height,
                obj.emote.rep_x,
                obj.emote.rep_y,
                obj.button.alpha_test,
            )
        });
        sprite.size_mode = SpriteSizeMode::Explicit { width, height };
        sprite.alpha_test = true;
        sprite.alpha_blend = true;
        sync_sprite_visual_from_object_props(&ctx.ids, obj, sprite);
    }
}

fn layer_backed_object_sprite_bindings(backend: &ObjectBackend) -> Vec<(LayerId, SpriteId)> {
    match backend {
        ObjectBackend::Rect {
            layer_id,
            sprite_id,
            ..
        }
        | ObjectBackend::Movie {
            layer_id,
            sprite_id,
            ..
        } => vec![(*layer_id, *sprite_id)],
        ObjectBackend::String {
            layer_id,
            shadow_sprite_id,
            fuchi_sprite_id,
            sprite_id,
            glyphs,
            ..
        } => {
            if glyphs.is_empty() {
                vec![
                    (*layer_id, *shadow_sprite_id),
                    (*layer_id, *fuchi_sprite_id),
                    (*layer_id, *sprite_id),
                ]
            } else {
                let mut bindings = Vec::with_capacity(glyphs.len() * 3);
                bindings.extend(
                    glyphs
                        .iter()
                        .map(|glyph| (*layer_id, glyph.shadow_sprite_id)),
                );
                bindings.extend(
                    glyphs
                        .iter()
                        .map(|glyph| (*layer_id, glyph.fuchi_sprite_id)),
                );
                bindings.extend(glyphs.iter().map(|glyph| (*layer_id, glyph.body_sprite_id)));
                bindings
            }
        }
        ObjectBackend::Number {
            layer_id,
            sprite_ids,
        }
        | ObjectBackend::Weather {
            layer_id,
            sprite_ids,
        } => sprite_ids.iter().map(|sid| (*layer_id, *sid)).collect(),
        ObjectBackend::Gfx | ObjectBackend::None => Vec::new(),
    }
}

fn mutate_layer_backed_object_sprites(
    ctx: &mut CommandContext,
    backend: &ObjectBackend,
    mut apply: impl FnMut(&mut crate::layer::Sprite),
) {
    for (layer_id, sprite_id) in layer_backed_object_sprite_bindings(backend) {
        if let Some(sprite) = ctx
            .layers
            .layer_mut(layer_id)
            .and_then(|layer| layer.sprite_mut(sprite_id))
        {
            apply(sprite);
        }
    }
}

fn clear_failed_gfx_backing(
    ctx: &mut CommandContext,
    stage_idx: i64,
    obj_idx: usize,
    reason: &str,
) {
    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
    if let Err(err) = gfx.object_clear(images, layers, stage_idx, obj_idx as i64) {
        log::error!(
            "failed to clear partial Gfx backing after {reason}: stage={stage_idx} slot={obj_idx}: {err:#}"
        );
    }
}

fn object_clear_backend(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    obj.movie.release_playback(&mut ctx.movie);
    if matches!(obj.backend, ObjectBackend::Gfx) {
        let runtime_slot = obj.runtime_slot_or(obj_idx);
        let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
        let _ = gfx.object_clear(images, layers, stage_idx, runtime_slot as i64);
    }
    match obj.backend {
        ObjectBackend::String {
            layer_id,
            shadow_sprite_id,
            fuchi_sprite_id,
            sprite_id,
            ref glyphs,
            ..
        } => {
            if let Some(layer) = ctx.layers.layer_mut(layer_id) {
                if glyphs.is_empty() {
                    for sid in [shadow_sprite_id, fuchi_sprite_id, sprite_id] {
                        if let Some(spr) = layer.sprite_mut(sid) {
                            spr.visible = false;
                            spr.image_id = None;
                        }
                    }
                } else {
                    for glyph in glyphs {
                        for sid in [
                            glyph.shadow_sprite_id,
                            glyph.fuchi_sprite_id,
                            glyph.body_sprite_id,
                        ] {
                            if let Some(spr) = layer.sprite_mut(sid) {
                                spr.visible = false;
                                spr.image_id = None;
                            }
                        }
                    }
                }
            }
        }
        ObjectBackend::Rect {
            layer_id,
            sprite_id,
            ..
        }
        | ObjectBackend::Movie {
            layer_id,
            sprite_id,
            ..
        } => {
            if let Some(layer) = ctx.layers.layer_mut(layer_id)
                && let Some(spr) = layer.sprite_mut(sprite_id)
            {
                spr.visible = false;
                spr.image_id = None;
                spr.emote_render = None;
            }
        }
        ObjectBackend::Number {
            layer_id,
            ref sprite_ids,
        }
        | ObjectBackend::Weather {
            layer_id,
            ref sprite_ids,
        } => {
            if let Some(layer) = ctx.layers.layer_mut(layer_id) {
                for &sid in sprite_ids {
                    if let Some(spr) = layer.sprite_mut(sid) {
                        spr.visible = false;
                        spr.image_id = None;
                    }
                }
            }
        }
        _ => {}
    }
    obj.backend = ObjectBackend::None;
}

fn object_init_type_params_only_like_cpp(obj: &mut ObjectState) {
    // C_elm_object::init_type(false): reset only type-specific parameters.
    // Rendering/button/GAN/frame-action/children are deliberately preserved.
    obj.backend = ObjectBackend::None;
    obj.file_name = None;
    obj.string_value = None;
    obj.object_type = 0;
    obj.rect_param = Default::default();
    obj.number_value = 0;
    obj.string_param = Default::default();
    obj.number_param = Default::default();
    obj.weather_param = Default::default();
    obj.weather_work = Default::default();
    obj.thumb_save_no = -1;
    obj.movie.reset();
    obj.emote = Default::default();
    obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();
}

fn object_free_type_self_like_cpp(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    // C_elm_object::free_type(false) frees only type-owned runtime resources;
    // all m_op parameters, children, buttons, GAN and frame actions survive.
    if matches!(obj.backend, ObjectBackend::Gfx) {
        if let Err(err) = ctx.gfx.object_release_type_backing(
            &mut ctx.layers,
            stage_idx,
            obj.runtime_slot_or(obj_idx) as i64,
        ) {
            log::error!(
                "failed to release Gfx backing for OBJECT.CHANGE_FILE: stage={} slot={}: {err:#}",
                stage_idx,
                obj_idx
            );
        }
        obj.backend = ObjectBackend::None;
    } else {
        object_clear_backend(ctx, obj, stage_idx, obj_idx);
    }
    obj.weather_work = Default::default();
    obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();
    obj.emote.runtime = None;

    // m_omv_timer and m_op.movie are not reset by free_type(false).  Preserve
    // those values while dropping the old decoder/audio/texture state.
    obj.movie.total_ms = None;
    obj.movie.playing = false;
    obj.movie.last_tick = None;
    obj.movie.detach_playback(None);
    obj.movie.just_finished = false;
    obj.movie.just_looped = false;
    obj.movie.seeked = false;
}

fn rebuild_object_after_change_file(
    ctx: &mut CommandContext,
    stage: &mut ObjectDispatchStage<'_>,
    stage_idx: i64,
    obj_idx: usize,
    obj: &mut ObjectState,
) {
    let runtime_slot = obj.runtime_slot_or(obj_idx);
    let disp = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_disp).unwrap_or(0);
    let x = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_x).unwrap_or(0);
    let y = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_y).unwrap_or(0);
    let patno = obj
        .lookup_int_prop(&ctx.ids, ctx.ids.obj_patno)
        .unwrap_or(0);

    match obj.object_type {
        0 => {
            // restruct_type() dispatches NONE to init_type(false), which also
            // clears the file_path that CHANGE_FILE just assigned.
            object_init_type_params_only_like_cpp(obj);
        }
        1 => {
            let rp = obj.rect_param;
            let width = rp.left.abs_diff(rp.right).clamp(1, 32767) as u32;
            let height = rp.top.abs_diff(rp.bottom).clamp(1, 32767) as u32;
            let packed = rp.color_argb;
            let rgba = (
                ((packed >> 16) & 0xff) as u8,
                ((packed >> 8) & 0xff) as u8,
                (packed & 0xff) as u8,
                ((packed >> 24) & 0xff) as u8,
            );
            let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
            if let Some(sprite_id) = ctx.layers.layer_mut(layer_id).map(|l| l.create_sprite()) {
                let image_id = ctx.images.solid_rgba(rgba);
                if let Some(sprite) = ctx
                    .layers
                    .layer_mut(layer_id)
                    .and_then(|l| l.sprite_mut(sprite_id))
                {
                    sprite.image_id = Some(image_id);
                    sprite.fit = SpriteFit::PixelRect;
                    sprite.size_mode = SpriteSizeMode::Explicit { width, height };
                    sprite.visible = disp != 0;
                    sprite.x = x as i32;
                    sprite.y = y as i32;
                    sync_sprite_visual_from_object_props(&ctx.ids, obj, sprite);
                }
                obj.backend = ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    width,
                    height,
                };
            }
        }
        2 => {
            let file = obj.file_name.clone().unwrap_or_default();
            if file.is_empty() {
                // restruct_pct() treats an empty path as a valid no-album state.
                return;
            }
            let result = {
                let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                gfx.object_change_file(
                    images,
                    layers,
                    stage_idx,
                    runtime_slot as i64,
                    &file,
                    disp,
                    x,
                    y,
                    patno,
                )
            };
            match result {
                Ok(()) => {
                    obj.backend = ObjectBackend::Gfx;
                    if obj.nested_runtime_slot.is_some() {
                        hide_embedded_gfx_backing(
                            ctx,
                            stage.embedded_tree,
                            stage_idx,
                            runtime_slot,
                        );
                    }
                    mark_cgtable_look_from_object_create(
                        &mut ctx.tables,
                        ctx.globals.cg_table_off,
                        &file,
                    );
                }
                Err(err) => {
                    log::error!(
                        "OBJECT.CHANGE_FILE PCT restructure failed: stage={} slot={} file={}: {err:#}",
                        stage_idx,
                        obj_idx,
                        file
                    );
                    clear_failed_gfx_backing(
                        ctx,
                        stage_idx,
                        runtime_slot,
                        "OBJECT.CHANGE_FILE PCT reconstruction failure",
                    );
                    // restruct_pct() clears m_op.file_path on load failure.
                    obj.file_name = None;
                }
            }
        }
        3 => {
            update_string_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
        }
        4 => {
            let file = obj.file_name.clone().unwrap_or_default();
            match ctx.images.load_g00(&file, 0) {
                Ok(_) => {
                    mark_cgtable_look_from_object_create(
                        &mut ctx.tables,
                        ctx.globals.cg_table_off,
                        &file,
                    );
                    let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
                    obj.backend = ObjectBackend::Weather {
                        layer_id,
                        sprite_ids: Vec::new(),
                    };
                    obj.restruct_weather_work(ctx.screen_w as i64, ctx.screen_h as i64);
                }
                Err(err) => {
                    log::error!(
                        "OBJECT.CHANGE_FILE WEATHER restructure failed: stage={} slot={} file={}: {err:#}",
                        stage_idx,
                        obj_idx,
                        file
                    );
                    // restruct_weather() clears m_op.file_path on album failure.
                    obj.file_name = None;
                }
            }
        }
        5 => {
            let file = obj.file_name.clone().unwrap_or_default();
            match ctx.images.load_g00(&file, 0) {
                Ok(_) => {
                    mark_cgtable_look_from_object_create(
                        &mut ctx.tables,
                        ctx.globals.cg_table_off,
                        &file,
                    );
                    let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
                    let mut sprite_ids = Vec::with_capacity(16);
                    if let Some(layer) = ctx.layers.layer_mut(layer_id) {
                        for _ in 0..16 {
                            sprite_ids.push(layer.create_sprite());
                        }
                    }
                    obj.backend = ObjectBackend::Number {
                        layer_id,
                        sprite_ids,
                    };
                    update_number_backend(ctx, obj);
                }
                Err(err) => {
                    log::error!(
                        "OBJECT.CHANGE_FILE NUMBER restructure failed: stage={} slot={} file={}: {err:#}",
                        stage_idx,
                        obj_idx,
                        file
                    );
                    // restruct_number() clears m_op.file_path on album failure.
                    obj.file_name = None;
                }
            }
        }
        6 => {
            let file = obj.file_name.clone().unwrap_or_default();
            if let Err(err) =
                load_mesh_asset(&ctx.project_dir, ctx.images.current_append_dir(), &file)
            {
                log::error!(
                    "OBJECT.CHANGE_FILE MESH restructure failed: stage={} slot={} file={}: {err:#}",
                    stage_idx,
                    obj_idx,
                    file
                );
                // restruct_mesh() clears m_op.file_path on either lookup/load failure.
                obj.file_name = None;
                return;
            }
            if let Err(err) = ctx.gfx.object_change_mesh_file(
                &mut ctx.layers,
                stage_idx,
                runtime_slot as i64,
                &file,
                disp,
                x,
                y,
                patno,
            ) {
                log::error!(
                    "OBJECT.CHANGE_FILE MESH backend rebuild failed: stage={} slot={} file={}: {err:#}",
                    stage_idx,
                    obj_idx,
                    file
                );
                clear_failed_gfx_backing(
                    ctx,
                    stage_idx,
                    runtime_slot,
                    "OBJECT.CHANGE_FILE MESH reconstruction failure",
                );
                obj.file_name = None;
                return;
            }
            sync_special_gfx_sprite_for_object(ctx, stage_idx, runtime_slot, obj);
            obj.backend = ObjectBackend::Gfx;
        }
        7 => {
            let file = obj.file_name.clone().unwrap_or_default();
            let result = ctx.gfx.object_change_file(
                &mut ctx.images,
                &mut ctx.layers,
                stage_idx,
                runtime_slot as i64,
                &file,
                disp,
                x,
                y,
                patno,
            );
            match result {
                Ok(()) => {
                    mark_cgtable_look_from_object_create(
                        &mut ctx.tables,
                        ctx.globals.cg_table_off,
                        &file,
                    );
                    if obj.nested_runtime_slot.is_some() {
                        hide_embedded_gfx_backing(
                            ctx,
                            stage.embedded_tree,
                            stage_idx,
                            runtime_slot,
                        );
                    }
                    sync_special_gfx_sprite_for_object(ctx, stage_idx, runtime_slot, obj);
                    obj.backend = ObjectBackend::Gfx;
                }
                Err(err) => {
                    // restruct_billboard() reports failure but intentionally keeps
                    // m_op.file_path, unlike PCT/NUMBER/WEATHER/MESH.
                    log::error!(
                        "OBJECT.CHANGE_FILE BILLBOARD restructure failed: stage={} slot={} file={}: {err:#}",
                        stage_idx,
                        obj_idx,
                        file
                    );
                    clear_failed_gfx_backing(
                        ctx,
                        stage_idx,
                        runtime_slot,
                        "OBJECT.CHANGE_FILE BILLBOARD reconstruction failure",
                    );
                }
            }
        }
        8 => {
            if let Some(image_id) = load_thumb_image_id(ctx, obj.thumb_save_no) {
                bind_capture_backend(ctx, obj, stage_idx, image_id);
            } else {
                log::error!(
                    "OBJECT.CHANGE_FILE SAVE_THUMB restructure failed: stage={} slot={} save_no={}",
                    stage_idx,
                    obj_idx,
                    obj.thumb_save_no
                );
            }
        }
        9 => {
            let file = obj.file_name.clone().unwrap_or_default();
            if resolve_object_movie_path(&ctx.project_dir, &ctx.globals.append_dir, &file).is_none()
            {
                log::error!(
                    "OBJECT.CHANGE_FILE MOVIE file missing: stage={} slot={} file={}",
                    stage_idx,
                    obj_idx,
                    file
                );
                // restruct_movie() calls init_type(true) on failure. The old
                // resources have already been released above, so reset only the
                // type-specific parameter block here.
                object_init_type_params_only_like_cpp(obj);
                return;
            }

            // free_type(false) does not reset m_omv_timer or movie flags. A new
            // player is prepared for the replacement file at the existing timer.
            let (total_ms, width, height) = object_movie_info(ctx, &file);
            obj.movie.total_ms = total_ms;
            obj.movie.width = width;
            obj.movie.height = height;
            obj.movie.playing = !obj.movie.pause_flag;
            obj.movie.last_tick = Some(crate::platform_time::Instant::now());
            obj.movie.last_frame_idx = None;
            obj.movie.audio_started_once = false;
            obj.movie.seeked = obj.movie.timer_ms != 0;
            // The Movie backend is lazily created by sync_movie_object_recursive,
            // matching the existing Rust movie rendering architecture.
        }
        10 => {
            // CAPTURE is intentionally absent from C_elm_object::restruct_type().
            // CHANGE_FILE therefore frees its capture album and leaves no backend.
        }
        11 => {
            if let Some(image_id) = load_thumb_image_id(ctx, obj.thumb_save_no) {
                bind_capture_backend(ctx, obj, stage_idx, image_id);
            } else {
                log::error!(
                    "OBJECT.CHANGE_FILE THUMB restructure failed: stage={} slot={} thumb_no={}",
                    stage_idx,
                    obj_idx,
                    obj.thumb_save_no
                );
            }
        }
        12 => {
            // C_elm_object::change_file performs free_type(false), updates
            // m_op.file_path, then restruct_type(); the Emote branch creates a
            // fresh player and render target while preserving all object/base,
            // button, CHILD, GAN and frame-action parameters.
            obj.emote.file_name = obj.file_name.clone();
            let file = obj.file_name.clone().unwrap_or_default();
            match load_siglus_emote_runtime(ctx, &file) {
                Ok(runtime) => {
                    obj.emote.runtime = Some(runtime);
                }
                Err(err) => {
                    obj.emote.runtime = None;
                    log::error!(
                        "OBJECT.CHANGE_FILE EMOTE restructure failed: stage={} slot={} file={}: {err:#}",
                        stage_idx,
                        obj_idx,
                        file
                    );
                }
            }
            // Original restruct_emote allocates the destination texture/depth
            // resources after CreatePlayer. Keep a fresh Rect backend identity
            // even when player creation failed; the packet stays absent until a
            // valid player exists.
            bind_emote_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
        }
        other => {
            log::error!(
                "OBJECT.CHANGE_FILE unsupported object type {} at stage={} slot={}",
                other,
                stage_idx,
                obj_idx
            );
        }
    }
}

fn bind_capture_backend(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    img_id: ImageHandle,
) {
    let Some(img) = ctx.images.get(&img_id) else {
        return;
    };
    let Some(layer_id) = ctx.gfx.ensure_stage_layer_id(&mut ctx.layers, stage_idx) else {
        return;
    };
    let Some(layer) = ctx.layers.layer_mut(layer_id) else {
        return;
    };
    let sprite_id = layer.create_sprite();
    if let Some(spr) = layer.sprite_mut(sprite_id) {
        // The backing LayerManager sprite is storage only.  Original Siglus
        // renders the C_elm_object tree, so visibility/position must come from
        // ObjectState during render list construction.  Keep this hidden to
        // prevent the storage sprite from leaking at its local (0,0) position.
        spr.visible = false;
        spr.image_id = Some(img_id);
        spr.fit = SpriteFit::PixelRect;
        spr.size_mode = SpriteSizeMode::Intrinsic;
        spr.object_anchor = false;
        spr.texture_center_x = 0.0;
        spr.texture_center_y = 0.0;
        if ctx.ids.obj_x != 0 {
            spr.x = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_x).unwrap_or(0) as i32;
        }
        if ctx.ids.obj_y != 0 {
            spr.y = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_y).unwrap_or(0) as i32;
        }
        if ctx.ids.obj_alpha != 0 {
            spr.alpha = obj
                .lookup_int_prop(&ctx.ids, ctx.ids.obj_alpha)
                .unwrap_or(255)
                .clamp(0, 255) as u8;
        }
        if ctx.ids.obj_order != 0 {
            spr.order = obj
                .lookup_int_prop(&ctx.ids, ctx.ids.obj_order)
                .unwrap_or(0) as i32;
        }
    }
    obj.backend = ObjectBackend::Rect {
        layer_id,
        sprite_id,
        width: img.width,
        height: img.height,
    };
}

pub(crate) fn resolve_capture_file_path(
    project_dir: &Path,
    append_dir: &str,
    raw: &str,
) -> Option<PathBuf> {
    let raw_path = Path::new(raw);
    let mut candidates = Vec::new();
    if raw_path.is_absolute() {
        candidates.push(raw_path.to_path_buf());
    } else {
        candidates.push(project_dir.join(raw_path));
        candidates.push(project_dir.join("savedata").join(raw_path));
        candidates.push(project_dir.join("save").join(raw_path));
        candidates.push(project_dir.join("dat").join(raw_path));
        if !append_dir.is_empty() {
            let append = Path::new(append_dir);
            if append.is_absolute() {
                candidates.push(append.join(raw_path));
            } else {
                candidates.push(project_dir.join(append).join(raw_path));
            }
        }
    }
    let mut expanded = Vec::new();
    for base in candidates {
        expanded.push(base.clone());
        if base.extension().is_none() {
            expanded.push(base.with_extension("png"));
            expanded.push(base.with_extension("bmp"));
            expanded.push(base.with_extension("jpg"));
            expanded.push(base.with_extension("jpeg"));
        }
    }
    expanded
        .into_iter()
        .find_map(|p| crate::resource::resolve_game_file(&p).ok().flatten())
}

const TNM_SCALE_UNIT: i64 = 1000;
const TNM_SCREEN_RATE: i64 = 1;
const TNM_BTN_STATE_NORMAL: i64 = 0;
const TNM_BTN_STATE_HIT: i64 = 1;
const TNM_BTN_STATE_PUSH: i64 = 2;
const TNM_BTN_STATE_SELECT: i64 = 3;
const TNM_BTN_STATE_DISABLE: i64 = 4;

fn split_pos_named(args: &[Value]) -> (Vec<&Value>, Vec<(i32, &Value)>) {
    let mut pos = Vec::new();
    let mut named = Vec::new();
    for a in args {
        if let Value::NamedArg { id, value } = a {
            named.push((*id, value.as_ref()));
        } else {
            pos.push(a);
        }
    }
    (pos, named)
}

fn overload_at_least(
    al_id: Option<i64>,
    positional_len: usize,
    level: i64,
    required_args: usize,
) -> bool {
    al_id.unwrap_or(-1) >= level || positional_len >= required_args
}

fn positional_ref_i64(pos: &[&Value], index: usize, default: i64) -> i64 {
    pos.get(index).and_then(|v| v.as_i64()).unwrap_or(default)
}

fn parse_thumb_object_create_params(
    al_id: Option<i64>,
    pos: &[&Value],
) -> (i64, Option<(i64, i64)>) {
    let argc = pos.len();
    let disp = if overload_at_least(al_id, argc, 1, 2) {
        positional_ref_i64(pos, 1, 0)
    } else {
        0
    };
    let pos_xy = if overload_at_least(al_id, argc, 2, 4) {
        Some((positional_ref_i64(pos, 2, 0), positional_ref_i64(pos, 3, 0)))
    } else {
        None
    };
    (disp, pos_xy)
}

fn script_i64(args: &[Value], index: usize, default: i64) -> i64 {
    args.get(index).and_then(as_i64).unwrap_or(default)
}

fn object_event_list_default(ids: &crate::runtime::constants::RuntimeConstants, op: i32) -> i32 {
    if (ids.obj_tr_rep != 0 && op == ids.obj_tr_rep)
        || (ids.obj_tr_rep_eve != 0 && op == ids.obj_tr_rep_eve)
    {
        255
    } else {
        0
    }
}

fn resolve_object_movie_path(
    project_dir: &Path,
    append_dir: &str,
    file_name: &str,
) -> Option<PathBuf> {
    // Original C_elm_object_movie resolves OBJECT.CREATE_MOVIE* through
    // tnm_find_omv, while the global MOV element uses tnm_find_mov. Keep
    // WMV/MPG/AVI on the global MOV path and OBJECT movies OMV-only.
    crate::resource::find_omv_path_with_append_dir(project_dir, append_dir, file_name).ok()
}

fn resolve_filter_path(project_dir: &Path, raw: &str) -> Option<PathBuf> {
    let norm = raw.replace('\\', "/");
    let mut candidates: Vec<PathBuf> = Vec::new();

    if !norm.contains('.') {
        for ext in ["png", "bmp", "jpg", "jpeg", "g00"] {
            candidates.push(project_dir.join(format!("{}.{}", norm, ext)));
            candidates.push(project_dir.join("dat").join(format!("{}.{}", norm, ext)));
        }
    }
    candidates.push(project_dir.join(&norm));
    candidates.push(project_dir.join("dat").join(&norm));

    for c in candidates {
        if let Some(path) = crate::resource::resolve_game_file(&c).ok().flatten() {
            return Some(path);
        }
    }
    None
}

fn object_movie_info(ctx: &mut CommandContext, file: &str) -> (Option<u64>, u32, u32) {
    match ctx.movie.prepare_omv(file) {
        Ok(info) => (
            info.duration_ms(),
            info.width.unwrap_or(0),
            info.height.unwrap_or(0),
        ),
        Err(_) => (None, 0, 0),
    }
}

fn digits_most_significant(mut n: u64) -> Vec<i64> {
    if n == 0 {
        return vec![0];
    }
    let mut d = Vec::new();
    while n > 0 {
        d.push((n % 10) as i64);
        n /= 10;
    }
    d.reverse();
    d
}

fn sample_image_component(
    ctx: &CommandContext,
    image_id: &ImageHandle,
    x: i64,
    y: i64,
    channel: usize,
) -> i64 {
    if channel >= 4 {
        return 0;
    }
    let Some(img) = ctx.images.get(image_id) else {
        return 0;
    };
    let xi = x.saturating_add(i64::from(img.center_x));
    let yi = y.saturating_add(i64::from(img.center_y));
    if !(0..i64::from(img.width)).contains(&xi) || !(0..i64::from(img.height)).contains(&yi) {
        return 0;
    }
    let idx = (yi as usize * img.width as usize + xi as usize) * 4 + channel;
    img.rgba.get(idx).copied().unwrap_or(0) as i64
}

fn sample_sprite_component(
    ctx: &CommandContext,
    layer_id: LayerId,
    sprite_id: SpriteId,
    x: i64,
    y: i64,
    channel: usize,
) -> i64 {
    let Some(image_id) = ctx
        .layers
        .layer(layer_id)
        .and_then(|layer| layer.sprite(sprite_id))
        .and_then(|spr| spr.image_id.as_ref())
    else {
        return 0;
    };
    sample_image_component(ctx, image_id, x, y, channel)
}

fn bound_object_album(
    ctx: &CommandContext,
    obj: &ObjectState,
    stage: i64,
    slot: usize,
) -> Option<ImageHandle> {
    if !matches!(obj.backend, ObjectBackend::Gfx) {
        return None;
    }
    let (layer, sprite) = ctx.gfx.object_sprite_binding(stage, slot as i64)?;
    ctx.layers.layer(layer)?.sprite(sprite)?.image_id.clone()
}

fn sample_object_pixel_component(
    ctx: &mut CommandContext,
    obj: &ObjectState,
    stage_idx: i64,
    obj_idx: usize,
    x: i64,
    y: i64,
    cut_no: i64,
    channel: usize,
) -> i64 {
    if cut_no < 0 {
        return 0;
    }

    match (&obj.backend, obj.object_type, cut_no) {
        (
            ObjectBackend::Movie {
                image_id: Some(id), ..
            },
            9,
            0,
        ) => {
            return sample_image_component(ctx, id, x, y, channel);
        }
        (
            ObjectBackend::Rect {
                layer_id,
                sprite_id,
                ..
            },
            8 | 10 | 11,
            0,
        ) => {
            return sample_sprite_component(ctx, *layer_id, *sprite_id, x, y, channel);
        }
        _ => {}
    }

    if !matches!(obj.object_type, 2 | 5) {
        return 0;
    }

    if let Some(album) = bound_object_album(ctx, obj, stage_idx, obj_idx) {
        return album
            .album_cut(cut_no as usize)
            .map_or(0, |id| sample_image_component(ctx, &id, x, y, channel));
    }
    let file = obj.file_name.as_deref().map(str::to_string).or_else(|| {
        ctx.gfx
            .object_peek_file(stage_idx, obj.runtime_slot_or(obj_idx) as i64)
    });
    let Some(file) = file else {
        return 0;
    };

    let Ok(cut) = u32::try_from(cut_no) else {
        return 0;
    };
    let Ok(id) = ctx.images.load_g00(&file, cut) else {
        return 0;
    };
    sample_image_component(ctx, &id, x, y, channel)
}

fn update_number_backend(ctx: &mut CommandContext, obj: &mut ObjectState) {
    let (layer_id, sprite_ids) = match &obj.backend {
        ObjectBackend::Number {
            layer_id,
            sprite_ids,
        } => (*layer_id, sprite_ids.as_slice()),
        _ => return,
    };

    let Some(file) = obj.file_name.as_deref() else {
        if let Some(layer) = ctx.layers.layer_mut(layer_id) {
            for &sid in sprite_ids {
                if let Some(spr) = layer.sprite_mut(sid) {
                    spr.visible = false;
                    spr.image_id = None;
                }
            }
        }
        return;
    };

    let disp = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_disp).unwrap_or(0) != 0;
    let base_x = if ctx.ids.obj_x != 0 {
        obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_x).unwrap_or(0) as i32
    } else {
        0
    };
    let base_y = if ctx.ids.obj_y != 0 {
        obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_y).unwrap_or(0) as i32
    } else {
        0
    };
    let base_pat = if ctx.ids.obj_patno != 0 {
        obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_patno)
            .unwrap_or(0)
    } else {
        0
    };

    let keta_max = obj.number_param.keta_max.clamp(0, 16) as usize;
    let disp_zero = obj.number_param.disp_zero != 0;
    let disp_sign_cfg = obj.number_param.disp_sign != 0;
    let tumeru_sign = obj.number_param.tumeru_sign != 0 && !disp_zero;
    let space_mod = obj.number_param.space_mod;
    let space = obj.number_param.space;

    let n = obj.number_value;
    let sign = if n == 0 {
        0
    } else if n > 0 {
        1
    } else {
        -1
    };
    let disp_sign = disp_sign_cfg || sign == -1;

    let digits = digits_most_significant(n.unsigned_abs());
    let keta = digits.len();

    let mut pat_no = [0i64; 16];
    let mut spr_disp = [false; 16];

    if disp_zero {
        for i in 0..keta_max {
            spr_disp[i] = true;
            pat_no[i] = 0;
        }
    }

    let mut num_pos = keta_max.saturating_sub(keta);
    let mut sign_pos: Option<usize> = None;

    if disp_sign {
        let sp = if tumeru_sign {
            num_pos.saturating_sub(1)
        } else {
            0
        };
        sign_pos = Some(sp);
        num_pos = num_pos.max(sp + 1);
    }

    for (i, d) in digits.iter().enumerate() {
        let idx = num_pos + i;
        if idx < 16 {
            pat_no[idx] = *d;
            spr_disp[idx] = true;
        }
    }

    if let Some(sp) = sign_pos {
        let p = match sign {
            0 => 12,
            1 => 11,
            -1 => 10,
            _ => 0,
        };
        if sp < 16 {
            pat_no[sp] = p;
            spr_disp[sp] = true;
        }
    }

    for i in 0..16 {
        pat_no[i] = pat_no[i].saturating_add(base_pat);
    }

    // Width used for spacing when space_mod==0.
    let default_w = ctx
        .images
        .load_g00(file, base_pat.max(0) as u32)
        .ok()
        .as_ref()
        .and_then(|id| ctx.images.get(id).map(|img| img.width as i32));

    let mut offset: i32 = 0;
    obj.runtime.number_sprite_offsets.clear();

    if let Some(layer) = ctx.layers.layer_mut(layer_id) {
        for (i, &sid) in sprite_ids.iter().enumerate().take(16) {
            obj.runtime
                .number_sprite_offsets
                .push(spr_disp[i].then_some(offset));
            let frame = pat_no[i].max(0) as u32;
            let img_id = ctx.images.load_g00(file, frame).ok();

            let w = img_id
                .as_ref()
                .and_then(|id| ctx.images.get(id).map(|img| img.width as i32))
                .or(default_w)
                .unwrap_or(0);

            if let Some(spr) = layer.sprite_mut(sid) {
                spr.fit = SpriteFit::PixelRect;
                spr.size_mode = SpriteSizeMode::Intrinsic;
                spr.order = i as i32;
                spr.x = base_x.saturating_add(offset);
                spr.y = base_y;
                spr.visible = disp && spr_disp[i] && img_id.is_some();
                spr.image_id = img_id;
            }

            offset = offset.saturating_add(space as i32);
            if space_mod == 0 {
                offset = offset.saturating_add(w);
            }
        }
    }
}

fn parse_object_string_integer(chars: &[char], start: usize) -> Option<(i64, usize)> {
    let mut i = start;
    let mut sign = 1i64;
    if chars.get(i) == Some(&'-') {
        sign = -1;
        i += 1;
    } else if chars.get(i) == Some(&'+') {
        i += 1;
    }
    let begin = i;
    let mut value = 0i64;
    while let Some(ch) = chars.get(i) {
        let Some(digit) = ch.to_digit(10) else {
            break;
        };
        value = value.saturating_mul(10).saturating_add(digit as i64);
        i += 1;
    }
    (i > begin).then_some((value.saturating_mul(sign), i))
}

/// Rebuild C_elm_object::m_moji_list rather than flattening OBJECT.STRING to
/// one baked texture.  This preserves inline #C/#S/#X/#Y/#RX/#RY commands,
/// negative spacing, per-glyph colours and the original wrap unit counter.
fn object_string_glyph_layout(
    ctx: &CommandContext,
    obj: &ObjectState,
    src: &str,
    vertical: bool,
) -> (Vec<crate::text_render::PositionedTextGlyph>, u32, u32) {
    let chars: Vec<char> = ctx
        .font_cache
        .layout_profile()
        .chars(src)
        .into_iter()
        .map(|c| c.ch)
        .collect();
    let mut i = 0usize;
    let mut glyphs = Vec::new();
    let mut cur_x = 0i64;
    let mut cur_y = 0i64;
    let mut units_on_line = 0i64;
    let wrap_units = obj.string_param.moji_cnt.max(0).saturating_mul(2);
    let mut color_no = obj.string_param.moji_color;
    let mut size = obj.string_param.moji_size.max(1);
    let space_x = obj.string_param.moji_space_x;
    let space_y = obj.string_param.moji_space_y;
    let base_style = object_string_text_style(ctx, obj);

    let mut min_x = 0i64;
    let mut min_y = 0i64;
    let mut max_x = 1i64;
    let mut max_y = 1i64;

    while i < chars.len() {
        let mut ch = chars[i];
        if ch == '#' {
            if chars.get(i + 1) == Some(&'#') {
                ch = '#';
                i += 2;
            } else if chars.get(i + 1) == Some(&'D') {
                i += 2;
                units_on_line = 0;
                if vertical {
                    cur_x = cur_x.saturating_sub(size.saturating_add(space_y));
                    cur_y = 0;
                } else {
                    cur_x = 0;
                    cur_y = cur_y.saturating_add(size.saturating_add(space_y));
                }
                continue;
            } else if let Some((number, mut next)) = parse_object_string_integer(&chars, i + 1) {
                let command = if chars.get(next) == Some(&'R')
                    && matches!(chars.get(next + 1).copied(), Some('X' | 'Y'))
                {
                    let axis = chars[next + 1];
                    next += 2;
                    Some((true, axis))
                } else if matches!(chars.get(next).copied(), Some('C' | 'S' | 'X' | 'Y')) {
                    let axis = chars[next];
                    next += 1;
                    Some((false, axis))
                } else {
                    None
                };
                if let Some((relative, command)) = command {
                    match command {
                        'C' => color_no = number,
                        'S' => size = number.max(1),
                        'X' if relative => cur_x = cur_x.saturating_add(number),
                        'Y' if relative => cur_y = cur_y.saturating_add(number),
                        'X' => cur_x = number,
                        'Y' => cur_y = number,
                        _ => {}
                    }
                    i = next;
                    continue;
                }
                i += 1;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }

        let glyph_units = if ctx.font_cache.layout_profile().uses_font_metrics(ch) {
            (ctx.font_cache.display_cell_width(ch, size) * 2 + size - 1) / size
        } else {
            ctx.font_cache.layout_profile().columns(ch)
        };
        let half = glyph_units == 1;
        if wrap_units > 0 && units_on_line > 0 && units_on_line + glyph_units > wrap_units {
            units_on_line = 0;
            if vertical {
                cur_x = cur_x.saturating_sub(size.saturating_add(space_y));
                cur_y = 0;
            } else {
                cur_x = 0;
                cur_y = cur_y.saturating_add(size.saturating_add(space_y));
            }
        }

        let mut style = base_style;
        style.color = table_color_or_default(&ctx.tables, color_no, base_style.color);
        glyphs.push(crate::text_render::PositionedTextGlyph {
            ch,
            x: cur_x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            y: cur_y.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            size: size as f32,
            vertical,
            style,
        });

        min_x = min_x.min(cur_x);
        min_y = min_y.min(cur_y);
        max_x = max_x.max(cur_x.saturating_add(size));
        max_y = max_y.max(cur_y.saturating_add(size));
        units_on_line = units_on_line.saturating_add(glyph_units);
        if vertical {
            let advance = if ctx.font_cache.layout_profile().uses_font_metrics(ch) {
                ctx.font_cache.display_cell_width(ch, size) + space_x
            } else if glyph_units == 0 {
                0
            } else if half {
                (size + 1) / 2 + space_x
            } else {
                size + space_x
            };
            cur_y = cur_y.saturating_add(advance);
        } else {
            let advance = if ctx.font_cache.layout_profile().uses_font_metrics(ch) {
                ctx.font_cache.display_cell_width(ch, size) + space_x
            } else if glyph_units == 0 {
                0
            } else if half {
                (size + 1) / 2 + space_x
            } else {
                size + space_x
            };
            cur_x = cur_x.saturating_add(advance);
        }
    }

    let width = max_x.saturating_sub(min_x).max(1).min(u32::MAX as i64) as u32;
    let height = max_y.saturating_sub(min_y).max(1).min(u32::MAX as i64) as u32;
    (glyphs, width, height)
}

fn table_color_or_default(
    tables: &crate::runtime::tables::AssetTables,
    color_no: i64,
    fallback: (u8, u8, u8),
) -> (u8, u8, u8) {
    if color_no < 0 {
        return fallback;
    }
    tables
        .color_table
        .get(color_no as usize)
        .copied()
        .unwrap_or(fallback)
}

fn object_string_text_style(
    ctx: &CommandContext,
    obj: &ObjectState,
) -> crate::text_render::TextStyle {
    let shadow_mode =
        crate::text_render::normalize_font_shadow_mode(if obj.string_param.shadow_mode == -1 {
            ctx.effective_font_shadow_mode()
        } else {
            obj.string_param.shadow_mode
        });
    let (shadow, fuchi) = crate::text_render::font_shadow_mode_flags(shadow_mode);
    crate::text_render::TextStyle {
        color: table_color_or_default(&ctx.tables, obj.string_param.moji_color, (255, 255, 255)),
        shadow_color: table_color_or_default(&ctx.tables, obj.string_param.shadow_color, (0, 0, 0)),
        fuchi_color: table_color_or_default(&ctx.tables, obj.string_param.fuchi_color, (0, 0, 0)),
        shadow_mode,
        shadow,
        fuchi,
        bold: ctx.effective_font_bold(),
    }
}

fn cpp_default_string_param(ctx: &CommandContext) -> crate::runtime::globals::ObjectStringParam {
    let mut p = crate::runtime::globals::ObjectStringParam {
        moji_color: ctx.tables.mwnd_render.moji_color,
        shadow_color: ctx.tables.mwnd_render.shadow_color,
        fuchi_color: ctx.tables.mwnd_render.fuchi_color,
        shadow_mode: -1,
        ..Default::default()
    };
    // C_elm_object::init_string_param() initializes these from Gp_ini->mwnd,
    // not from hard-coded object defaults.

    p
}

fn sync_sprite_visual_from_object_props(
    ids: &crate::runtime::constants::RuntimeConstants,
    obj: &ObjectState,
    spr: &mut crate::layer::Sprite,
) {
    if ids.obj_tr != 0 {
        spr.tr = obj.get_int_prop(ids, ids.obj_tr).clamp(0, 255) as u8;
    }
    if ids.obj_mono != 0 {
        spr.mono = obj.get_int_prop(ids, ids.obj_mono).clamp(0, 255) as u8;
    }
    if ids.obj_reverse != 0 {
        spr.reverse = obj.get_int_prop(ids, ids.obj_reverse).clamp(0, 255) as u8;
    }
    if ids.obj_bright != 0 {
        spr.bright = obj.get_int_prop(ids, ids.obj_bright).clamp(0, 255) as u8;
    }
    if ids.obj_dark != 0 {
        spr.dark = obj.get_int_prop(ids, ids.obj_dark).clamp(0, 255) as u8;
    }
    if ids.obj_color_rate != 0 {
        spr.color_rate = obj.get_int_prop(ids, ids.obj_color_rate).clamp(0, 255) as u8;
    }
    if ids.obj_color_add_r != 0 {
        spr.color_add_r = obj.get_int_prop(ids, ids.obj_color_add_r).clamp(0, 255) as u8;
    }
    if ids.obj_color_add_g != 0 {
        spr.color_add_g = obj.get_int_prop(ids, ids.obj_color_add_g).clamp(0, 255) as u8;
    }
    if ids.obj_color_add_b != 0 {
        spr.color_add_b = obj.get_int_prop(ids, ids.obj_color_add_b).clamp(0, 255) as u8;
    }
    if ids.obj_color_r != 0 {
        spr.color_r = obj.get_int_prop(ids, ids.obj_color_r).clamp(0, 255) as u8;
    }
    if ids.obj_color_g != 0 {
        spr.color_g = obj.get_int_prop(ids, ids.obj_color_g).clamp(0, 255) as u8;
    }
    if ids.obj_color_b != 0 {
        spr.color_b = obj.get_int_prop(ids, ids.obj_color_b).clamp(0, 255) as u8;
    }
    if ids.obj_blend != 0 {
        spr.blend = crate::layer::SpriteBlend::from_i64(obj.get_int_prop(ids, ids.obj_blend));
    }
    if ids.obj_light_no != 0 {
        spr.light_no = obj.get_int_prop(ids, ids.obj_light_no) as i32;
    }
    if ids.obj_fog_use != 0 {
        spr.fog_use = obj.get_int_prop(ids, ids.obj_fog_use) != 0;
    }
    spr.dst_clip = object_dst_clip_from_props(ids, obj);
    spr.src_clip = object_src_clip_from_props(ids, obj);
}

fn duplicate_sprite_to_layer(
    ctx: &mut CommandContext,
    src_layer_id: LayerId,
    src_sprite_id: SpriteId,
    dst_layer_id: LayerId,
) -> Option<SpriteId> {
    let src_sprite = ctx
        .layers
        .layer(src_layer_id)
        .and_then(|layer| layer.sprite(src_sprite_id))
        .cloned()?;
    let dst_sprite_id = {
        let dst_layer = ctx.layers.layer_mut(dst_layer_id)?;
        let sid = dst_layer.create_sprite();
        if let Some(dst_sprite) = dst_layer.sprite_mut(sid) {
            *dst_sprite = src_sprite;
        }
        sid
    };
    Some(dst_sprite_id)
}

fn duplicate_object_backend_for_copy_with_layers(
    ctx: &mut CommandContext,
    rect_layers: &mut HashMap<i64, LayerId>,
    stage_idx: i64,
    backend: &ObjectBackend,
) -> ObjectBackend {
    match backend {
        ObjectBackend::Rect {
            layer_id,
            sprite_id,
            width,
            height,
        } => {
            let dst_layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
            duplicate_sprite_to_layer(ctx, *layer_id, *sprite_id, dst_layer_id)
                .map(|sid| ObjectBackend::Rect {
                    layer_id: dst_layer_id,
                    sprite_id: sid,
                    width: *width,
                    height: *height,
                })
                .unwrap_or(ObjectBackend::None)
        }
        ObjectBackend::String {
            layer_id,
            shadow_sprite_id,
            fuchi_sprite_id,
            sprite_id,
            shadow_image_id,
            fuchi_image_id,
            image_id,
            glyphs,
            mwnd_layer_reps,
            width,
            height,
        } => {
            let dst_layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
            if glyphs.is_empty() {
                let shadow =
                    duplicate_sprite_to_layer(ctx, *layer_id, *shadow_sprite_id, dst_layer_id);
                let fuchi =
                    duplicate_sprite_to_layer(ctx, *layer_id, *fuchi_sprite_id, dst_layer_id);
                let body = duplicate_sprite_to_layer(ctx, *layer_id, *sprite_id, dst_layer_id);
                match (shadow, fuchi, body) {
                    (Some(shadow_sprite_id), Some(fuchi_sprite_id), Some(sprite_id)) => {
                        ObjectBackend::String {
                            layer_id: dst_layer_id,
                            shadow_sprite_id,
                            fuchi_sprite_id,
                            sprite_id,
                            shadow_image_id: shadow_image_id.clone(),
                            fuchi_image_id: fuchi_image_id.clone(),
                            image_id: image_id.clone(),
                            glyphs: Vec::new(),
                            mwnd_layer_reps: *mwnd_layer_reps,
                            width: *width,
                            height: *height,
                        }
                    }
                    _ => ObjectBackend::None,
                }
            } else {
                let mut copied = Vec::with_capacity(glyphs.len());
                for glyph in glyphs {
                    let shadow = duplicate_sprite_to_layer(
                        ctx,
                        *layer_id,
                        glyph.shadow_sprite_id,
                        dst_layer_id,
                    );
                    let fuchi = duplicate_sprite_to_layer(
                        ctx,
                        *layer_id,
                        glyph.fuchi_sprite_id,
                        dst_layer_id,
                    );
                    let body = duplicate_sprite_to_layer(
                        ctx,
                        *layer_id,
                        glyph.body_sprite_id,
                        dst_layer_id,
                    );
                    let (Some(shadow_sprite_id), Some(fuchi_sprite_id), Some(body_sprite_id)) =
                        (shadow, fuchi, body)
                    else {
                        return ObjectBackend::None;
                    };
                    copied.push(crate::runtime::globals::StringGlyphBackend {
                        glyph_index: glyph.glyph_index,
                        shadow_local_x: glyph.shadow_local_x,
                        shadow_local_y: glyph.shadow_local_y,
                        fuchi_local_x: glyph.fuchi_local_x,
                        fuchi_local_y: glyph.fuchi_local_y,
                        body_local_x: glyph.body_local_x,
                        body_local_y: glyph.body_local_y,
                        shadow_sprite_id,
                        fuchi_sprite_id,
                        body_sprite_id,
                        shadow_image_id: glyph.shadow_image_id.clone(),
                        fuchi_image_id: glyph.fuchi_image_id.clone(),
                        body_image_id: glyph.body_image_id.clone(),
                    });
                }
                let first = copied.first().expect("non-empty glyph copy");
                ObjectBackend::String {
                    layer_id: dst_layer_id,
                    shadow_sprite_id: first.shadow_sprite_id,
                    fuchi_sprite_id: first.fuchi_sprite_id,
                    sprite_id: first.body_sprite_id,
                    shadow_image_id: first.shadow_image_id.clone(),
                    fuchi_image_id: first.fuchi_image_id.clone(),
                    image_id: first.body_image_id.clone(),
                    glyphs: copied,
                    mwnd_layer_reps: *mwnd_layer_reps,
                    width: *width,
                    height: *height,
                }
            }
        }
        ObjectBackend::Movie {
            layer_id,
            sprite_id,
            image_id,
            width,
            height,
        } => {
            let dst_layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
            duplicate_sprite_to_layer(ctx, *layer_id, *sprite_id, dst_layer_id)
                .map(|sid| ObjectBackend::Movie {
                    layer_id: dst_layer_id,
                    sprite_id: sid,
                    image_id: image_id.clone(),
                    width: *width,
                    height: *height,
                })
                .unwrap_or(ObjectBackend::None)
        }
        ObjectBackend::Number {
            layer_id,
            sprite_ids,
        } => {
            let dst_layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
            let mut copied = Vec::with_capacity(sprite_ids.len());
            for sid in sprite_ids {
                if let Some(new_sid) = duplicate_sprite_to_layer(ctx, *layer_id, *sid, dst_layer_id)
                {
                    copied.push(new_sid);
                }
            }
            ObjectBackend::Number {
                layer_id: dst_layer_id,
                sprite_ids: copied,
            }
        }
        ObjectBackend::Weather {
            layer_id,
            sprite_ids,
        } => {
            let dst_layer_id = ensure_rect_layer_in_map(ctx, rect_layers, stage_idx);
            let mut copied = Vec::with_capacity(sprite_ids.len());
            for sid in sprite_ids {
                if let Some(new_sid) = duplicate_sprite_to_layer(ctx, *layer_id, *sid, dst_layer_id)
                {
                    copied.push(new_sid);
                }
            }
            ObjectBackend::Weather {
                layer_id: dst_layer_id,
                sprite_ids: copied,
            }
        }
        ObjectBackend::Gfx | ObjectBackend::None => ObjectBackend::None,
    }
}

fn sync_special_gfx_sprite_for_object(
    ctx: &mut CommandContext,
    stage_idx: i64,
    obj_slot: usize,
    obj: &ObjectState,
) {
    let Some((lid, sid)) = ctx.gfx.object_sprite_binding(stage_idx, obj_slot as i64) else {
        return;
    };
    let Some(layer) = ctx.layers.layer_mut(lid) else {
        return;
    };
    let Some(sprite) = layer.sprite_mut(sid) else {
        return;
    };

    match obj.object_type {
        6 => {
            // Original CREATE_MESH restructures a mesh object from the object's file path.
            // The WGPU path consumes mesh_file_name/mesh_kind instead of a plain image id.
            sprite.image_id = None;
            sprite.billboard = false;
            sprite.mesh_file_name = obj.file_name.clone();
            sprite.mesh_kind = 1;
            sprite.shadow_cast = true;
            sprite.shadow_receive = true;
            sprite.camera_enabled = true;
        }
        7 => {
            // Original CREATE_BILLBOARD creates a 3D camera-facing PCT/album sprite, not a mesh.
            sprite.billboard = true;
            sprite.mesh_file_name = None;
            sprite.mesh_kind = 0;
            sprite.shadow_cast = false;
            sprite.shadow_receive = false;
            sprite.camera_enabled = true;
        }
        _ => {}
    }
}

fn object_clear_backend_recursive(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    object_clear_backend(ctx, obj, stage_idx, obj_idx);
    for child in &mut obj.runtime.child_objects {
        if let Some(slot) = child.nested_runtime_slot {
            object_clear_backend_recursive(ctx, child, stage_idx, slot);
        } else if !matches!(child.backend, ObjectBackend::Gfx) {
            object_clear_backend_recursive(ctx, child, stage_idx, obj_idx);
        }
    }
}

fn object_reinit_finish_free_like_cpp(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    if config_tr_write_trace_object(obj_idx, obj) {
        config_tr_write_trace(
            ctx,
            format!(
                "kind=REINIT_BEFORE stage={} obj_idx={} runtime_slot={} file={} disp={} tr={} alpha={} backend={:?} used={} children={}",
                stage_idx,
                obj_idx,
                obj.runtime_slot_or(obj_idx),
                config_tr_file_label(obj),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
                obj.backend,
                obj.used,
                obj.runtime.child_objects.len(),
            ),
        );
    }
    object_clear_backend_recursive(ctx, obj, stage_idx, obj_idx);
    obj.runtime.child_objects.clear();
    obj.init_type_like();
    obj.init_param_like();
}

fn object_init_type_free_self_like_cpp(
    ctx: &mut CommandContext,
    obj: &mut ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    object_clear_backend(ctx, obj, stage_idx, obj_idx);
    obj.init_type_like();
}

fn object_dst_clip_from_props(
    ids: &crate::runtime::constants::RuntimeConstants,
    obj: &ObjectState,
) -> Option<crate::layer::ClipRect> {
    if ids.obj_clip_use != 0 && obj.get_int_prop(ids, ids.obj_clip_use) != 0 {
        Some(crate::layer::ClipRect {
            left: obj.get_int_prop(ids, ids.obj_clip_left) as i32,
            top: obj.get_int_prop(ids, ids.obj_clip_top) as i32,
            right: obj.get_int_prop(ids, ids.obj_clip_right) as i32,
            bottom: obj.get_int_prop(ids, ids.obj_clip_bottom) as i32,
        })
    } else {
        None
    }
}

fn object_src_clip_from_props(
    ids: &crate::runtime::constants::RuntimeConstants,
    obj: &ObjectState,
) -> Option<crate::layer::ClipRect> {
    if ids.obj_src_clip_use != 0 && obj.get_int_prop(ids, ids.obj_src_clip_use) != 0 {
        Some(crate::layer::ClipRect {
            left: obj.get_int_prop(ids, ids.obj_src_clip_left) as i32,
            top: obj.get_int_prop(ids, ids.obj_src_clip_top) as i32,
            right: obj.get_int_prop(ids, ids.obj_src_clip_right) as i32,
            bottom: obj.get_int_prop(ids, ids.obj_src_clip_bottom) as i32,
        })
    } else {
        None
    }
}

fn sync_object_dst_clip_backend(
    ctx: &mut CommandContext,
    obj: &ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    let clip = object_dst_clip_from_props(&ctx.ids, obj);
    match &obj.backend {
        ObjectBackend::Gfx => {
            let use_flag = if clip.is_some() { 1 } else { 0 };
            let left = clip.map(|c| c.left as i64).unwrap_or(0);
            let top = clip.map(|c| c.top as i64).unwrap_or(0);
            let right = clip.map(|c| c.right as i64).unwrap_or(0);
            let bottom = clip.map(|c| c.bottom as i64).unwrap_or(0);
            let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
            let _ = gfx.object_set_clip(
                images,
                layers,
                stage_idx,
                obj_idx as i64,
                use_flag,
                left,
                top,
                right,
                bottom,
            );
        }
        backend => mutate_layer_backed_object_sprites(ctx, backend, |sprite| {
            sprite.dst_clip = clip;
        }),
    }
}

fn sync_object_src_clip_backend(
    ctx: &mut CommandContext,
    obj: &ObjectState,
    stage_idx: i64,
    obj_idx: usize,
) {
    let clip = object_src_clip_from_props(&ctx.ids, obj);
    match &obj.backend {
        ObjectBackend::Gfx => {
            let use_flag = if clip.is_some() { 1 } else { 0 };
            let left = clip.map(|c| c.left as i64).unwrap_or(0);
            let top = clip.map(|c| c.top as i64).unwrap_or(0);
            let right = clip.map(|c| c.right as i64).unwrap_or(0);
            let bottom = clip.map(|c| c.bottom as i64).unwrap_or(0);
            let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
            let _ = gfx.object_set_src_clip(
                images,
                layers,
                stage_idx,
                obj_idx as i64,
                use_flag,
                left,
                top,
                right,
                bottom,
            );
        }
        backend => mutate_layer_backed_object_sprites(ctx, backend, |sprite| {
            sprite.src_clip = clip;
        }),
    }
}

fn clear_embedded_object_list_tail(
    ctx: &mut CommandContext,
    list: &mut [ObjectState],
    stage_idx: i64,
    from_idx: usize,
) {
    for (idx, obj) in list.iter_mut().enumerate().skip(from_idx) {
        let slot = obj.runtime_slot_or(idx);
        object_clear_backend_recursive(ctx, obj, stage_idx, slot);
    }
}

fn assign_copy_runtime_slots_with_state(
    backend_slot_base: usize,
    next_nested_object_slot: &mut HashMap<i64, usize>,
    stage_idx: i64,
    obj: &mut ObjectState,
    fixed_nested_slot: Option<usize>,
) {
    obj.nested_runtime_slot = fixed_nested_slot;
    for child in &mut obj.runtime.child_objects {
        child.backend_runtime_slot = None;
        child.nested_runtime_slot = None;
        nested_object_slot_with_state(backend_slot_base, next_nested_object_slot, stage_idx, child);
        let child_slot = child.nested_runtime_slot;
        assign_copy_runtime_slots_with_state(
            backend_slot_base,
            next_nested_object_slot,
            stage_idx,
            child,
            child_slot,
        );
    }
}

fn assign_copy_runtime_slots(
    st: &mut StageFormState,
    stage_idx: i64,
    obj: &mut ObjectState,
    fixed_nested_slot: Option<usize>,
) {
    assign_copy_runtime_slots_with_state(
        st.backend_slot_base,
        &mut st.next_nested_object_slot,
        stage_idx,
        obj,
        fixed_nested_slot,
    );
}

#[cfg(test)]
mod movie_copy_tests {
    use super::*;
    use crate::assets::RgbaImage;

    fn frame(tag: u8) -> RgbaImage {
        RgbaImage {
            width: 2,
            height: 2,
            center_x: 0,
            center_y: 0,
            rgba: vec![tag; 16],
        }
    }

    fn playing_object(ctx: &mut CommandContext, state: &mut StageFormState) -> ObjectState {
        let mut obj = ObjectState {
            object_type: 9,
            file_name: Some("synthetic.omv".into()),
            ..ObjectState::default()
        };
        obj.movie.start(Some(10_000), true, false, true, false);
        obj.movie.timer_ms = 1200;
        obj.movie.last_frame_idx = Some(30);
        obj.movie.ensure_stream_id();
        let layer_id = ensure_rect_layer(ctx, state, 1);
        let layer = ctx.layers.layer_mut(layer_id).unwrap();
        let sprite_id = layer.create_sprite();
        let image = ctx.images.insert_image(frame(30));
        layer.sprite_mut(sprite_id).unwrap().image_id = Some(image.clone());
        obj.movie.frame_image_ids[0] = Some(image.clone());
        obj.backend = ObjectBackend::Movie {
            layer_id,
            sprite_id,
            image_id: Some(image),
            width: 2,
            height: 2,
        };
        obj
    }

    #[test]
    fn paused_movie_copy_keeps_its_own_snapshot_when_source_advances() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut state = StageFormState::default();
        let mut src = playing_object(&mut ctx, &mut state);
        src.movie.pause_flag = true;
        src.movie.audio_id = Some(42);
        let mut copy = src.clone();
        duplicate_object_tree_backends_for_copy(&mut ctx, &mut state, false, 1, &mut copy, 1);
        assert_ne!(src.movie.ensure_stream_id(), copy.movie.ensure_stream_id());
        assert_eq!(copy.movie.audio_id, None);
        assert!(copy.movie.pause_flag);
        let ObjectBackend::Movie {
            layer_id,
            sprite_id,
            image_id: Some(image),
            ..
        } = &copy.backend
        else {
            panic!("missing movie backend")
        };
        let source = src.movie.frame_image_ids[0].as_ref().unwrap();
        assert_ne!(image, source);
        assert_eq!(copy.movie.frame_image_ids[0].as_ref(), Some(image));
        let sprite = ctx
            .layers
            .layer(*layer_id)
            .unwrap()
            .sprite(*sprite_id)
            .unwrap();
        assert_eq!(sprite.image_id.as_ref(), Some(image));
        assert!(std::sync::Arc::ptr_eq(
            &ctx.images.get(source).unwrap(),
            &ctx.images.get(image).unwrap()
        ));
        ctx.images.replace_image(source, frame(31)).unwrap();
        assert_eq!(ctx.images.get(image).unwrap().rgba[0], 30);
    }

    #[test]
    fn child_assignment_rebuilds_movie_playback_without_emote() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut state = StageFormState::default();
        let mut src = playing_object(&mut ctx, &mut state);
        let mut parent = ObjectState::default();
        let mut stage = ObjectDispatchStage {
            backend_slot_base: 0,
            group_lists: &mut state.group_lists,
            rect_layers: &mut state.rect_layers,
            next_nested_object_slot: &mut state.next_nested_object_slot,
            embedded_tree: false,
        };
        assert!(dispatch_object_state_op(
            &mut ctx,
            &mut stage,
            1,
            0,
            &mut parent,
            super::super::codes::elm_value::OBJECT_CHILD,
            &[-1, 0],
            &[],
            Some(10),
            None,
            Some(1),
            &mut Some(src.clone()),
        ));
        let child = &mut parent.runtime.child_objects[0];
        assert_ne!(child.movie.ensure_stream_id(), src.movie.ensure_stream_id());
        assert_ne!(child.movie.frame_image_ids[0], src.movie.frame_image_ids[0]);
        assert_eq!(child.movie.timer_ms, 1200);
    }

    #[test]
    fn copied_and_seeked_movies_wait_at_the_requested_position() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut state = StageFormState::default();
        let src = playing_object(&mut ctx, &mut state);
        copy_root_object_for_stage_wipe(&mut ctx, &mut state, 2, 0, &src);
        let copy = &mut state.object_lists.get_mut(&2).unwrap()[0].movie;
        for ms in [1200, 1160] {
            if ms != 1200 {
                copy.seek(ms);
            }
            copy.tick(50, 50);
            assert_eq!(copy.timer_ms, ms);
            copy.last_frame_idx = Some((ms / 40) as usize);
            copy.tick(50, 50);
            assert_eq!(copy.timer_ms, ms + 50);
        }
    }
}

fn duplicate_object_tree_backends_for_copy_with_layers(
    ctx: &mut CommandContext,
    rect_layers: &mut HashMap<i64, LayerId>,
    embedded_tree: bool,
    stage_idx: i64,
    obj: &mut ObjectState,
    obj_slot: usize,
) {
    let src_backend = obj.backend.clone();
    let src_file = obj.file_name.clone();
    obj.backend = match src_backend {
        ObjectBackend::Gfx => {
            if let Some(file) = src_file {
                let disp = obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp) != 0;
                let x = obj.get_int_prop(&ctx.ids, ctx.ids.obj_x);
                let y = obj.get_int_prop(&ctx.ids, ctx.ids.obj_y);
                let pat = obj.get_int_prop(&ctx.ids, ctx.ids.obj_patno);
                let create_result = {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    gfx.object_create(
                        images,
                        layers,
                        stage_idx,
                        obj_slot as i64,
                        &file,
                        disp as i64,
                        x,
                        y,
                        pat,
                    )
                };
                match create_result {
                    Ok(()) => {
                        if obj.nested_runtime_slot.is_some() {
                            hide_embedded_gfx_backing(ctx, embedded_tree, stage_idx, obj_slot);
                        }
                        sync_special_gfx_sprite_for_object(ctx, stage_idx, obj_slot, obj);
                        ObjectBackend::Gfx
                    }
                    Err(err) => {
                        log::error!(
                            "OBJECT PCT reconstruct failed during stage copy: stage={} slot={} file={} patno={}: {err:#}",
                            stage_idx,
                            obj_slot,
                            file,
                            pat
                        );
                        clear_failed_gfx_backing(
                            ctx,
                            stage_idx,
                            obj_slot,
                            "OBJECT PCT stage-copy reconstruction failure",
                        );
                        // C_elm_object::copy(..., true) calls restruct_type();
                        // restruct_pct() keeps the PCT type but clears file_path
                        // when tnm_load_pct_d3d() fails.
                        obj.file_name = None;
                        ObjectBackend::None
                    }
                }
            } else {
                ObjectBackend::None
            }
        }
        other => duplicate_object_backend_for_copy_with_layers(ctx, rect_layers, stage_idx, &other),
    };

    if obj.object_type == 9 {
        // Share immutable pixels, but give the new sprite its own mutable
        // image slot immediately. A paused copy may never poll its decoder.
        let snapshot = if let ObjectBackend::Movie {
            layer_id,
            sprite_id,
            image_id,
            ..
        } = &mut obj.backend
        {
            *image_id = image_id
                .as_ref()
                .and_then(|id| ctx.images.get(id))
                .map(|pixels| ctx.images.insert_image_arc(pixels));
            if let Some(sprite) = ctx
                .layers
                .layer_mut(*layer_id)
                .and_then(|layer| layer.sprite_mut(*sprite_id))
            {
                sprite.image_id = image_id.clone();
            }
            image_id.clone()
        } else {
            None
        };
        obj.movie.detach_playback(snapshot);
    }

    if obj.object_type == 12 {
        // The generic Rect backend duplication copies the source Sprite, whose
        // packet still points at the source Emote render_id. Rebind immediately
        // to the cloned player/fresh render target, including for CHILD nodes.
        refresh_emote_sprite(ctx, obj);
    }

    for child in &mut obj.runtime.child_objects {
        if let Some(slot) = child.nested_runtime_slot {
            duplicate_object_tree_backends_for_copy_with_layers(
                ctx,
                rect_layers,
                embedded_tree,
                stage_idx,
                child,
                slot,
            );
        }
    }
}

fn duplicate_object_tree_backends_for_copy(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    embedded_tree: bool,
    stage_idx: i64,
    obj: &mut ObjectState,
    obj_slot: usize,
) {
    duplicate_object_tree_backends_for_copy_with_layers(
        ctx,
        &mut st.rect_layers,
        embedded_tree,
        stage_idx,
        obj,
        obj_slot,
    );
}

fn update_string_backend_with_layers(
    ctx: &mut CommandContext,
    rect_layers: &mut HashMap<i64, LayerId>,
    obj: &mut ObjectState,
    stage_idx: i64,
) {
    let source_text = obj.string_value.clone().unwrap_or_default();
    let vertical = ctx.tables.mwnd_render.vertical_writing;
    let (positioned, layout_w, layout_h) =
        object_string_glyph_layout(ctx, obj, &source_text, vertical);

    let disp = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_disp).unwrap_or(0) != 0;
    let x = if ctx.ids.obj_x != 0 {
        obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_x).unwrap_or(0) as i32
    } else {
        0
    };
    let y = if ctx.ids.obj_y != 0 {
        obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_y).unwrap_or(0) as i32
    } else {
        0
    };

    let old_backend = std::mem::replace(&mut obj.backend, ObjectBackend::None);
    let (
        layer_id,
        legacy_shadow_sprite,
        legacy_fuchi_sprite,
        legacy_body_sprite,
        legacy_shadow_image,
        legacy_fuchi_image,
        legacy_body_image,
        old_glyphs,
    ) = match old_backend {
        ObjectBackend::String {
            layer_id,
            shadow_sprite_id,
            fuchi_sprite_id,
            sprite_id,
            shadow_image_id,
            fuchi_image_id,
            image_id,
            glyphs,
            ..
        } => (
            layer_id,
            Some(shadow_sprite_id),
            Some(fuchi_sprite_id),
            Some(sprite_id),
            shadow_image_id,
            fuchi_image_id,
            image_id,
            glyphs,
        ),
        _ => (
            ensure_rect_layer_in_map(ctx, rect_layers, stage_idx),
            None,
            None,
            None,
            None,
            None,
            None,
            Vec::new(),
        ),
    };

    let font_name = ctx.effective_font_name().to_string();
    let _ = ctx
        .font_cache
        .load_for_project_named(&ctx.project_dir, &font_name);

    let mut new_glyphs = Vec::with_capacity(positioned.len());
    let mut bounds_min_x = 0i64;
    let mut bounds_min_y = 0i64;
    let mut bounds_max_x = layout_w.max(1) as i64;
    let mut bounds_max_y = layout_h.max(1) as i64;

    for (glyph_index, glyph) in positioned.into_iter().enumerate() {
        let old = old_glyphs.get(glyph_index);
        let use_legacy = glyph_index == 0 && old_glyphs.is_empty();
        let sprite_ids = old
            .map(|entry| {
                (
                    entry.shadow_sprite_id,
                    entry.fuchi_sprite_id,
                    entry.body_sprite_id,
                )
            })
            .or_else(|| {
                if use_legacy {
                    Some((
                        legacy_shadow_sprite?,
                        legacy_fuchi_sprite?,
                        legacy_body_sprite?,
                    ))
                } else {
                    None
                }
            });
        let (shadow_sprite_id, fuchi_sprite_id, body_sprite_id) = match sprite_ids {
            Some(ids) => ids,
            None => {
                let Some(layer) = ctx.layers.layer_mut(layer_id) else {
                    obj.backend = ObjectBackend::None;
                    return;
                };
                (
                    layer.create_sprite(),
                    layer.create_sprite(),
                    layer.create_sprite(),
                )
            }
        };

        let old_shadow_image = old
            .and_then(|entry| entry.shadow_image_id.clone())
            .or_else(|| use_legacy.then_some(legacy_shadow_image.clone()).flatten());
        let old_fuchi_image = old
            .and_then(|entry| entry.fuchi_image_id.clone())
            .or_else(|| use_legacy.then_some(legacy_fuchi_image.clone()).flatten());
        let old_body_image = old
            .and_then(|entry| entry.body_image_id.clone())
            .or_else(|| use_legacy.then_some(legacy_body_image.clone()).flatten());

        let shadow_render = if glyph.style.shadow {
            ctx.font_cache.render_single_glyph_layer_into(
                &mut ctx.images,
                old_shadow_image,
                glyph,
                TextSpriteLayer::Shadow,
            )
        } else {
            None
        };
        let fuchi_render = if glyph.style.fuchi {
            ctx.font_cache.render_single_glyph_layer_into(
                &mut ctx.images,
                old_fuchi_image,
                glyph,
                TextSpriteLayer::Fuchi,
            )
        } else {
            None
        };
        let body_render = ctx.font_cache.render_single_glyph_layer_into(
            &mut ctx.images,
            old_body_image,
            glyph,
            TextSpriteLayer::Body,
        );

        let local = |render: Option<&crate::text_render::PositionedTextRender>| {
            (
                glyph.x.saturating_add(render.map_or(0, |r| r.offset_x)),
                glyph.y.saturating_add(render.map_or(0, |r| r.offset_y)),
            )
        };
        let (shadow_local_x, shadow_local_y) = local(shadow_render.as_ref());
        let (fuchi_local_x, fuchi_local_y) = local(fuchi_render.as_ref());
        let (body_local_x, body_local_y) = local(body_render.as_ref());

        for (render, local_x, local_y) in [
            (shadow_render.as_ref(), shadow_local_x, shadow_local_y),
            (fuchi_render.as_ref(), fuchi_local_x, fuchi_local_y),
            (body_render.as_ref(), body_local_x, body_local_y),
        ] {
            let Some(render) = render else {
                continue;
            };
            if let Some(image) = ctx.images.get(&render.image) {
                bounds_min_x = bounds_min_x.min(local_x as i64);
                bounds_min_y = bounds_min_y.min(local_y as i64);
                bounds_max_x = bounds_max_x.max(local_x as i64 + image.width as i64);
                bounds_max_y = bounds_max_y.max(local_y as i64 + image.height as i64);
            }
        }

        if let Some(layer) = ctx.layers.layer_mut(layer_id) {
            for (sid, render, local_x, local_y) in [
                (
                    shadow_sprite_id,
                    shadow_render.as_ref(),
                    shadow_local_x,
                    shadow_local_y,
                ),
                (
                    fuchi_sprite_id,
                    fuchi_render.as_ref(),
                    fuchi_local_x,
                    fuchi_local_y,
                ),
                (
                    body_sprite_id,
                    body_render.as_ref(),
                    body_local_x,
                    body_local_y,
                ),
            ] {
                if let Some(sprite) = layer.sprite_mut(sid) {
                    sprite.fit = SpriteFit::PixelRect;
                    sprite.size_mode = SpriteSizeMode::Intrinsic;
                    sprite.visible = disp && render.is_some();
                    sprite.x =
                        (x as i64 + local_x as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                    sprite.y =
                        (y as i64 + local_y as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                    sprite.image_id = render.map(|r| r.image.clone());
                    sync_sprite_visual_from_object_props(&ctx.ids, obj, sprite);
                }
            }
        }

        new_glyphs.push(crate::runtime::globals::StringGlyphBackend {
            glyph_index,
            shadow_local_x,
            shadow_local_y,
            fuchi_local_x,
            fuchi_local_y,
            body_local_x,
            body_local_y,
            shadow_sprite_id,
            fuchi_sprite_id,
            body_sprite_id,
            shadow_image_id: shadow_render.map(|r| r.image),
            fuchi_image_id: fuchi_render.map(|r| r.image),
            body_image_id: body_render.map(|r| r.image),
        });
    }

    // free_type(false) in the original destroys the old sprite list before
    // rebuilding it.  LayerManager IDs are stable, so hide stale entries that
    // are no longer part of the authoritative per-glyph vector.
    if let Some(layer) = ctx.layers.layer_mut(layer_id) {
        for stale in old_glyphs.iter().skip(new_glyphs.len()) {
            for sid in [
                stale.shadow_sprite_id,
                stale.fuchi_sprite_id,
                stale.body_sprite_id,
            ] {
                if let Some(sprite) = layer.sprite_mut(sid) {
                    sprite.visible = false;
                    sprite.image_id = None;
                }
            }
        }
    }

    let scalar_ids = new_glyphs.first().map(|entry| {
        (
            entry.shadow_sprite_id,
            entry.fuchi_sprite_id,
            entry.body_sprite_id,
            entry.shadow_image_id.clone(),
            entry.fuchi_image_id.clone(),
            entry.body_image_id.clone(),
        )
    });
    let (shadow_sprite_id, fuchi_sprite_id, sprite_id, shadow_image_id, fuchi_image_id, image_id) =
        match scalar_ids {
            Some(ids) => ids,
            None => {
                let existing = legacy_shadow_sprite
                    .zip(legacy_fuchi_sprite)
                    .zip(legacy_body_sprite)
                    .map(|((shadow, fuchi), body)| (shadow, fuchi, body));
                let (shadow, fuchi, body) = match existing {
                    Some(ids) => ids,
                    None => {
                        let Some(layer) = ctx.layers.layer_mut(layer_id) else {
                            obj.backend = ObjectBackend::None;
                            return;
                        };
                        (
                            layer.create_sprite(),
                            layer.create_sprite(),
                            layer.create_sprite(),
                        )
                    }
                };
                if let Some(layer) = ctx.layers.layer_mut(layer_id) {
                    for sid in [shadow, fuchi, body] {
                        if let Some(sprite) = layer.sprite_mut(sid) {
                            sprite.visible = false;
                            sprite.image_id = None;
                        }
                    }
                }
                (shadow, fuchi, body, None, None, None)
            }
        };

    let width = bounds_max_x
        .saturating_sub(bounds_min_x)
        .max(1)
        .min(u32::MAX as i64) as u32;
    let height = bounds_max_y
        .saturating_sub(bounds_min_y)
        .max(1)
        .min(u32::MAX as i64) as u32;
    obj.backend = ObjectBackend::String {
        layer_id,
        shadow_sprite_id,
        fuchi_sprite_id,
        sprite_id,
        shadow_image_id,
        fuchi_image_id,
        image_id,
        glyphs: new_glyphs,
        mwnd_layer_reps: false,
        width,
        height,
    };
}

fn update_string_backend(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    obj: &mut ObjectState,
    stage_idx: i64,
) {
    update_string_backend_with_layers(ctx, &mut st.rect_layers, obj, stage_idx);
}

fn restore_object_backend_after_load(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    embedded_tree: bool,
    stage_idx: i64,
    obj_slot: usize,
    obj: &mut ObjectState,
) {
    obj.backend = ObjectBackend::None;
    obj.movie.detach_playback(None);

    // C_elm_object::load discards a one-shot, auto-free movie that was actively
    // playing at the save point. Such a movie must not restart after load.
    if obj.object_type == 9
        && !obj.movie.loop_flag
        && obj.movie.auto_free_flag
        && !obj.movie.pause_flag
    {
        obj.init_type_like();
    }

    if obj.object_type == 0 {
        // A type-NONE object still belongs to an independently enabled/disabled
        // list slot.  The immutable slot use_flag is held by StageFormState.
    } else {
        let disp = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_disp).unwrap_or(0);
        let x = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_x).unwrap_or(0);
        let y = obj.lookup_int_prop(&ctx.ids, ctx.ids.obj_y).unwrap_or(0);
        let patno = obj
            .lookup_int_prop(&ctx.ids, ctx.ids.obj_patno)
            .unwrap_or(0);

        match obj.object_type {
            1 => {
                let rp = obj.rect_param;
                let width = rp.left.abs_diff(rp.right).clamp(1, 32767) as u32;
                let height = rp.top.abs_diff(rp.bottom).clamp(1, 32767) as u32;
                let packed = rp.color_argb;
                let rgba = (
                    ((packed >> 16) & 0xff) as u8,
                    ((packed >> 8) & 0xff) as u8,
                    (packed & 0xff) as u8,
                    ((packed >> 24) & 0xff) as u8,
                );
                let layer_id = ensure_rect_layer(ctx, st, stage_idx);
                if let Some(sprite_id) = ctx.layers.layer_mut(layer_id).map(|l| l.create_sprite()) {
                    let image_id = ctx.images.solid_rgba(rgba);
                    if let Some(sprite) = ctx
                        .layers
                        .layer_mut(layer_id)
                        .and_then(|l| l.sprite_mut(sprite_id))
                    {
                        sprite.image_id = Some(image_id);
                        sprite.fit = SpriteFit::PixelRect;
                        sprite.size_mode = SpriteSizeMode::Explicit { width, height };
                        sprite.visible = disp != 0;
                        sprite.x = x as i32;
                        sprite.y = y as i32;
                        sync_sprite_visual_from_object_props(&ctx.ids, obj, sprite);
                    }
                    obj.backend = ObjectBackend::Rect {
                        layer_id,
                        sprite_id,
                        width,
                        height,
                    };
                }
            }
            2 => {
                if let Err(err) = ctx.gfx.restore_gfx_object_from_globals(
                    &mut ctx.images,
                    &mut ctx.layers,
                    stage_idx,
                    obj_slot as i64,
                    obj,
                ) {
                    log::error!(
                        "[SG_SAVELOAD] failed to restore PCT stage={} slot={} file={:?}: {err:#}",
                        stage_idx,
                        obj_slot,
                        obj.file_name
                    );
                    clear_failed_gfx_backing(
                        ctx,
                        stage_idx,
                        obj_slot,
                        "save-load PCT reconstruction failure",
                    );
                    // C_elm_object::restruct_pct leaves the object type intact but
                    // clears the failed file path. There is no live album/backend.
                    obj.file_name = None;
                    obj.backend = ObjectBackend::None;
                } else {
                    obj.backend = ObjectBackend::Gfx;
                    if obj.nested_runtime_slot.is_some() {
                        hide_embedded_gfx_backing(ctx, embedded_tree, stage_idx, obj_slot);
                    }
                }
            }
            3 => {
                update_string_backend(ctx, st, obj, stage_idx);
            }
            4 => {
                let layer_id = ensure_rect_layer(ctx, st, stage_idx);
                obj.backend = ObjectBackend::Weather {
                    layer_id,
                    sprite_ids: Vec::new(),
                };
                obj.restruct_weather_work(ctx.screen_w as i64, ctx.screen_h as i64);
            }
            5 => {
                let layer_id = ensure_rect_layer(ctx, st, stage_idx);
                let mut sprite_ids = Vec::with_capacity(16);
                if let Some(layer) = ctx.layers.layer_mut(layer_id) {
                    for _ in 0..16 {
                        sprite_ids.push(layer.create_sprite());
                    }
                }
                obj.backend = ObjectBackend::Number {
                    layer_id,
                    sprite_ids,
                };
                update_number_backend(ctx, obj);
            }
            6 => {
                if let Some(file) = obj.file_name.clone().filter(|s| !s.is_empty()) {
                    if let Err(err) =
                        load_mesh_asset(&ctx.project_dir, ctx.images.current_append_dir(), &file)
                    {
                        log::error!(
                            "[SG_SAVELOAD] failed to restore MESH stage={} slot={} file={}: {err:#}",
                            stage_idx,
                            obj_slot,
                            file
                        );
                        // C_elm_object::restruct_mesh keeps the MESH type and
                        // clears only the failed path.
                        obj.file_name = None;
                    } else if let Err(err) = ctx.gfx.object_create_mesh(
                        &mut ctx.layers,
                        stage_idx,
                        obj_slot as i64,
                        &file,
                        disp,
                        x,
                        y,
                        patno,
                    ) {
                        log::error!(
                            "[SG_SAVELOAD] failed to bind MESH stage={} slot={} file={}: {err:#}",
                            stage_idx,
                            obj_slot,
                            file
                        );
                        obj.file_name = None;
                    } else {
                        sync_special_gfx_sprite_for_object(ctx, stage_idx, obj_slot, obj);
                        obj.backend = ObjectBackend::Gfx;
                    }
                } else {
                    // An empty path also fails tnm_find_x; keep the MESH type.
                    obj.file_name = None;
                }
            }
            7 => {
                if let Some(file) = obj.file_name.clone().filter(|s| !s.is_empty()) {
                    if let Err(err) = ctx.gfx.object_create(
                        &mut ctx.images,
                        &mut ctx.layers,
                        stage_idx,
                        obj_slot as i64,
                        &file,
                        disp,
                        x,
                        y,
                        patno,
                    ) {
                        log::error!(
                            "[SG_SAVELOAD] failed to restore BILLBOARD stage={} slot={} file={}: {err:#}",
                            stage_idx,
                            obj_slot,
                            file
                        );
                    } else {
                        if obj.nested_runtime_slot.is_some() {
                            hide_embedded_gfx_backing(ctx, embedded_tree, stage_idx, obj_slot);
                        }
                        sync_special_gfx_sprite_for_object(ctx, stage_idx, obj_slot, obj);
                        obj.backend = ObjectBackend::Gfx;
                    }
                } else {
                    // restruct_billboard simply fails when no texture can be
                    // loaded; it does not turn the object into NONE.
                }
            }
            8 => {
                if let Some(image_id) = load_thumb_image_id(ctx, obj.thumb_save_no) {
                    bind_capture_backend(ctx, obj, stage_idx, image_id);
                } else {
                    log::warn!(
                        "[SG_SAVELOAD] SAVE_THUMB image missing stage={} slot={} save_no={}",
                        stage_idx,
                        obj_slot,
                        obj.thumb_save_no
                    );
                }
            }
            9 => {
                if let Some(file) = obj.file_name.clone().filter(|s| !s.is_empty()) {
                    if resolve_object_movie_path(&ctx.project_dir, &ctx.globals.append_dir, &file)
                        .is_none()
                    {
                        log::error!(
                            "[SG_SAVELOAD] movie file missing stage={} slot={} file={}",
                            stage_idx,
                            obj_slot,
                            file
                        );
                        // restruct_movie calls init_type(true) on failure.
                        obj.init_type_like();
                    } else {
                        let layer_id = ensure_rect_layer(ctx, st, stage_idx);
                        if let Some(sprite_id) = ctx
                            .layers
                            .layer_mut(layer_id)
                            .map(|layer| layer.create_sprite())
                        {
                            if let Some(sprite) = ctx
                                .layers
                                .layer_mut(layer_id)
                                .and_then(|layer| layer.sprite_mut(sprite_id))
                            {
                                sprite.visible = false;
                                sprite.image_id = None;
                                sprite.fit = SpriteFit::PixelRect;
                                sprite.size_mode = SpriteSizeMode::Intrinsic;
                                sprite.object_anchor = true;
                            }
                            let (total_ms, width, height) = object_movie_info(ctx, &file);
                            obj.backend = ObjectBackend::Movie {
                                layer_id,
                                sprite_id,
                                image_id: None,
                                width,
                                height,
                            };
                            obj.movie.total_ms = total_ms;
                            obj.movie.width = width;
                            obj.movie.height = height;
                            obj.movie.timer_ms = 0;
                            obj.movie.playing = !obj.movie.pause_flag;
                            obj.movie.last_tick = Some(crate::platform_time::Instant::now());
                        }
                    }
                } else {
                    // An empty movie path fails reconstruction and resets only the
                    // type-specific state.
                    obj.init_type_like();
                }
            }
            10 => {
                // CAPTURE objects are deliberately not reconstructed by the
                // original restruct_type() switch. They remain saved for stream
                // compatibility, but have no texture after load.
                log::debug!(
                    "[SG_SAVELOAD] CAPTURE object has no reconstructible backend: stage={} slot={}",
                    stage_idx,
                    obj_slot
                );
            }
            11 => {
                if let Some(image_id) = load_thumb_image_id(ctx, obj.thumb_save_no) {
                    bind_capture_backend(ctx, obj, stage_idx, image_id);
                } else {
                    log::warn!(
                        "[SG_SAVELOAD] THUMB image missing stage={} slot={} thumb_no={}",
                        stage_idx,
                        obj_slot,
                        obj.thumb_save_no
                    );
                }
            }
            12 => {
                {
                    let file = obj.file_name.clone().unwrap_or_default();
                    match load_siglus_emote_runtime(ctx, &file) {
                        Ok(mut runtime) => {
                            // Original load reconstructs the player, replays every
                            // saved timeline with its option, then calls Skip().
                            for i in 0..8 {
                                let timeline = &obj.emote.timeline_names[i];
                                if !timeline.is_empty()
                                    && let Err(err) = runtime
                                        .play_timeline(timeline, obj.emote.timeline_options[i])
                                {
                                    log::error!(
                                        "[SG_SAVELOAD] EMOTE PlayTimeline restore failed stage={} slot={} timeline={:?}: {err:#}",
                                        stage_idx,
                                        obj_slot,
                                        timeline
                                    );
                                }
                            }
                            if let Err(err) = runtime.skip() {
                                log::error!(
                                    "[SG_SAVELOAD] EMOTE Skip restore failed stage={} slot={}: {err:#}",
                                    stage_idx,
                                    obj_slot
                                );
                            }
                            obj.emote.runtime = Some(runtime);
                            bind_emote_backend(ctx, st, obj, stage_idx);
                        }
                        Err(err) => {
                            log::error!(
                                "[SG_SAVELOAD] failed to restore EMOTE stage={} slot={} file={:?}: {err:#}",
                                stage_idx,
                                obj_slot,
                                obj.file_name
                            );
                            obj.emote.runtime = None;
                        }
                    }
                }
            }
            other => {
                log::error!(
                    "[SG_SAVELOAD] unsupported valid object type {} at stage={} slot={}",
                    other,
                    stage_idx,
                    obj_slot
                );
            }
        }
    }

    if let Some(name) = obj.gan_file.as_deref()
        && let Err(err) = obj
            .gan
            .load_gan_only(&ctx.project_dir, &ctx.globals.append_dir, name)
    {
        log::error!("[SG_SAVELOAD] failed to restore GAN {name:?}: {err:#}");
    }

    for (child_index, child) in obj.runtime.child_objects.iter_mut().enumerate() {
        let child_slot = child
            .nested_runtime_slot
            .unwrap_or_else(|| obj_slot.saturating_add(child_index + 1));
        restore_object_backend_after_load(ctx, st, embedded_tree, stage_idx, child_slot, child);
    }
}

pub(crate) fn restore_stage_form_backends_after_load(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
) {
    st.rect_layers.clear();

    let mut stage_ids: Vec<i64> = st
        .object_lists
        .keys()
        .chain(st.mwnd_lists.keys())
        .copied()
        .collect();
    stage_ids.sort_unstable();
    stage_ids.dedup();

    for stage_idx in stage_ids {
        let mut next_nested = st
            .next_nested_object_slot
            .get(&stage_idx)
            .copied()
            .unwrap_or(100000)
            .max(100000);
        let mut next_embedded = st
            .next_embedded_object_slot
            .get(&stage_idx)
            .copied()
            .unwrap_or(200000)
            .max(200000);

        fn assign_children(obj: &mut ObjectState, next_nested: &mut usize) {
            for child in &mut obj.runtime.child_objects {
                if child.nested_runtime_slot.is_none() {
                    child.nested_runtime_slot = Some(*next_nested);
                    *next_nested += 1;
                }
                assign_children(child, next_nested);
            }
        }

        if let Some(mut objects) = st.object_lists.remove(&stage_idx) {
            for (index, obj) in objects.iter_mut().enumerate() {
                assign_children(obj, &mut next_nested);
                restore_object_backend_after_load(ctx, st, false, stage_idx, index, obj);
            }
            st.object_lists.insert(stage_idx, objects);
        }

        fn restore_embedded_list(
            ctx: &mut CommandContext,
            st: &mut StageFormState,
            stage_idx: i64,
            mwnd_idx: usize,
            kind: &str,
            objects: &mut [ObjectState],
            next_nested: &mut usize,
            next_embedded: &mut usize,
        ) {
            for (index, obj) in objects.iter_mut().enumerate() {
                let key = format!("{stage_idx}:mwnd_{kind}_{stage_idx}_{mwnd_idx}_{index}");
                let slot = if let Some(slot) = st.embedded_object_slots.get(&key).copied() {
                    st.embedded_object_slots_by_stage
                        .entry(stage_idx)
                        .or_default()
                        .insert(slot);
                    slot
                } else {
                    let slot = *next_embedded;
                    *next_embedded += 1;
                    st.register_embedded_object_slot(stage_idx, key, slot);
                    slot
                };
                if obj.nested_runtime_slot.is_none() {
                    obj.nested_runtime_slot = Some(slot);
                }
                assign_children(obj, next_nested);
                restore_object_backend_after_load(ctx, st, true, stage_idx, slot, obj);
            }
        }

        if let Some(mut mwnds) = st.mwnd_lists.remove(&stage_idx) {
            for (mwnd_idx, mwnd) in mwnds.iter_mut().enumerate() {
                restore_embedded_list(
                    ctx,
                    st,
                    stage_idx,
                    mwnd_idx,
                    "button",
                    &mut mwnd.button_list,
                    &mut next_nested,
                    &mut next_embedded,
                );
                restore_embedded_list(
                    ctx,
                    st,
                    stage_idx,
                    mwnd_idx,
                    "face",
                    &mut mwnd.face_list,
                    &mut next_nested,
                    &mut next_embedded,
                );
                restore_embedded_list(
                    ctx,
                    st,
                    stage_idx,
                    mwnd_idx,
                    "object",
                    &mut mwnd.object_list,
                    &mut next_nested,
                    &mut next_embedded,
                );
            }
            st.mwnd_lists.insert(stage_idx, mwnds);
        }

        st.next_nested_object_slot.insert(stage_idx, next_nested);
        st.next_embedded_object_slot
            .insert(stage_idx, next_embedded);

        // Allocate template buttons only after reserving all saved object slots.
        let count = st.mwnd_lists.get(&stage_idx).map_or(0, Vec::len);
        for mwnd_idx in 0..count {
            let m = &mut st.mwnd_lists.get_mut(&stage_idx).unwrap()[mwnd_idx];
            if m.initialized_from_gameexe {
                continue;
            }
            let Some(waku_no) = m.msg_waku_no else {
                continue;
            };
            // Rust saves also contain unused, zero-filled MWND slots. Leave
            // those lazy so their first use still picks the Gameexe template.
            if waku_no == 0
                && m.window_size == Some((0, 0))
                && m.window_moji_cnt == Some((0, 0))
                && m.name_window_rect == (0, 0, 0, 0)
                && m.waku_file.is_empty()
                && m.filter_file.is_empty()
                && m.face_list.is_empty()
                && m.object_list.is_empty()
                && m.msg_text.is_empty()
                && !m.open
            {
                continue;
            }
            finish_mwnd_init(ctx, m, mwnd_idx);
            if let Some(waku) = usize::try_from(waku_no)
                .ok()
                .and_then(|idx| ctx.tables.waku_templates.get(idx))
                .cloned()
            {
                rebuild_mwnd_waku_template(ctx, st, stage_idx, mwnd_idx, &waku);
            } else {
                m.icon_no = -1;
                m.page_icon_no = -1;
            }
        }
    }
}

fn resolve_object_op(ids: &constants::RuntimeConstants, op: i32) -> ObjectOpKind {
    if ids.obj_init != 0 && op == ids.obj_init {
        return ObjectOpKind::Init;
    }
    if ids.obj_free != 0 && op == ids.obj_free {
        return ObjectOpKind::Free;
    }
    if ids.obj_init_param != 0 && op == ids.obj_init_param {
        return ObjectOpKind::InitParam;
    }
    if ids.obj_create != 0 && op == ids.obj_create {
        return ObjectOpKind::CreatePct;
    }
    if op == constants::OBJECT_CREATE_RECT {
        return ObjectOpKind::CreateRect;
    }
    if op == constants::elm_value::OBJECT_CREATE_STRING {
        return ObjectOpKind::CreateString;
    }
    if (ids.obj_create_copy_from != 0 && op == ids.obj_create_copy_from)
        || op == constants::elm_value::OBJECT_CREATE_COPY_FROM
    {
        return ObjectOpKind::CreateCopyFrom;
    }
    if ids.obj_set_pos != 0 && op == ids.obj_set_pos {
        return ObjectOpKind::SetPos;
    }
    if ids.obj_set_center != 0 && op == ids.obj_set_center {
        return ObjectOpKind::SetCenter;
    }
    if ids.obj_set_scale != 0 && op == ids.obj_set_scale {
        return ObjectOpKind::SetScale;
    }
    if ids.obj_set_rotate != 0 && op == ids.obj_set_rotate {
        return ObjectOpKind::SetRotate;
    }
    if ids.obj_set_clip != 0 && op == ids.obj_set_clip {
        return ObjectOpKind::SetClip;
    }
    if ids.obj_set_src_clip != 0 && op == ids.obj_set_src_clip {
        return ObjectOpKind::SetSrcClip;
    }
    if ids.obj_clear_button != 0 && op == ids.obj_clear_button {
        return ObjectOpKind::ClearButton;
    }
    if ids.obj_set_button != 0 && op == ids.obj_set_button {
        return ObjectOpKind::SetButton;
    }
    if ids.obj_set_button_group != 0 && op == ids.obj_set_button_group {
        return ObjectOpKind::SetButtonGroup;
    }
    ObjectOpKind::Unknown
}

#[cfg(test)]
mod image_size_tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let file = Self(
                std::env::temp_dir()
                    .join(format!("siglus-size-{}-{stamp}.g00", std::process::id())),
            );
            // Two synthetic type-2 cuts: small visible rectangles in larger
            // original canvases. No game resources are needed by this test.
            let mut raw = vec![0u8; 20];
            raw[0..4].copy_from_slice(&2u32.to_le_bytes());
            for (i, (width, original)) in [(2u16, (800i32, 1400i32)), (3, (1000, 1600))]
                .into_iter()
                .enumerate()
            {
                let mut cut = vec![0u8; 0x74 + 0x5c];
                cut[0] = 2;
                cut[2..4].copy_from_slice(&1u16.to_le_bytes());
                for (offset, value) in [
                    (4, 10i32),
                    (8, 20),
                    (12, i32::from(width)),
                    (16, 1),
                    (20, 11),
                    (24, 20),
                    (28, original.0),
                    (32, original.1),
                ] {
                    cut[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                }
                cut[0x74..0x76].copy_from_slice(&10u16.to_le_bytes());
                cut[0x76..0x78].copy_from_slice(&20u16.to_le_bytes());
                cut[0x78] = 1;
                cut[0x7a..0x7c].copy_from_slice(&width.to_le_bytes());
                cut[0x7c..0x7e].copy_from_slice(&1u16.to_le_bytes());
                cut.extend(vec![255; usize::from(width) * 4]);
                let offset = raw.len() as u32;
                raw[4 + i * 8..8 + i * 8].copy_from_slice(&offset.to_le_bytes());
                raw[8 + i * 8..12 + i * 8].copy_from_slice(&(cut.len() as u32).to_le_bytes());
                raw.extend(cut);
            }
            let mut packed = Vec::new();
            for chunk in raw.chunks(8) {
                packed.push(((1u16 << chunk.len()) - 1) as u8);
                packed.extend_from_slice(chunk);
            }
            let mut bytes = vec![2, 1, 0, 1, 0];
            bytes.extend_from_slice(&2u32.to_le_bytes());
            bytes.extend([0u8; 48]);
            bytes.extend_from_slice(&((packed.len() + 8) as u32).to_le_bytes());
            bytes.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            bytes.extend(packed);
            std::fs::write(&file.0, bytes).unwrap();
            file
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn event_getters_read_the_destination_while_rendering_interpolates() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut state = StageFormState::default();
        let mut stage = ObjectDispatchStage {
            backend_slot_base: 0,
            group_lists: &mut state.group_lists,
            rect_layers: &mut state.rect_layers,
            next_nested_object_slot: &mut state.next_nested_object_slot,
            embedded_tree: false,
        };
        let mut obj = ObjectState::default();
        for op in [
            ctx.ids.obj_patno,
            ctx.ids.obj_x,
            ctx.ids.obj_y,
            ctx.ids.obj_z,
            ctx.ids.obj_center_x,
            ctx.ids.obj_center_y,
            ctx.ids.obj_center_z,
            ctx.ids.obj_center_rep_x,
            ctx.ids.obj_center_rep_y,
            ctx.ids.obj_center_rep_z,
            ctx.ids.obj_scale_x,
            ctx.ids.obj_scale_y,
            ctx.ids.obj_scale_z,
            ctx.ids.obj_rotate_x,
            ctx.ids.obj_rotate_y,
            ctx.ids.obj_rotate_z,
            ctx.ids.obj_clip_left,
            ctx.ids.obj_clip_top,
            ctx.ids.obj_clip_right,
            ctx.ids.obj_clip_bottom,
            ctx.ids.obj_src_clip_left,
            ctx.ids.obj_src_clip_top,
            ctx.ids.obj_src_clip_right,
            ctx.ids.obj_src_clip_bottom,
            ctx.ids.obj_tr,
            ctx.ids.obj_mono,
            ctx.ids.obj_reverse,
            ctx.ids.obj_bright,
            ctx.ids.obj_dark,
            ctx.ids.obj_color_r,
            ctx.ids.obj_color_g,
            ctx.ids.obj_color_b,
            ctx.ids.obj_color_rate,
            ctx.ids.obj_color_add_r,
            ctx.ids.obj_color_add_g,
            ctx.ids.obj_color_add_b,
        ] {
            let target = ctx.ids.object_op_tables().prop_target(op);
            let event = obj.runtime.prop_events.get_mut(target).unwrap();
            event.set_value(0);
            event.set_event(100, 400, 0, 0, 0);
            event.tick(200);
            assert_eq!(event.get_total_value(), 50);
            assert!(dispatch_object_state_op(
                &mut ctx,
                &mut stage,
                0,
                0,
                &mut obj,
                op,
                &[],
                &[],
                Some(10),
                None,
                Some(0),
                &mut None
            ));
            assert_eq!(
                ctx.stack.pop().and_then(|v| v.as_i64()),
                Some(100),
                "property {op}"
            );
        }
    }

    fn query(ctx: &mut CommandContext, name: &str, op: i32, pat: Option<i64>) -> i64 {
        let mut obj = ObjectState::default();
        obj.object_type = 2;
        obj.file_name = Some(name.to_owned());
        query_object(ctx, &mut obj, op, pat)
    }

    fn query_object(
        ctx: &mut CommandContext,
        obj: &mut ObjectState,
        op: i32,
        pat: Option<i64>,
    ) -> i64 {
        let mut state = StageFormState::default();
        let mut stage = ObjectDispatchStage {
            backend_slot_base: 0,
            group_lists: &mut state.group_lists,
            rect_layers: &mut state.rect_layers,
            next_nested_object_slot: &mut state.next_nested_object_slot,
            embedded_tree: false,
        };
        let args = pat.map(Value::Int).into_iter().collect::<Vec<_>>();
        assert!(dispatch_object_state_op(
            ctx,
            &mut stage,
            0,
            0,
            obj,
            op,
            &[],
            &args,
            Some(10),
            None,
            Some(i64::from(pat.is_some())),
            &mut None
        ));
        match ctx.stack.pop() {
            Some(Value::Int(value)) => value,
            other => panic!("unexpected size result: {other:?}"),
        }
    }

    #[test]
    fn size_queries_distinguish_solid_rectangles_captures_and_emote() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let (x, y) = (ctx.ids.obj_get_size_x, ctx.ids.obj_get_size_y);
        let mut obj = ObjectState::default();
        obj.backend = ObjectBackend::Rect {
            layer_id: 0,
            sprite_id: 0,
            width: 64,
            height: 32,
        };
        obj.object_type = 1;
        assert_eq!(query_object(&mut ctx, &mut obj, x, None), 0);
        for ty in [8, 10, 11] {
            obj.object_type = ty;
            assert_eq!(query_object(&mut ctx, &mut obj, x, None), 64);
            assert_eq!(query_object(&mut ctx, &mut obj, y, Some(0)), 32);
            assert_eq!(query_object(&mut ctx, &mut obj, x, Some(1)), 0);
        }
        obj.object_type = 12;
        obj.emote.width = 128;
        obj.emote.height = 256;
        assert_eq!(query_object(&mut ctx, &mut obj, x, Some(-1)), 128);
        assert_eq!(query_object(&mut ctx, &mut obj, y, None), 256);
    }

    #[test]
    fn composed_object_size_uses_base_canvas_and_preserves_cut_geometry() {
        let fixture = Fixture::new();
        let name = fixture.0.to_str().unwrap();
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let x = ctx.ids.obj_get_size_x;
        let y = ctx.ids.obj_get_size_y;
        assert_eq!(query(&mut ctx, name, x, None), 800);
        assert_eq!(query(&mut ctx, name, x, Some(-1)), 0);
        assert_eq!(query(&mut ctx, name, y, Some(1)), 1600);
        let descriptor = format!("{name}(0,0,1)|{name}(0,0,0)");
        assert_eq!(query(&mut ctx, &descriptor, x, None), 1000);
        assert_eq!(query(&mut ctx, &descriptor, y, None), 1600);
        let id = ctx.images.load_g00(&descriptor, 0).unwrap();
        assert_eq!(ctx.images.original_size(&id), Some((1000, 1600)));
        let image = ctx.images.get(&id).unwrap();
        assert_eq!(
            (image.width, image.height, image.center_x, image.center_y),
            (3, 1, 1, 0)
        );
        let count = ctx.ids.obj_get_pat_cnt;
        assert_eq!(query(&mut ctx, &descriptor, count, None), 1);
        assert_eq!(sample_image_component(&ctx, &id, -1, 0, 3), 255);
        assert_eq!(sample_image_component(&ctx, &id, -2, 0, 3), 0);
        assert_eq!(sample_image_component(&ctx, &id, i64::MAX, 0, 3), 0);
        assert_eq!(query(&mut ctx, &descriptor, y, Some(0)), 1600);
        assert_eq!(query(&mut ctx, &descriptor, y, Some(1)), 0);
        assert_eq!(query(&mut ctx, &format!("(5,7)|{name}(0,0,0)"), y, None), 7);
    }
}

struct ObjectDispatchStage<'a> {
    backend_slot_base: usize,
    group_lists: &'a mut HashMap<i64, Vec<GroupState>>,
    rect_layers: &'a mut HashMap<i64, LayerId>,
    next_nested_object_slot: &'a mut HashMap<i64, usize>,
    /// True when this dispatch belongs to an MWND/BTNSELITEM-owned object tree.
    /// Ordinary OBJECT.CHILD descendants are not embedded and must retain their
    /// standalone Gfx backing; embedded descendants inherit this flag.
    embedded_tree: bool,
}

impl ObjectDispatchStage<'_> {
    fn nested_object_slot(&mut self, stage_idx: i64, obj: &mut ObjectState) -> usize {
        nested_object_slot_with_state(
            self.backend_slot_base,
            &mut *self.next_nested_object_slot,
            stage_idx,
            obj,
        )
    }

    fn ensure_group(&mut self, stage_idx: i64, group_idx: usize) {
        ensure_group_in_list(&mut *self.group_lists, stage_idx, group_idx);
    }

    fn ensure_rect_layer(&mut self, ctx: &mut CommandContext, stage_idx: i64) -> usize {
        ensure_rect_layer_in_map(ctx, &mut *self.rect_layers, stage_idx)
    }
}

fn object_child_tail_to_clone(
    ctx: &CommandContext,
    obj: &ObjectState,
    tail: &[i32],
) -> Option<ObjectState> {
    if tail.len() < 2
        || !(tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
    {
        return None;
    }
    let child_idx = tail[1].max(0) as usize;
    let child = obj.runtime.child_objects.get(child_idx)?;
    if tail.len() == 2 {
        return Some(child.clone());
    }
    object_op_tail_to_clone(ctx, child, tail[2], &tail[3..])
}

fn object_op_tail_to_clone(
    ctx: &CommandContext,
    obj: &ObjectState,
    op: i32,
    tail: &[i32],
) -> Option<ObjectState> {
    if op == crate::runtime::forms::codes::elm_value::OBJECT_CHILD {
        return object_child_tail_to_clone(ctx, obj, tail);
    }
    if tail.is_empty() {
        return Some(obj.clone());
    }
    None
}

fn object_list_tail_to_clone(
    ctx: &CommandContext,
    list: &[ObjectState],
    tail: &[i32],
) -> Option<ObjectState> {
    if tail.len() < 2
        || !(tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
    {
        return None;
    }
    let idx = tail[1].max(0) as usize;
    let obj = list.get(idx)?;
    if tail.len() == 2 {
        return Some(obj.clone());
    }
    object_op_tail_to_clone(ctx, obj, tail[2], &tail[3..])
}

fn embedded_object_list_for_selector<'a>(
    ctx: &CommandContext,
    st: &'a StageFormState,
    stage: i64,
    child: i32,
    idx: i64,
    op: i32,
) -> Option<&'a Vec<ObjectState>> {
    if idx < 0 {
        return None;
    }
    if child == crate::runtime::forms::codes::STAGE_ELM_MWND {
        let m = st
            .mwnd_lists
            .get(&stage)
            .and_then(|list| list.get(idx as usize))?;
        if op == crate::runtime::forms::codes::elm_value::MWND_BUTTON {
            return Some(&m.button_list);
        }
        if op == crate::runtime::forms::codes::elm_value::MWND_FACE {
            return Some(&m.face_list);
        }
        if op == crate::runtime::forms::codes::elm_value::MWND_OBJECT {
            return Some(&m.object_list);
        }
    }
    if child == crate::runtime::forms::codes::STAGE_ELM_BTNSELITEM
        && op == crate::runtime::forms::codes::ELM_BTNSELITEM_OBJECT
    {
        return st
            .btnselitem_lists
            .get(&stage)
            .and_then(|list| list.get(idx as usize))
            .map(|item| &item.object_list);
    }
    let _ = ctx;
    None
}

fn clone_object_from_element(
    ctx: &CommandContext,
    st: &StageFormState,
    element: &[i32],
) -> Option<ObjectState> {
    let translated_excall = super::excall::translate_stage_element(ctx, element);
    let (src_form_id, normalized): (u32, &[i32]) =
        if let Some((form_id, ref translated)) = translated_excall {
            (form_id, translated.as_slice())
        } else if !element.is_empty() && is_stage_form_id(ctx, element[0]) {
            (stage_storage_form_id(ctx, element[0]), element)
        } else {
            return None;
        };
    let src_st = if src_form_id == current_stage_form_id(ctx) {
        st
    } else {
        ctx.globals.stage_forms.get(&src_form_id)?
    };
    let stage_object = if ctx.ids.stage_elm_object != 0 {
        ctx.ids.stage_elm_object
    } else {
        crate::runtime::forms::codes::STAGE_ELM_OBJECT
    };
    match parse_target(ctx, normalized)? {
        StageTarget::ChildItemRef {
            stage,
            child,
            idx: idx @ 0..,
        } if child == stage_object => src_st
            .object_lists
            .get(&stage)
            .and_then(|list| list.get(idx as usize))
            .cloned(),
        StageTarget::ChildItemOp {
            stage,
            child,
            idx: idx @ 0..,
            op,
            tail,
        } if child == stage_object => {
            let base = src_st
                .object_lists
                .get(&stage)
                .and_then(|list| list.get(idx as usize))?;
            object_op_tail_to_clone(ctx, base, op as i32, &tail)
        }
        StageTarget::ChildItemOp {
            stage,
            child,
            idx,
            op,
            tail,
        } => {
            let list =
                embedded_object_list_for_selector(ctx, src_st, stage, child, idx, op as i32)?;
            object_list_tail_to_clone(ctx, list, &tail)
        }
        _ => None,
    }
}

fn is_object_create_copy_op(ctx: &CommandContext, op: i32) -> bool {
    (ctx.ids.obj_create_copy_from != 0 && op == ctx.ids.obj_create_copy_from)
        || op == constants::elm_value::OBJECT_CREATE_COPY_FROM
}

fn object_op_chain_needs_source_snapshot(
    ctx: &CommandContext,
    op: i32,
    tail: &[i32],
    al_id: Option<i64>,
    rhs: Option<&Value>,
    script_args: &[Value],
) -> bool {
    if is_object_create_copy_op(ctx, op) {
        return rhs.is_none()
            && script_args.len() == 1
            && matches!(script_args.first(), Some(Value::Element(_)));
    }

    if op != crate::runtime::forms::codes::elm_value::OBJECT_CHILD {
        return false;
    }

    if tail.len() == 2
        && (tail[0] == -1
            || tail[0] == ctx.ids.elm_array
            || tail[0] == crate::runtime::forms::codes::ELM_ARRAY)
        && al_id == Some(1)
    {
        return matches!(rhs.or_else(|| script_args.first()), Some(Value::Element(_)));
    }

    if tail.len() >= 3
        && (tail[0] == -1
            || tail[0] == ctx.ids.elm_array
            || tail[0] == crate::runtime::forms::codes::ELM_ARRAY)
    {
        return object_op_chain_needs_source_snapshot(
            ctx,
            tail[2],
            &tail[3..],
            al_id,
            rhs,
            script_args,
        );
    }

    false
}

fn dispatch_object_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    obj_idx: i64,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    ret_form: Option<i64>,
    rhs: Option<&Value>,
    al_id: Option<i64>,
) -> bool {
    if obj_idx < 0 {
        push_ok(ctx, ret_form);
        return true;
    }
    let obj_u = obj_idx as usize;

    if !ensure_object_for_access(ctx, st, stage_idx, obj_u) {
        // Strict out-of-range: return default based on ret_form if present.
        match ret_form {
            Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
            None => ctx.stack.push(Value::Int(0)),
        }
        return true;
    }

    // Original cmd_object.cpp resolves the C_elm_object pointer first, then
    // makes every operation on a disabled slot a no-op through
    // `if (!p_obj->is_use())`.  is_use() is the immutable slot definition,
    // never the mutable object payload/runtime state.
    if !stage_object_slot_use_at(ctx, st, stage_idx, obj_u) {
        match ret_form {
            Some(rf) => ctx.stack.push(default_for_ret_form(rf)),
            None => ctx.stack.push(Value::Int(0)),
        }
        return true;
    }

    let current_runtime_slot = st
        .object_lists
        .get(&stage_idx)
        .and_then(|list| list.get(obj_u))
        .map(|obj| obj.runtime_slot_or(obj_u))
        .unwrap_or(obj_u);
    ctx.globals.current_stage_object = Some((stage_idx, current_runtime_slot));
    let embedded_tree = st.is_embedded_object_slot(stage_idx, current_runtime_slot);

    // C++ passes C_elm_object* directly.  Resolve COPY_FROM/CHILD assignment
    // sources before borrowing the destination object so the destination can
    // stay in-place for the entire dispatch.
    let mut source_snapshot =
        if object_op_chain_needs_source_snapshot(ctx, op, tail, al_id, rhs, script_args) {
            rhs.or_else(|| script_args.first()).and_then(|v| match v {
                Value::Element(e) => clone_object_from_element(ctx, st, e),
                _ => None,
            })
        } else {
            None
        };

    let StageFormState {
        backend_slot_base,
        group_lists,
        object_lists,
        rect_layers,
        next_nested_object_slot,
        ..
    } = st;

    let obj = &mut object_lists
        .get_mut(&stage_idx)
        .expect("stage object list exists after ensure_object_for_access")[obj_u];
    let mut stage = ObjectDispatchStage {
        backend_slot_base: *backend_slot_base,
        group_lists,
        rect_layers,
        next_nested_object_slot,
        embedded_tree,
    };

    dispatch_object_state_op(
        ctx,
        &mut stage,
        stage_idx,
        obj_u,
        obj,
        op,
        tail,
        script_args,
        ret_form,
        rhs,
        al_id,
        &mut source_snapshot,
    )
}

fn split_object_frame_action_chain(
    element: &[i32],
    op: i32,
    tail: &[i32],
    frame_action_ch_op: i32,
    elm_array: i32,
) -> (Vec<i32>, Option<Vec<i32>>) {
    if element.is_empty() {
        return (Vec::new(), None);
    }

    // `tail` is the suffix after the OBJECT operation selected by parse_target().
    // Recover that operation by its structural position, never by searching for its
    // numeric value.  Object/list indices are ordinary integers and may legally be
    // identical to an OBJECT opcode (for example OBJECT[115].FRAME_ACTION_CH).
    let Some(op_pos) = element.len().checked_sub(tail.len().saturating_add(1)) else {
        return (Vec::new(), None);
    };
    if element.get(op_pos).copied() != Some(op) {
        panic!(
            "invalid FRAME_ACTION element chain: op={} tail={:?} element={:?} expected_op_pos={}",
            op, tail, element, op_pos
        );
    }

    let mut frame_action_end = op_pos + 1;
    if op == frame_action_ch_op
        && tail.len() >= 2
        && (tail[0] == elm_array || tail[0] == crate::runtime::forms::codes::ELM_ARRAY)
    {
        // A channel entry's element is OBJECT.FRAME_ACTION_CH[index].  Keep the
        // ELM_ARRAY/index pair as part of the frame-action element, while m_target
        // remains the complete owning OBJECT element, matching C_elm_object::init().
        frame_action_end += 2;
    }

    let frame_action_chain = element[..frame_action_end].to_vec();
    let object_chain = (op_pos > 0).then(|| element[..op_pos].to_vec());
    (frame_action_chain, object_chain)
}

#[test]
fn script_reads_stored_position_while_rendering_interpolates() {
    let mut ctx = CommandContext::new(std::env::temp_dir().join("siglus-object-position-read"));
    let mut state = StageFormState::default();
    let mut stage = ObjectDispatchStage {
        backend_slot_base: 0,
        group_lists: &mut state.group_lists,
        rect_layers: &mut state.rect_layers,
        next_nested_object_slot: &mut state.next_nested_object_slot,
        embedded_tree: false,
    };
    let mut obj = ObjectState::default();
    for (op, event_op) in [
        (ctx.ids.obj_x, ctx.ids.obj_x_eve),
        (ctx.ids.obj_y, ctx.ids.obj_y_eve),
        (ctx.ids.obj_z, ctx.ids.obj_z_eve),
    ] {
        obj.set_int_prop(&ctx.ids, op, 0);
        obj.int_event_by_op_mut(&ctx.ids, event_op)
            .unwrap()
            .set_event(640, 400, 0, 0, 0);
        for (dt, expected) in [(0, 0), (200, 320), (200, 640)] {
            let event = obj.int_event_by_op_mut(&ctx.ids, event_op).unwrap();
            event.update_time(dt, dt);
            event.frame();
            assert!(dispatch_object_state_op(
                &mut ctx,
                &mut stage,
                1,
                0,
                &mut obj,
                op,
                &[],
                &[],
                Some(10),
                None,
                Some(0),
                &mut None,
            ));
            assert!(matches!(ctx.stack.pop(), Some(Value::Int(640))));
            assert_eq!(obj.get_int_prop(&ctx.ids, op), expected);
        }
    }
}

#[cfg(test)]
mod frame_action_chain_tests {
    use super::split_object_frame_action_chain;

    #[test]
    fn frame_action_ch_does_not_confuse_object_index_with_opcode() {
        let element = [38, 2, -1, 115, 115, -1, 0, 1];
        let tail = [-1, 0, 1];

        let (frame_action, object) = split_object_frame_action_chain(&element, 115, &tail, 115, -1);

        assert_eq!(frame_action, vec![38, 2, -1, 115, 115, -1, 0]);
        assert_eq!(object, Some(vec![38, 2, -1, 115]));
    }

    #[test]
    fn frame_action_does_not_confuse_object_index_with_opcode() {
        let element = [38, 2, -1, 114, 114, 1];
        let tail = [1];

        let (frame_action, object) = split_object_frame_action_chain(&element, 114, &tail, 115, -1);

        assert_eq!(frame_action, vec![38, 2, -1, 114, 114]);
        assert_eq!(object, Some(vec![38, 2, -1, 114]));
    }
}

fn dispatch_object_state_op(
    ctx: &mut CommandContext,
    stage: &mut ObjectDispatchStage<'_>,
    stage_idx: i64,
    obj_u: usize,
    obj: &mut ObjectState,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    ret_form: Option<i64>,
    rhs: Option<&Value>,
    al_id: Option<i64>,
    source_snapshot: &mut Option<ObjectState>,
) -> bool {
    if sg_mwnd_object_trace_enabled()
        && (op == crate::runtime::forms::codes::elm_value::OBJECT_CHILD
            || op == constants::elm_value::OBJECT_CREATE
            || op == constants::OBJECT_CREATE_RECT
            || op == constants::elm_value::OBJECT_CREATE_STRING
            || op == ctx.ids.obj_set_pos
            || op == ctx.ids.obj_x
            || op == ctx.ids.obj_y
            || op == ctx.ids.obj_disp
            || op == ctx.ids.obj_tr
            || op == ctx.ids.obj_frame_action
            || op == ctx.ids.obj_frame_action_ch)
    {
        sg_mwnd_object_trace!(
            "object_op enter stage={} obj={} op={} tail={:?} al_id={:?} ret_form={:?} args={:?} rhs={:?} current_chain={:?} current_stage_object={:?}",
            stage_idx,
            obj_u,
            op,
            tail,
            al_id,
            ret_form,
            script_args,
            rhs,
            ctx.globals.current_object_chain,
            ctx.globals.current_stage_object
        );
    }
    if trace_object_slot_enabled(obj_u) {
        eprintln!(
            "[SG_TRACE_OBJECT] stage={} obj={} op={} tail={:?} al_id={:?} args={:?} rhs={:?}",
            stage_idx, obj_u, op, tail, al_id, script_args, rhs
        );
    }

    let obj_runtime_slot = obj.runtime_slot_or(obj_u);

    fn split_frame_action_chain(
        ctx: &CommandContext,
        op: i32,
        tail: &[i32],
    ) -> (Vec<i32>, Option<Vec<i32>>) {
        let element = ctx
            .vm_call
            .as_ref()
            .map(|m| m.element.as_slice())
            .unwrap_or_default();
        split_object_frame_action_chain(
            element,
            op,
            tail,
            ctx.ids.obj_frame_action_ch,
            ctx.ids.elm_array,
        )
    }

    fn queue_finish(
        ctx: &mut CommandContext,
        fa: &ObjectFrameActionState,
        frame_action_chain: Vec<i32>,
        object_chain: Option<Vec<i32>>,
        reinit_after_finish: bool,
    ) {
        if fa.cmd_name.is_empty() {
            return;
        }
        ctx.globals
            .pending_frame_action_finishes
            .push(PendingFrameActionFinish {
                frame_action_chain,
                object_chain,
                snapshot: fa.clone(),
                reinit_after_finish,
                scn_name: fa.scn_name.clone(),
                cmd_name: fa.cmd_name.clone(),
                end_time: fa.end_time,
                args: fa.args.clone(),
            });
    }

    fn frame_action_set_from_args(
        ctx: &CommandContext,
        fa: &mut ObjectFrameActionState,
        script_args: &[Value],
        real_time_flag: bool,
    ) {
        fa.end_time = script_args.first().and_then(as_i64).unwrap_or(0);
        fa.cmd_name = script_args
            .get(1)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        fa.scn_name = ctx.current_scene_name.clone().unwrap_or_default();
        fa.real_time_flag = real_time_flag;
        fa.end_flag = false;
        fa.counter.reset();
        if real_time_flag {
            fa.counter.start_real();
        } else {
            fa.counter.start();
        }
        fa.args = script_args.iter().skip(2).cloned().collect();
    }

    fn dispatch_object_frame_action(
        ctx: &mut CommandContext,
        fa: &mut ObjectFrameActionState,
        frame_action_chain: Vec<i32>,
        object_chain: Option<Vec<i32>>,
        tail: &[i32],
        script_args: &[Value],
        rhs: Option<&Value>,
        owner: CounterOwner,
        ret_form: Option<i64>,
    ) -> bool {
        if tail.is_empty() {
            push_ok(ctx, ret_form);
            return true;
        }

        match tail[0] {
            crate::runtime::constants::FRAMEACTION_COUNTER => super::counter::dispatch_one(
                &mut fa.counter,
                owner,
                &tail[1..],
                script_args,
                rhs.and_then(as_i64),
                &mut ctx.wait,
                &mut ctx.stack,
            ),
            crate::runtime::constants::FRAMEACTION_START => {
                queue_finish(
                    ctx,
                    fa,
                    frame_action_chain.clone(),
                    object_chain.clone(),
                    false,
                );
                frame_action_set_from_args(ctx, fa, script_args, false);
                push_ok(ctx, ret_form);
                true
            }
            crate::runtime::constants::FRAMEACTION_END => {
                queue_finish(
                    ctx,
                    fa,
                    frame_action_chain.clone(),
                    object_chain.clone(),
                    true,
                );
                fa.reinit_without_finish();
                push_ok(ctx, ret_form);
                true
            }
            crate::runtime::constants::FRAMEACTION_START_REAL => {
                queue_finish(
                    ctx,
                    fa,
                    frame_action_chain.clone(),
                    object_chain.clone(),
                    false,
                );
                frame_action_set_from_args(ctx, fa, script_args, true);
                push_ok(ctx, ret_form);
                true
            }
            crate::runtime::constants::FRAMEACTION_IS_END_ACTION => {
                ctx.stack.push(Value::Int(if fa.end_flag { 1 } else { 0 }));
                true
            }
            _ => false,
        }
    }

    if is_object_create_copy_op(ctx, op) {
        if let Some(mut src) = source_snapshot.take() {
            // Original C++ does p_obj->reinit(true) before p_obj->copy(src, false).
            // Clear the destination tree first, then copy source state and rebuild all
            // renderer-side resources for the destination object tree.
            let dst_nested_runtime_slot = obj.nested_runtime_slot;
            let dst_backend_runtime_slot = obj.backend_runtime_slot;
            object_clear_backend_recursive(ctx, obj, stage_idx, obj_runtime_slot);
            src.backend_runtime_slot = dst_backend_runtime_slot;
            // C_elm_object::copy recurses into CHILD and applies the same
            // Emote Clone()+fresh-render-target behavior to every Emote node.
            src.clone_emote_players_for_object_tree();
            assign_copy_runtime_slots_with_state(
                stage.backend_slot_base,
                &mut *stage.next_nested_object_slot,
                stage_idx,
                &mut src,
                dst_nested_runtime_slot,
            );
            let embedded_tree = stage.embedded_tree;
            duplicate_object_tree_backends_for_copy_with_layers(
                ctx,
                &mut *stage.rect_layers,
                embedded_tree,
                stage_idx,
                &mut src,
                obj_runtime_slot,
            );
            src.used = true;
            *obj = src;
            refresh_emote_sprite(ctx, obj);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_frame_action != 0 && op == ctx.ids.obj_frame_action {
        let (frame_action_chain, object_chain) = split_frame_action_chain(ctx, op, tail);
        if dispatch_object_frame_action(
            ctx,
            &mut obj.frame_action,
            frame_action_chain,
            object_chain,
            tail,
            script_args,
            rhs,
            CounterOwner::Object {
                stage_form_id: current_stage_form_id(ctx),
                stage_idx,
                runtime_slot: obj_runtime_slot,
                channel: None,
            },
            ret_form,
        ) {
            return true;
        }
    }

    if ctx.ids.obj_frame_action_ch != 0 && op == ctx.ids.obj_frame_action_ch {
        if tail.len() >= 2 && (tail[0] == ctx.ids.elm_array || tail[0] == -1) {
            let idx = tail[1].max(0) as usize;
            if obj.frame_action_ch.len() <= idx {
                obj.frame_action_ch
                    .resize_with(idx + 1, ObjectFrameActionState::default);
            }
            let (frame_action_chain, object_chain) = split_frame_action_chain(ctx, op, tail);
            if dispatch_object_frame_action(
                ctx,
                &mut obj.frame_action_ch[idx],
                frame_action_chain,
                object_chain,
                &tail[2..],
                script_args,
                rhs,
                CounterOwner::Object {
                    stage_form_id: current_stage_form_id(ctx),
                    stage_idx,
                    runtime_slot: obj_runtime_slot,
                    channel: Some(idx),
                },
                ret_form,
            ) {
                return true;
            }
        } else if tail.len() == 1 {
            match tail[0] {
                1 => {
                    let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
                    obj.frame_action_ch
                        .resize_with(n, ObjectFrameActionState::default);
                    push_ok(ctx, ret_form);
                    return true;
                }
                2 => {
                    ctx.stack.push(Value::Int(obj.frame_action_ch.len() as i64));
                    return true;
                }
                _ => {}
            }
        }
    }

    if op == crate::runtime::forms::codes::elm_value::OBJECT_CHILD {
        obj.used = true;
        if !obj.has_int_prop(ctx.ids.obj_disp) {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, 1);
        }
        if tail.len() == 2 && (tail[0] == -1 || tail[0] == ctx.ids.elm_array) {
            let child_idx = tail[1].max(0) as usize;
            if obj.runtime.child_objects.len() <= child_idx {
                obj.runtime
                    .child_objects
                    .resize_with(child_idx + 1, ObjectState::default);
            }
            let slot =
                stage.nested_object_slot(stage_idx, &mut obj.runtime.child_objects[child_idx]);
            if !obj.runtime.child_objects[child_idx].has_int_prop(ctx.ids.obj_disp) {
                obj.runtime.child_objects[child_idx].set_int_prop(&ctx.ids, ctx.ids.obj_disp, 1);
            }
            obj.runtime.child_objects[child_idx].used = true;

            let mut element_chain = ctx.globals.current_object_chain.clone().unwrap_or_else(|| {
                vec![
                    current_stage_form_id(ctx) as i32,
                    ctx.ids.elm_array,
                    stage_idx as i32,
                    ctx.ids.stage_elm_object,
                    ctx.ids.elm_array,
                    obj_u as i32,
                ]
            });
            element_chain.push(crate::runtime::forms::codes::elm_value::OBJECT_CHILD);
            element_chain.push(ctx.ids.elm_array);
            element_chain.push(child_idx as i32);

            ctx.globals.current_object_chain = Some(element_chain.clone());
            ctx.globals.current_stage_object = Some((stage_idx, slot));

            if al_id == Some(1) {
                if let Some(mut copied) = source_snapshot.take() {
                    let rebuild = copied.requires_independent_playback();
                    if rebuild
                        || obj.runtime.child_objects[child_idx].requires_independent_playback()
                    {
                        object_clear_backend_recursive(
                            ctx,
                            &mut obj.runtime.child_objects[child_idx],
                            stage_idx,
                            slot,
                        );
                    }
                    if rebuild {
                        copied.clone_emote_players_for_object_tree();
                        assign_copy_runtime_slots_with_state(
                            stage.backend_slot_base,
                            &mut *stage.next_nested_object_slot,
                            stage_idx,
                            &mut copied,
                            Some(slot),
                        );
                        let embedded_tree = stage.embedded_tree;
                        duplicate_object_tree_backends_for_copy_with_layers(
                            ctx,
                            &mut *stage.rect_layers,
                            embedded_tree,
                            stage_idx,
                            &mut copied,
                            slot,
                        );
                        copied.used = true;
                    } else {
                        copied.nested_runtime_slot = Some(slot);
                    }
                    obj.runtime.child_objects[child_idx] = copied;
                }
                push_ok(ctx, ret_form);
            } else {
                ctx.stack.push(Value::Element(element_chain));
            }
            return true;
        }
        if tail.len() >= 3
            && (tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
        {
            let child_idx = tail[1].max(0) as usize;
            let runtime_slot = {
                let list = &mut obj.runtime.child_objects;
                if list.len() <= child_idx {
                    list.resize_with(child_idx + 1, ObjectState::default);
                }
                stage.nested_object_slot(stage_idx, &mut list[child_idx])
            };

            // The original C++ recursively dispatches directly through the child
            // C_elm_object*.  Keep the embedded ObjectState in place and recurse on
            // it directly instead of swapping it through a top-level scratch slot.
            // The parent's chain is moved aside, not cloned: particle frame
            // actions address object children thousands of times a frame.
            let prev_chain = match ctx.globals.current_object_chain.as_deref() {
                Some(chain) => {
                    let mut prefix = ctx.int_vec_pool.take_copy(chain);
                    prefix.extend([
                        crate::runtime::forms::codes::elm_value::OBJECT_CHILD,
                        ctx.ids.elm_array,
                        child_idx as i32,
                    ]);
                    ctx.globals.current_object_chain.replace(prefix)
                }
                None => None,
            };
            let prev_stage_object = ctx.globals.current_stage_object;
            ctx.globals.current_stage_object = Some((stage_idx, runtime_slot));
            if sg_mwnd_object_trace_enabled() {
                let child = &obj.runtime.child_objects[child_idx];
                sg_mwnd_object_trace!(
                    "object_child dispatch enter parent_stage={} parent_obj={} child_idx={} child_runtime_slot={} child_op={} child_tail={:?} before_child used={} type={} backend={:?} file={} nested_slot={:?}",
                    stage_idx,
                    obj_u,
                    child_idx,
                    runtime_slot,
                    tail[2],
                    &tail[3..],
                    child.used,
                    child.object_type,
                    child.backend,
                    child.file_name.as_deref().unwrap_or("-"),
                    child.nested_runtime_slot
                );
            }
            let handled = {
                let child = &mut obj.runtime.child_objects[child_idx];
                dispatch_object_state_op(
                    ctx,
                    stage,
                    stage_idx,
                    obj_u,
                    child,
                    tail[2],
                    &tail[3..],
                    script_args,
                    ret_form,
                    rhs,
                    al_id,
                    source_snapshot,
                )
            };
            if sg_mwnd_object_trace_enabled() {
                sg_mwnd_object_trace!(
                    "object_child dispatch returned parent_stage={} parent_obj={} child_idx={} child_runtime_slot={} handled={} child_op={} child_tail={:?} current_chain={:?} current_stage_object={:?}",
                    stage_idx,
                    obj_u,
                    child_idx,
                    runtime_slot,
                    handled,
                    tail[2],
                    &tail[3..],
                    ctx.globals.current_object_chain,
                    ctx.globals.current_stage_object
                );
            }
            // The chain being replaced is recycled (see `IntVecPool`).
            if let Some(used) = std::mem::replace(&mut ctx.globals.current_object_chain, prev_chain)
            {
                ctx.int_vec_pool.give(used);
            }
            ctx.globals.current_stage_object = prev_stage_object;
            if handled {
                return true;
            }
        }
        if tail.len() == 1 {
            match tail[0] {
                3 => {
                    ctx.stack
                        .push(Value::Int(obj.runtime.child_objects.len() as i64));
                    return true;
                }
                4 => {
                    if let Some(n0) = script_args.first().and_then(as_i64) {
                        let n = n0.max(0) as usize;
                        let old_len = obj.runtime.child_objects.len();
                        if n < old_len {
                            clear_embedded_object_list_tail(
                                ctx,
                                &mut obj.runtime.child_objects,
                                stage_idx,
                                n,
                            );
                            obj.runtime.child_objects.truncate(n);
                        } else if n > old_len {
                            obj.runtime
                                .child_objects
                                .resize_with(n, ObjectState::default);
                        }
                        obj.used = true;
                    }
                    push_ok(ctx, ret_form);
                    return true;
                }
                _ => {}
            }
        }
    }

    if let Some(rep_list) = obj.rep_int_event_list_by_rep_op_mut(&ctx.ids, op) {
        let (arr_idx, t) = split_property_list_tail(ctx, tail, al_id, ret_form, rhs, script_args);

        if let Some(rep_idx) = arr_idx {
            if rep_idx < 0 {
                ctx.stack.push(Value::Int(0));
                return true;
            }
            let ri = rep_idx as usize;
            if rep_list.len() <= ri {
                rep_list.resize_with(ri + 1, || {
                    IntEvent::new(object_event_list_default(&ctx.ids, op))
                });
            }
            let ev = &mut rep_list[ri];
            if t.is_empty() {
                if let Some(Value::Int(v)) = rhs {
                    ev.set_value(*v as i32);
                    ctx.stack.push(Value::Int(0));
                } else {
                    ctx.stack.push(Value::Int(ev.get_value() as i64));
                }
                return true;
            }
            if dispatch_int_event_arg_slot(ctx, ev, t, script_args, rhs, al_id, ret_form).is_some()
            {
                return true;
            }
            if let Some(action) = dispatch_int_event_subop(ev, t[0], script_args, al_id) {
                if sg_debug_enabled_local() {
                    eprintln!(
                        "[SG_DEBUG][ANIM_SKIP_TRACE][STAGE] object_event_subop stage={} slot={} file=- op={} subop={} args={:?} action={:?} state=[{}]",
                        stage_idx,
                        obj_runtime_slot,
                        op,
                        t[0],
                        script_args,
                        match &action {
                            IntEventDispatchAction::Done => "Done",
                            IntEventDispatchAction::Wait { key_skip } =>
                                if *key_skip {
                                    "WaitKey"
                                } else {
                                    "Wait"
                                },
                        },
                        stage_event_state(ev)
                    );
                }
                match t[0] {
                    int_event_op::CHECK => {
                        ctx.stack
                            .push(Value::Int(if ev.check_event() { 1 } else { 0 }));
                    }
                    _ => match action {
                        IntEventDispatchAction::Done => ctx.stack.push(Value::Int(0)),
                        IntEventDispatchAction::Wait { key_skip } => {
                            if ev.check_event() {
                                ctx.wait.wait_object_event_list(
                                    current_stage_form_id(ctx),
                                    stage_idx,
                                    obj_runtime_slot,
                                    op,
                                    ri,
                                    key_skip,
                                    key_skip,
                                );
                                if !key_skip {
                                    push_ok(ctx, ret_form);
                                }
                            } else {
                                push_ok(ctx, ret_form);
                            }
                        }
                    },
                }
                return true;
            }
        } else if t.len() == 1 && t[0] == int_event_list_op::RESIZE {
            let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
            rep_list.resize_with(n, || IntEvent::new(object_event_list_default(&ctx.ids, op)));
            ctx.stack.push(Value::Int(0));
            return true;
        }

        if !t.is_empty() && t[0] == crate::runtime::constants::elm_value::INTLIST_CLEAR {
            let start = script_args.first().and_then(as_i64).unwrap_or(0);
            let end = script_args.get(1).and_then(as_i64).unwrap_or(start);
            let value = if al_id == Some(0) {
                0
            } else {
                script_args.get(2).and_then(as_i64).unwrap_or(0) as i32
            };
            for idx in start.min(end)..=start.max(end) {
                let ui = idx.max(0) as usize;
                if rep_list.len() <= ui {
                    rep_list.resize_with(ui + 1, || {
                        IntEvent::new(object_event_list_default(&ctx.ids, op))
                    });
                }
                rep_list[ui].set_value(value);
            }
            ctx.stack.push(Value::Int(0));
            return true;
        }
    }

    let is_obj_int_list = obj.int_list_by_op(&ctx.ids, op).is_some();
    let is_obj_int_event = obj.int_event_by_op(&ctx.ids, op).is_some();
    let is_obj_int_event_list = obj.int_event_list_by_op(&ctx.ids, op).is_some();

    let compact_size_alias_x = rhs.is_none()
        && tail.is_empty()
        && al_id == Some(1)
        && ctx.ids.obj_color_rate_eve != 0
        && op == ctx.ids.obj_color_rate_eve;
    let compact_size_alias_y = rhs.is_none()
        && tail.is_empty()
        && al_id == Some(1)
        && ctx.ids.obj_color_add_r_eve != 0
        && op == ctx.ids.obj_color_add_r_eve;

    let prefer_object_query_helper = rhs.is_none()
        && tail.is_empty()
        && ((ctx.ids.obj_get_pat_cnt != 0 && op == ctx.ids.obj_get_pat_cnt)
            || (ctx.ids.obj_get_size_x != 0 && op == ctx.ids.obj_get_size_x)
            || (ctx.ids.obj_get_size_y != 0 && op == ctx.ids.obj_get_size_y)
            || (ctx.ids.obj_get_size_z != 0 && op == ctx.ids.obj_get_size_z)
            || (ctx.ids.obj_get_pixel_color_r != 0 && op == ctx.ids.obj_get_pixel_color_r)
            || (ctx.ids.obj_get_pixel_color_g != 0 && op == ctx.ids.obj_get_pixel_color_g)
            || (ctx.ids.obj_get_pixel_color_b != 0 && op == ctx.ids.obj_get_pixel_color_b)
            || (ctx.ids.obj_get_pixel_color_a != 0 && op == ctx.ids.obj_get_pixel_color_a)
            || compact_size_alias_x
            || compact_size_alias_y);

    if !prefer_object_query_helper && (is_obj_int_list || is_obj_int_event || is_obj_int_event_list)
    {
        // Plain OBJECT.*_EVE properties are INTEVENT objects, not lists.
        // Their tail begins with the INTEVENT sub-operation, e.g.
        //   OBJECT.COLOR_RATE_EVE.SET(..., start := 10)
        // appears as tail [0, -1, 10]. Do not run the compact-list-index
        // heuristic here, otherwise sub-op 0 is misread as array index 0.
        let (int_list_width, list_tail) = if is_obj_int_list {
            match tail.first().copied() {
                Some(intlist_op::BIT) => (1_u32, &tail[1..]),
                Some(intlist_op::BIT2) => (2_u32, &tail[1..]),
                Some(intlist_op::BIT4) => (4_u32, &tail[1..]),
                Some(intlist_op::BIT8) => (8_u32, &tail[1..]),
                Some(intlist_op::BIT16) => (16_u32, &tail[1..]),
                _ => (32_u32, tail),
            }
        } else {
            (32_u32, tail)
        };
        let is_int_list_command = is_obj_int_list
            && list_tail.len() == 1
            && matches!(
                list_tail[0],
                intlist_op::INIT
                    | intlist_op::RESIZE
                    | intlist_op::GET_SIZE
                    | intlist_op::CLEAR
                    | intlist_op::SETS
            );
        let (arr_idx, t) = if is_int_list_command
            || (is_obj_int_event && !is_obj_int_list && !is_obj_int_event_list)
        {
            (None, list_tail)
        } else {
            split_property_list_tail(ctx, list_tail, al_id, ret_form, rhs, script_args)
        };

        if is_obj_int_list && arr_idx.is_none() && t.len() == 1 {
            match t[0] {
                intlist_op::INIT => {
                    if let Some(list) = obj.int_list_by_op_mut(&ctx.ids, op) {
                        list.clear();
                    }
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                intlist_op::RESIZE => {
                    if let Some(n0) = script_args.first().and_then(as_i64) {
                        let n = n0.max(0) as usize;
                        let default_value = if ctx.ids.obj_tr_rep != 0 && op == ctx.ids.obj_tr_rep {
                            255
                        } else {
                            0
                        };
                        if let Some(list) = obj.int_list_by_op_mut(&ctx.ids, op) {
                            list.resize(n, default_value);
                        }
                    }
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                intlist_op::GET_SIZE => {
                    let n = obj
                        .int_list_by_op(&ctx.ids, op)
                        .map(|v| int_list::logical_size(v.len(), int_list_width))
                        .unwrap_or(0);
                    ctx.stack.push(Value::Int(n));
                    return true;
                }
                intlist_op::CLEAR => {
                    let start = script_args.first().and_then(as_i64).unwrap_or(0);
                    let end = script_args.get(1).and_then(as_i64).unwrap_or(start);
                    let value = if al_id == Some(0) {
                        0
                    } else {
                        script_args.get(2).and_then(as_i64).unwrap_or(0)
                    };
                    if start <= end
                        && let Some(list) = obj.int_list_by_op_mut(&ctx.ids, op)
                    {
                        for index in start..=end {
                            int_list::bit_set(
                                op as u32,
                                list.as_mut_slice(),
                                int_list_width,
                                index,
                                value,
                            );
                        }
                    }
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                intlist_op::SETS => {
                    let start = script_args.first().and_then(as_i64).unwrap_or(0);
                    if let Some(list) = obj.int_list_by_op_mut(&ctx.ids, op) {
                        for (offset, value) in script_args.iter().skip(1).enumerate() {
                            let Some(index) = start.checked_add(offset as i64) else {
                                break;
                            };
                            int_list::bit_set(
                                op as u32,
                                list.as_mut_slice(),
                                int_list_width,
                                index,
                                value.as_i64().unwrap_or(0),
                            );
                        }
                    }
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                _ => {}
            }
        }

        if is_obj_int_event_list
            && arr_idx.is_none()
            && t.len() == 1
            && t[0] == int_event_list_op::RESIZE
            && script_args.len() == 1
        {
            if let Some(n0) = script_args.first().and_then(as_i64) {
                let n = n0.max(0) as usize;
                if let Some(list) = obj.int_event_list_by_op_mut(&ctx.ids, op) {
                    list.resize_with(n, || IntEvent::new(object_event_list_default(&ctx.ids, op)));
                }
            }
            ctx.stack.push(Value::Int(0));
            return true;
        }

        if arr_idx.is_none() && t.is_empty() {
            if is_obj_int_event_list {
                let ent = obj.int_event_list_by_op_mut(&ctx.ids, op).unwrap();
                if ent.is_empty() {
                    ent.push(IntEvent::new(object_event_list_default(&ctx.ids, op)));
                }
                let ev = &mut ent[0];
                if let Some(Value::Int(v)) = rhs {
                    ev.set_value(*v as i32);
                    ctx.stack.push(Value::Int(0));
                } else {
                    ctx.stack.push(Value::Int(ev.get_value() as i64));
                }
                return true;
            }
            if is_obj_int_list {
                let ent = obj.int_list_by_op_mut(&ctx.ids, op).unwrap();
                if ent.is_empty() {
                    ent.push(0);
                }
                if let Some(Value::Int(v)) = rhs {
                    ent[0] = *v;
                    ctx.stack.push(Value::Int(0));
                } else {
                    ctx.stack.push(Value::Int(ent[0]));
                }
                return true;
            }
        }

        let arr_idx = if arr_idx.is_none()
            && is_obj_int_list
            && ctx.ids.obj_f != 0
            && op == ctx.ids.obj_f
            && t.is_empty()
        {
            Some(0)
        } else {
            arr_idx
        };

        if let Some(rep_idx) = arr_idx {
            if rep_idx < 0 {
                ctx.stack.push(Value::Int(0));
                return true;
            }
            let ri = rep_idx as usize;

            if is_obj_int_event_list {
                let ent = obj.int_event_list_by_op_mut(&ctx.ids, op).unwrap();
                if ent.len() <= ri {
                    ent.resize_with(ri + 1, || {
                        IntEvent::new(object_event_list_default(&ctx.ids, op))
                    });
                }
                let ev = &mut ent[ri];
                if t.is_empty() {
                    if let Some(Value::Int(v)) = rhs {
                        ev.set_value(*v as i32);
                        ctx.stack.push(Value::Int(0));
                    } else {
                        ctx.stack.push(Value::Int(ev.get_value() as i64));
                    }
                    return true;
                }
                if dispatch_int_event_arg_slot(ctx, ev, t, script_args, rhs, al_id, ret_form)
                    .is_some()
                {
                    return true;
                }
                if let Some(action) = dispatch_int_event_subop(ev, t[0], script_args, al_id) {
                    if sg_debug_enabled_local() {
                        eprintln!(
                            "[SG_DEBUG][ANIM_SKIP_TRACE][STAGE] object_event_subop stage={} slot={} file=- op={} subop={} args={:?} action={:?} state=[{}]",
                            stage_idx,
                            obj_runtime_slot,
                            op,
                            t[0],
                            script_args,
                            match &action {
                                IntEventDispatchAction::Done => "Done",
                                IntEventDispatchAction::Wait { key_skip } =>
                                    if *key_skip {
                                        "WaitKey"
                                    } else {
                                        "Wait"
                                    },
                            },
                            stage_event_state(ev)
                        );
                    }
                    match t[0] {
                        int_event_op::CHECK => {
                            ctx.stack
                                .push(Value::Int(if ev.check_event() { 1 } else { 0 }));
                        }
                        _ => match action {
                            IntEventDispatchAction::Done => ctx.stack.push(Value::Int(0)),
                            IntEventDispatchAction::Wait { key_skip } => {
                                if ev.check_event() {
                                    ctx.wait.wait_object_event_list(
                                        current_stage_form_id(ctx),
                                        stage_idx,
                                        obj_runtime_slot,
                                        op,
                                        ri,
                                        key_skip,
                                        key_skip,
                                    );
                                    if !key_skip {
                                        push_ok(ctx, ret_form);
                                    }
                                } else {
                                    push_ok(ctx, ret_form);
                                }
                            }
                        },
                    }
                    return true;
                }
            }

            if is_obj_int_list {
                let ent = obj.int_list_by_op_mut(&ctx.ids, op).unwrap();
                if let Some(Value::Int(v)) = rhs {
                    int_list::bit_set(op as u32, ent.as_mut_slice(), int_list_width, rep_idx, *v);
                    ctx.stack.push(Value::Int(0));
                } else {
                    let value =
                        int_list::bit_get(op as u32, ent.as_slice(), int_list_width, rep_idx);
                    ctx.stack.push(Value::Int(value));
                }
                return true;
            }
        }

        if arr_idx.is_none() && is_obj_int_event {
            let config_event_trace_target = config_tr_write_trace_object(obj_u, obj);
            let config_event_file = config_tr_file_label(obj).to_string();
            let config_event_base_disp = obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp);
            let config_event_base_tr = obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr);
            let config_event_base_alpha = obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha);
            let ev = obj.int_event_by_op_mut(&ctx.ids, op).unwrap();
            if t.is_empty() {
                if let Some(Value::Int(v)) = rhs {
                    ev.set_value(*v as i32);
                    ctx.stack.push(Value::Int(0));
                } else if let Some(vm_call) = &ctx.vm_call {
                    ctx.stack.push(Value::Element(vm_call.element.clone()));
                } else {
                    ctx.stack.push(Value::Int(ev.get_value() as i64));
                }
                return true;
            }
            if dispatch_int_event_arg_slot(ctx, ev, t, script_args, rhs, al_id, ret_form).is_some()
            {
                return true;
            }
            if let Some(action) = dispatch_int_event_subop(ev, t[0], script_args, al_id) {
                if config_event_trace_target {
                    trace_config_event_subop_raw(
                        ctx,
                        stage_idx,
                        obj_u,
                        obj_runtime_slot,
                        &config_event_file,
                        op,
                        t[0],
                        script_args,
                        ev,
                        config_event_base_disp,
                        config_event_base_tr,
                        config_event_base_alpha,
                        "OBJECT.EVENT_SUBOP",
                    );
                }
                if sg_debug_enabled_local() {
                    eprintln!(
                        "[SG_DEBUG][ANIM_SKIP_TRACE][STAGE] object_event_subop stage={} slot={} file=- op={} subop={} args={:?} action={:?} state=[{}]",
                        stage_idx,
                        obj_runtime_slot,
                        op,
                        t[0],
                        script_args,
                        match &action {
                            IntEventDispatchAction::Done => "Done",
                            IntEventDispatchAction::Wait { key_skip } =>
                                if *key_skip {
                                    "WaitKey"
                                } else {
                                    "Wait"
                                },
                        },
                        stage_event_state(ev)
                    );
                }
                match t[0] {
                    int_event_op::CHECK => {
                        ctx.stack
                            .push(Value::Int(if ev.check_event() { 1 } else { 0 }));
                    }
                    _ => match action {
                        IntEventDispatchAction::Done => ctx.stack.push(Value::Int(0)),
                        IntEventDispatchAction::Wait { key_skip } => {
                            if ev.check_event() {
                                ctx.wait.wait_object_event(
                                    current_stage_form_id(ctx),
                                    stage_idx,
                                    obj_runtime_slot,
                                    op,
                                    key_skip,
                                    key_skip,
                                );
                                if !key_skip {
                                    push_ok(ctx, ret_form);
                                }
                            } else {
                                push_ok(ctx, ret_form);
                            }
                        }
                    },
                }
                return true;
            }
        }
    }

    // OBJECT.ALL_EVE.{END,WAIT,CHECK}
    // The element chain is OBJECT[...].ALL_EVE.ALLEVENT_*(no args).
    // We support it when the numeric IDs are provided via RuntimeConstants.
    if op == ctx.ids.obj_all_eve {
        let sub = tail.first().copied().unwrap_or(0);
        if sub == ctx.ids.elm_allevent_end {
            let old_tr = obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr);
            let old_alpha = obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha);
            if config_tr_write_trace_object(obj_u, obj) {
                config_tr_write_trace(
                    ctx,
                    format!(
                        "kind=ALL_EVE_END_BEFORE stage={} obj_idx={} runtime_slot={} file={} tr={} alpha={} any_event_active={}",
                        stage_idx,
                        obj_u,
                        obj_runtime_slot,
                        config_tr_file_label(obj),
                        old_tr,
                        old_alpha,
                        obj.any_event_active(),
                    ),
                );
            }
            obj.end_all_events();
            trace_config_visual_prop_write(
                ctx,
                stage_idx,
                obj_u,
                obj_runtime_slot,
                obj,
                "TR",
                old_tr,
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                "OBJECT.ALL_EVE.END",
            );
            trace_config_visual_prop_write(
                ctx,
                stage_idx,
                obj_u,
                obj_runtime_slot,
                obj,
                "ALPHA",
                old_alpha,
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
                "OBJECT.ALL_EVE.END",
            );
            push_ok(ctx, ret_form);
            return true;
        }
        if sub == ctx.ids.elm_allevent_wait {
            if obj.any_event_active() {
                ctx.wait.wait_object_all_events(
                    current_stage_form_id(ctx),
                    stage_idx,
                    obj_runtime_slot,
                    false,
                );
            }
            push_ok(ctx, ret_form);
            return true;
        }
        if sub == ctx.ids.elm_allevent_check {
            ctx.stack
                .push(Value::Int(if obj.any_event_active() { 1 } else { 0 }));
            return true;
        }
    }

    // Keep the existing id-mapped subset for correctness when ids are available.

    // Id-mapped subset: when numeric ids are available in RuntimeConstants.
    // This must reflect actual runtime state for both Gfx and Rect backends.
    if op == ctx.ids.obj_init {
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.backend = ObjectBackend::None;
        obj.file_name = None;
        obj.string_value = None;
        obj.init_param_like();
        push_ok(ctx, ret_form);
        return true;
    }

    if op == ctx.ids.obj_free {
        // C_elm_object::free() is init_type(true), and init_type(true) calls
        // free_type(false): release only this object's type-owned resources.
        // Do not clear CHILD, render parameters, buttons, GAN, frame actions,
        // wipe flags, or replace the whole object state.  This id-mapped fast
        // path runs before resolve_object_op(), so it must match the canonical
        // ObjectOpKind::Free implementation below.
        object_init_type_free_self_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = false;
        push_ok(ctx, ret_form);
        return true;
    }

    if op == ctx.ids.obj_init_param {
        obj.init_param_like();
        push_ok(ctx, ret_form);
        return true;
    }

    if op == ctx.ids.obj_get_file_name {
        let s = obj.file_name.clone().unwrap_or_default();
        ctx.stack.push(Value::Str(s));
        return true;
    }
    if ctx.ids.obj_exist_type != 0 && op == ctx.ids.obj_exist_type {
        ctx.stack
            .push(Value::Int(if obj.object_type == 0 { 0 } else { 1 }));
        return true;
    }

    if op == constants::elm_value::OBJECT_GET_TYPE {
        ctx.stack.push(Value::Int(obj.object_type));
        return true;
    }

    if op == constants::elm_value::OBJECT_GET_ELEMENT_NAME {
        ctx.stack.push(Value::Str(format!(
            "stage[{}].object[{}]",
            stage_idx, obj_u
        )));
        return true;
    }

    if op == constants::elm_value::OBJECT_CLEAR_HINTS
        || op == constants::elm_value::OBJECT_ADD_HINTS
    {
        if op == constants::elm_value::OBJECT_CLEAR_HINTS {
            obj.base.no_event_hint = false;
        }
        let (_pos, named) = split_pos_named(script_args);
        for (id, v) in named {
            if id == 0 {
                obj.base.no_event_hint = v.as_i64().unwrap_or(0) != 0;
            }
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if op == ctx.ids.obj_create {
        let Some(file) = script_args.first().and_then(as_str) else {
            push_ok(ctx, ret_form);
            return true;
        };
        let (resource_file, tonecurve_no) = split_create_pct_file_name_like_cpp(file);

        let argc = script_args.len();
        let disp = if overload_at_least(al_id, argc, 1, 2) {
            script_i64(script_args, 1, 0) != 0
        } else {
            false
        };
        let x = if overload_at_least(al_id, argc, 2, 4) {
            script_i64(script_args, 2, 0)
        } else {
            0
        };
        let y = if overload_at_least(al_id, argc, 2, 4) {
            script_i64(script_args, 3, 0)
        } else {
            0
        };
        let patno = if overload_at_least(al_id, argc, 3, 5) {
            script_i64(script_args, 4, 0)
        } else {
            0
        };

        sg_debug_stage!(
            "stage={} obj={} CREATE(file={}) al_id={:?} disp={} x={} y={} patno={}",
            stage_idx,
            obj_u,
            file,
            al_id,
            disp,
            x,
            y,
            patno
        );

        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);

        // Historical Siglus compatibility: early VisualArt's system scripts use
        // OBJECT.CREATE("") for unused background-object slots.  Those scripts
        // rely on CREATE having performed its leading reinit/clear, but they do
        // not expect an image load to be attempted.  Later SiglusEngine sources
        // added a PCT_NOT_FOUND diagnostic for the same empty argument, still
        // after reinit().  Preserve the common object-clear side effect here and
        // keep the object untyped instead of manufacturing a failed PCT object.
        if file.is_empty() {
            sg_debug_stage!(
                "stage={} obj={} CREATE(empty): clear-only compatibility path",
                stage_idx,
                obj_u
            );
            push_ok(ctx, ret_form);
            return true;
        }

        if let Some(tonecurve_no) = tonecurve_no {
            obj.base.tonecurve_no = tonecurve_no;
        }

        let create_result = {
            let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
            gfx.object_create(
                images,
                layers,
                stage_idx,
                obj_runtime_slot as i64,
                resource_file,
                disp as i64,
                x,
                y,
                patno,
            )
        };
        let create_ok = create_result.is_ok();
        if let Err(ref err) = create_result {
            ctx.unknown.record_note(&format!(
                "OBJECT.CREATE.image.failed:stage={stage_idx}:slot={obj_u}:file={file}:patno={patno}:{err}"
            ));
            log::error!(
                "OBJECT.CREATE PCT load failed: stage={} slot={} runtime_slot={} file={} patno={}: {err:#}",
                stage_idx,
                obj_u,
                obj_runtime_slot,
                file,
                patno
            );
            clear_failed_gfx_backing(
                ctx,
                stage_idx,
                obj_runtime_slot,
                "OBJECT.CREATE PCT load failure",
            );
        }
        sg_mwnd_object_trace!(
            "object_create result stage={} obj={} runtime_slot={} file={} create_ok={} nested_slot={:?} before_hide_bind={:?}",
            stage_idx,
            obj_u,
            obj_runtime_slot,
            file,
            create_ok,
            obj.nested_runtime_slot,
            ctx.gfx
                .object_sprite_binding(stage_idx, obj_runtime_slot as i64)
        );
        if create_ok && obj.nested_runtime_slot.is_some() {
            hide_embedded_gfx_backing(ctx, stage.embedded_tree, stage_idx, obj_runtime_slot);
        }
        obj.used = true;
        obj.backend = if create_ok {
            ObjectBackend::Gfx
        } else {
            ObjectBackend::None
        };
        obj.object_type = 2;
        obj.number_value = 0;
        obj.string_param = Default::default();
        obj.number_param = Default::default();
        // C_elm_object::create_pct() leaves the type as PCT but
        // restruct_pct() clears file_path when loading fails.
        obj.file_name = create_ok.then(|| resource_file.to_string());
        obj.string_value = None;
        if create_ok {
            mark_cgtable_look_from_object_create(
                &mut ctx.tables,
                ctx.globals.cg_table_off,
                resource_file,
            );
        }
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp { 1 } else { 0 });
        if ctx.ids.obj_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
        }
        if ctx.ids.obj_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
        }
        if ctx.ids.obj_patno != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, patno);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if op == ctx.ids.obj_disp {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            let b = v != 0;
            let disp_new = if b { 1 } else { 0 };
            trace_config_visual_prop_write(
                ctx,
                stage_idx,
                obj_u,
                obj_runtime_slot,
                obj,
                "DISP",
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                disp_new,
                "OBJECT.DISP",
            );
            sg_debug_stage!(
                "stage={} obj={} DISP {}",
                stage_idx,
                obj_u,
                if b { 1 } else { 0 }
            );
            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.visible = b;
                    }
                    obj.set_int_prop(&ctx.ids, op, if b { 1 } else { 0 });
                }
                ObjectBackend::Gfx => {
                    {
                        let (gfx, images, layers) =
                            (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                        let _ = gfx.object_set_disp(
                            images,
                            layers,
                            stage_idx,
                            obj_runtime_slot as i64,
                            if b { 1 } else { 0 },
                        );
                    }
                    if obj.nested_runtime_slot.is_some() {
                        hide_embedded_gfx_backing(
                            ctx,
                            stage.embedded_tree,
                            stage_idx,
                            obj_runtime_slot,
                        );
                    }
                    obj.set_int_prop(&ctx.ids, op, if b { 1 } else { 0 });
                }
                ObjectBackend::Number { .. } => {
                    obj.set_int_prop(&ctx.ids, op, if b { 1 } else { 0 });
                    update_number_backend(ctx, obj);
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.visible = b;
                    });
                    obj.set_int_prop(&ctx.ids, op, if b { 1 } else { 0 });
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, if b { 1 } else { 0 });
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            let v = match obj.backend {
                ObjectBackend::Rect { .. } => obj.get_int_prop(&ctx.ids, op),
                ObjectBackend::Gfx => obj.get_int_prop(&ctx.ids, op),
                ObjectBackend::Number { .. } => obj.get_int_prop(&ctx.ids, op),
                ObjectBackend::String { .. } => obj.get_int_prop(&ctx.ids, op),
                _ => obj.get_int_prop(&ctx.ids, op),
            };
            ctx.stack.push(Value::Int(v));
        }
        return true;
    }

    // C_elm_object::get_pos_x/y/z expose the stored position to scripts.
    // Rendering still samples the interpolated position during a move.
    if op == ctx.ids.obj_x {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.x = v as i32;
                    }
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_x(images, layers, stage_idx, obj_runtime_slot as i64, v);
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Number { .. } => {
                    obj.set_int_prop(&ctx.ids, op, v);
                    update_number_backend(ctx, obj);
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.x = v as i32;
                    });
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, v);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(i64::from(obj.runtime.prop_events.x.get_value())));
        }
        return true;
    }

    if op == ctx.ids.obj_y {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.y = v as i32;
                    }
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_y(images, layers, stage_idx, obj_runtime_slot as i64, v);
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Number { .. } => {
                    obj.set_int_prop(&ctx.ids, op, v);
                    update_number_backend(ctx, obj);
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.y = v as i32;
                    });
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, v);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(i64::from(obj.runtime.prop_events.y.get_value())));
        }
        return true;
    }

    if op == ctx.ids.obj_z {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            // The runtime renderer does not use Z for sorting (project constraint),
            // Keep Z in sync for callers that treat it as a property.
            if obj.backend == ObjectBackend::Gfx {
                let _ = ctx.gfx.object_set_z(stage_idx, obj_runtime_slot as i64, v);
            }
            obj.set_int_prop(&ctx.ids, op, v);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(i64::from(obj.runtime.prop_events.z.get_value())));
        }
        return true;
    }

    if op == ctx.ids.obj_world {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            obj.set_int_prop(&ctx.ids, op, v);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(obj.get_int_prop(&ctx.ids, op)));
        }
        return true;
    }

    if op == ctx.ids.obj_patno {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            match obj.backend {
                ObjectBackend::Gfx => {
                    let pat_result = {
                        let (gfx, images, layers) =
                            (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                        gfx.object_set_pat_no(images, layers, stage_idx, obj_runtime_slot as i64, v)
                    };
                    if let Err(err) = pat_result {
                        ctx.unknown.record_note(&format!(
                            "OBJECT.PATNO.image.failed:stage={stage_idx}:slot={obj_u}:patno={v}:{err}"
                        ));
                    }
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Number { .. } => {
                    obj.set_int_prop(&ctx.ids, op, v);
                    update_number_backend(ctx, obj);
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, v);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            // C_elm_object::get_pat_no() reads m_op.obp.pat_no.  The Gfx
            // binding is a resource cache, not a second source of object state.
            let value = obj
                .runtime
                .prop_events
                .get(ctx.ids.object_op_tables().prop_target(op))
                .map_or_else(
                    || obj.get_int_prop(&ctx.ids, op),
                    |event| i64::from(event.get_value()),
                );
            ctx.stack.push(Value::Int(value));
        }
        return true;
    }

    if op == ctx.ids.obj_layer {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            match obj.backend {
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ =
                        gfx.object_set_layer(images, layers, stage_idx, obj_runtime_slot as i64, v);
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, v);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            // C_elm_object::get_layer() reads m_op.obp.sorter.layer.  This is
            // also what stage-copy preserves in the original engine.
            ctx.stack.push(Value::Int(obj.get_int_prop(&ctx.ids, op)));
        }
        return true;
    }

    if op == ctx.ids.obj_alpha {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            let a = v.clamp(0, 255) as u8;
            trace_config_visual_prop_write(
                ctx,
                stage_idx,
                obj_u,
                obj_runtime_slot,
                obj,
                "ALPHA",
                obj.get_int_prop(&ctx.ids, ctx.ids.obj_alpha),
                i64::from(a),
                "OBJECT.ALPHA",
            );
            match obj.backend {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.alpha = a;
                    }
                    obj.set_int_prop(&ctx.ids, op, i64::from(a));
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_alpha(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        i64::from(a),
                    );
                    obj.set_int_prop(&ctx.ids, op, i64::from(a));
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, a as i64);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(obj.get_int_prop(&ctx.ids, op)));
        }
        return true;
    }

    if op == ctx.ids.obj_order {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            match obj.backend {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.order = v as i32;
                    }
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ =
                        gfx.object_set_order(images, layers, stage_idx, obj_runtime_slot as i64, v);
                    obj.set_int_prop(&ctx.ids, op, v);
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, op, v);
                }
            }
            ctx.stack.push(Value::Int(0));
        } else {
            // C_elm_object::get_order() reads m_op.obp.sorter.order.  Do not
            // leak the backing sprite's reset/default sorter across a stage copy.
            ctx.stack.push(Value::Int(obj.get_int_prop(&ctx.ids, op)));
        }
        return true;
    }

    // Non-visual OBJECT properties that still map to explicit object members.
    if op == ctx.ids.obj_wipe_copy
        || op == ctx.ids.obj_wipe_erase
        || op == ctx.ids.obj_click_disable
    {
        let set_v = rhs.and_then(as_i64).or_else(|| {
            if al_id == Some(1) && script_args.len() == 1 {
                script_args.first().and_then(as_i64)
            } else {
                None
            }
        });
        if let Some(v) = set_v {
            obj.set_int_prop(&ctx.ids, op, v);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(obj.get_int_prop(&ctx.ids, op)));
        }
        return true;
    }

    // ---------------------------------------------------------------------
    // Button
    // ---------------------------------------------------------------------

    // Button-related object ops are handled only by explicit numeric IDs below.
    // Do not learn or reinterpret unknown ops here.

    // ---------------------------------------------------------------------
    // Direct translations (ID-mapped element codes)
    //
    // IMPORTANT: Many numeric IDs are game-specific. For any id-map entry that
    // defaults to 0 (unknown), we *must not* match it to avoid hijacking op=0.
    // ---------------------------------------------------------------------

    if ctx.ids.obj_exist_type != 0 && op == ctx.ids.obj_exist_type {
        ctx.stack
            .push(Value::Int(if obj.object_type == 0 { 0 } else { 1 }));
        return true;
    }

    if ctx.ids.obj_change_file != 0 && op == ctx.ids.obj_change_file {
        let Some(name) = script_args.first().and_then(as_str) else {
            push_ok(ctx, ret_form);
            return true;
        };

        // C_elm_object::change_file is type-agnostic:
        //   free_type(false) -> m_op.file_path = file -> restruct_type().
        // Do not special-case PCT or infer behavior from the currently bound backend.
        object_free_type_self_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.file_name = Some(name.to_string());
        if obj.object_type == 12 {
            obj.emote.file_name = Some(name.to_string());
        }
        rebuild_object_after_change_file(ctx, stage, stage_idx, obj_u, obj);

        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_string != 0 && op == ctx.ids.obj_set_string {
        let Some(v) = script_args.first().and_then(as_str) else {
            push_ok(ctx, ret_form);
            return true;
        };
        obj.string_value = Some(v.to_string());
        if obj.object_type == 3 {
            update_string_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_get_string != 0 && op == ctx.ids.obj_get_string {
        ctx.stack
            .push(Value::Str(obj.string_value.clone().unwrap_or_default()));
        return true;
    }
    if ctx.ids.obj_set_string_param != 0 && op == ctx.ids.obj_set_string_param {
        // C++ cmd_object.cpp starts each SET_STRING_PARAM from Gp_ini->mwnd
        // color defaults, then falls through by al_id:
        //   al_id 0: moji/shadow/shadow_mode
        //   al_id 1: fuchi, then the al_id 0 fields
        let mut moji_color = ctx.tables.mwnd_render.moji_color;
        let mut shadow_color = ctx.tables.mwnd_render.shadow_color;
        let mut fuchi_color = ctx.tables.mwnd_render.fuchi_color;
        let mut shadow_mode = -1;
        if al_id == Some(1) {
            fuchi_color = script_args.get(7).and_then(as_i64).unwrap_or(fuchi_color);
        }
        if al_id == Some(0) || al_id == Some(1) {
            shadow_mode = script_args.get(6).and_then(as_i64).unwrap_or(shadow_mode);
            shadow_color = script_args.get(5).and_then(as_i64).unwrap_or(shadow_color);
            moji_color = script_args.get(4).and_then(as_i64).unwrap_or(moji_color);
        }

        obj.string_param.moji_size = script_args
            .first()
            .and_then(as_i64)
            .unwrap_or(obj.string_param.moji_size);
        obj.string_param.moji_space_x = script_args
            .get(1)
            .and_then(as_i64)
            .unwrap_or(obj.string_param.moji_space_x);
        obj.string_param.moji_space_y = script_args
            .get(2)
            .and_then(as_i64)
            .unwrap_or(obj.string_param.moji_space_y);
        obj.string_param.moji_cnt = script_args
            .get(3)
            .and_then(as_i64)
            .unwrap_or(obj.string_param.moji_cnt);
        obj.string_param.moji_color = moji_color;
        obj.string_param.shadow_color = shadow_color;
        obj.string_param.fuchi_color = fuchi_color;
        obj.string_param.shadow_mode = shadow_mode;
        if obj.object_type == 3 {
            update_string_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_number != 0 && op == ctx.ids.obj_set_number {
        obj.number_value = script_args
            .first()
            .and_then(as_i64)
            .unwrap_or(obj.number_value);
        if matches!(obj.backend, ObjectBackend::Number { .. }) {
            update_number_backend(ctx, obj);
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_get_number != 0 && op == ctx.ids.obj_get_number {
        ctx.stack.push(Value::Int(obj.number_value));
        return true;
    }
    if ctx.ids.obj_set_number_param != 0 && op == ctx.ids.obj_set_number_param {
        // SET_NUMBER_PARAM(keta_max, disp_zero, disp_sign, tumeru_sign, space_mod, space)
        obj.number_param.keta_max = script_args
            .first()
            .and_then(as_i64)
            .unwrap_or(obj.number_param.keta_max);
        obj.number_param.disp_zero = script_args
            .get(1)
            .and_then(as_i64)
            .unwrap_or(obj.number_param.disp_zero);
        obj.number_param.disp_sign = script_args
            .get(2)
            .and_then(as_i64)
            .unwrap_or(obj.number_param.disp_sign);
        obj.number_param.tumeru_sign = script_args
            .get(3)
            .and_then(as_i64)
            .unwrap_or(obj.number_param.tumeru_sign);
        obj.number_param.space_mod = script_args
            .get(4)
            .and_then(as_i64)
            .unwrap_or(obj.number_param.space_mod);
        obj.number_param.space = script_args
            .get(5)
            .and_then(as_i64)
            .unwrap_or(obj.number_param.space);
        if matches!(obj.backend, ObjectBackend::Number { .. }) {
            update_number_backend(ctx, obj);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    // ---------------------------------------------------------------------
    // CREATE_* (ID-mapped)
    // ---------------------------------------------------------------------

    if ctx.ids.obj_create_number != 0 && op == ctx.ids.obj_create_number {
        let (pos, _named) = split_pos_named(script_args);
        let Some(file) = pos.first().and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };

        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);

        obj.used = true;
        obj.object_type = 5;
        obj.number_value = 0;
        obj.string_param = Default::default();
        obj.number_param = Default::default();
        obj.weather_param = Default::default();
        obj.thumb_save_no = 0;
        obj.movie.reset();
        obj.emote = Default::default();
        obj.gan_file = None;
        obj.init_param_like();

        obj.file_name = Some(file.to_string());
        obj.string_value = None;

        let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
        let mut sprite_ids: Vec<SpriteId> = Vec::new();
        if let Some(layer) = ctx.layers.layer_mut(layer_id) {
            for _ in 0..16 {
                let sid = layer.create_sprite();
                if let Some(spr) = layer.sprite_mut(sid) {
                    spr.fit = SpriteFit::PixelRect;
                    spr.size_mode = SpriteSizeMode::Intrinsic;
                    spr.visible = false;
                    spr.image_id = None;
                }
                sprite_ids.push(sid);
            }
        }

        obj.backend = ObjectBackend::Number {
            layer_id,
            sprite_ids,
        };

        // Optional parameters (al_id-based fallthrough): (disp, x, y)
        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 2) {
            positional_ref_i64(&pos, 1, 0)
        } else {
            0
        };
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if overload_at_least(al_id, argc, 2, 4) {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_x,
                    pos.get(2).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_y,
                    pos.get(3).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
        }
        if ctx.ids.obj_patno != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, 0);
        }

        update_number_backend(ctx, obj);
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_weather != 0 && op == ctx.ids.obj_create_weather {
        let (pos, _named) = split_pos_named(script_args);
        let Some(file) = pos.first().and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 4;
        obj.file_name = Some(file.to_string());
        obj.string_value = None;
        obj.number_value = 0;
        obj.string_param = Default::default();
        obj.number_param = Default::default();
        obj.weather_param = Default::default();
        obj.weather_work = Default::default();
        obj.movie.reset();
        obj.emote = Default::default();
        obj.gan_file = None;
        obj.init_param_like();
        obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();

        let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
        obj.backend = ObjectBackend::Weather {
            layer_id,
            sprite_ids: Vec::new(),
        };

        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 2) {
            positional_ref_i64(&pos, 1, 0)
        } else {
            0
        };
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if overload_at_least(al_id, argc, 2, 4) {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, positional_ref_i64(&pos, 2, 0));
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, positional_ref_i64(&pos, 3, 0));
            }
        }
        if ctx.ids.obj_patno != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, 0);
        }

        obj.restruct_weather_work(ctx.screen_w as i64, ctx.screen_h as i64);
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_mesh != 0 && op == ctx.ids.obj_create_mesh {
        let (pos, _named) = split_pos_named(script_args);
        let Some(file) = pos.first().and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };
        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 2) {
            positional_ref_i64(&pos, 1, 0)
        } else {
            0
        };
        let x = if overload_at_least(al_id, argc, 2, 4) {
            positional_ref_i64(&pos, 2, 0)
        } else {
            0
        };
        let y = if overload_at_least(al_id, argc, 2, 4) {
            positional_ref_i64(&pos, 3, 0)
        } else {
            0
        };

        if let Err(e) = load_mesh_asset(&ctx.project_dir, ctx.images.current_append_dir(), file) {
            log::error!("object.create_mesh failed to load x mesh '{file}': {e}");
            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
            obj.used = false;
            obj.object_type = 0;
            obj.file_name = None;
            obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();
            obj.backend = ObjectBackend::None;
            push_ok(ctx, ret_form);
            return true;
        }

        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 6;
        obj.file_name = Some(file.to_string());
        obj.movie.reset();
        obj.emote = Default::default();
        obj.gan_file = None;
        obj.init_param_like();
        obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, 0);

        {
            let (gfx, layers) = (&mut ctx.gfx, &mut ctx.layers);
            let _ = gfx.object_create_mesh(
                layers,
                stage_idx,
                obj_runtime_slot as i64,
                file,
                disp_i,
                x,
                y,
                0,
            );
        }
        sync_special_gfx_sprite_for_object(ctx, stage_idx, obj_runtime_slot, obj);
        obj.backend = ObjectBackend::Gfx;
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_billboard != 0 && op == ctx.ids.obj_create_billboard {
        let (pos, _named) = split_pos_named(script_args);
        let Some(file) = pos.first().and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };
        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 2) {
            positional_ref_i64(&pos, 1, 0)
        } else {
            0
        };
        let x = if overload_at_least(al_id, argc, 2, 4) {
            positional_ref_i64(&pos, 2, 0)
        } else {
            0
        };
        let y = if overload_at_least(al_id, argc, 2, 4) {
            positional_ref_i64(&pos, 3, 0)
        } else {
            0
        };

        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 7;
        obj.file_name = Some(file.to_string());
        obj.movie.reset();
        obj.emote = Default::default();
        obj.gan_file = None;
        obj.init_param_like();
        obj.mesh_animation_state = crate::mesh3d::MeshAnimationState::default();
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, 0);
        {
            let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
            let _ = gfx.object_create_billboard(
                images,
                layers,
                stage_idx,
                obj_runtime_slot as i64,
                file,
                disp_i,
                x,
                y,
                0,
            );
        }
        sync_special_gfx_sprite_for_object(ctx, stage_idx, obj_runtime_slot, obj);
        obj.backend = ObjectBackend::Gfx;
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_save_thumb != 0 && op == ctx.ids.obj_create_save_thumb {
        let (pos, _named) = split_pos_named(script_args);
        let save_no = pos.first().and_then(|v| v.as_i64()).unwrap_or(0);
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 8;
        obj.thumb_save_no = save_no;
        obj.movie.reset();
        obj.init_param_like();
        // Original overloads are (save_no), (save_no, disp), and
        // (save_no, disp, x, y).
        let (disp_i, thumb_pos) = parse_thumb_object_create_params(al_id, &pos);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if let Some((x, y)) = thumb_pos {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
            }
        }
        if let Some(img_id) = load_thumb_image_id(ctx, save_no) {
            bind_capture_backend(ctx, obj, stage_idx, img_id);
        } else {
            ctx.unknown
                .record_note(&format!("save_thumb.image.missing:{save_no}"));
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_capture_thumb != 0 && op == ctx.ids.obj_create_capture_thumb {
        let (pos, _named) = split_pos_named(script_args);
        let thumb_no = pos.first().and_then(|v| v.as_i64()).unwrap_or(0);
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 11;
        obj.thumb_save_no = thumb_no;
        obj.movie.reset();
        obj.init_param_like();
        // Original overloads are (save_no), (save_no, disp), and
        // (save_no, disp, x, y).
        let (disp_i, thumb_pos) = parse_thumb_object_create_params(al_id, &pos);
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if let Some((x, y)) = thumb_pos {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
            }
        }
        if let Some(img_id) = load_thumb_image_id(ctx, thumb_no) {
            bind_capture_backend(ctx, obj, stage_idx, img_id);
        } else {
            // C_elm_object::restruct_thumb fails without substituting another
            // capture texture.
            ctx.unknown
                .record_note(&format!("thumb.image.missing:{thumb_no}"));
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_create_capture != 0 && op == ctx.ids.obj_create_capture {
        let (pos, _named) = split_pos_named(script_args);
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 10;
        obj.movie.reset();
        obj.init_param_like();
        // Optional parameters: (disp, x, y) via al_id with different indexing.
        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 1) {
            positional_ref_i64(&pos, 0, 0)
        } else {
            0
        };
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if overload_at_least(al_id, argc, 2, 3) {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_x,
                    pos.get(1).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_y,
                    pos.get(2).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
        }
        let img_id = match insert_capture_image_id(ctx, true) {
            Ok(img_id) => img_id,
            Err(err) => {
                ctx.unknown.record_note(&format!(
                    "OBJECT.CREATE_CAPTURE.failed:stage={stage_idx}:slot={obj_u}:{err}"
                ));
                push_ok(ctx, ret_form);
                return true;
            }
        };
        bind_capture_backend(ctx, obj, stage_idx, img_id);
        push_ok(ctx, ret_form);
        return true;
    }

    if op == constants::elm_value::OBJECT_CREATE_FROM_CAPTURE_FILE {
        let (pos, _named) = split_pos_named(script_args);
        let file_opt = pos.first().and_then(|v| v.as_str());
        let path_opt = file_opt.and_then(|file| {
            resolve_capture_file_path(&ctx.project_dir, &ctx.globals.append_dir, file)
        });
        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
        obj.used = true;
        obj.object_type = 10;
        obj.file_name = file_opt.map(|s| s.to_string());
        obj.movie.reset();
        obj.init_param_like();
        let img_id = if let Some(path) = path_opt {
            match ctx.images.load_file(&path, 0) {
                Ok(image_id) => image_id,
                Err(load_err) => match insert_capture_image_id(ctx, true) {
                    Ok(image_id) => image_id,
                    Err(capture_err) => {
                        ctx.unknown.record_note(&format!(
                            "OBJECT.CREATE_FROM_CAPTURE_FILE.failed:stage={stage_idx}:slot={obj_u}:path={}:load={load_err}:capture={capture_err}",
                            path.display()
                        ));
                        push_ok(ctx, ret_form);
                        return true;
                    }
                },
            }
        } else {
            match insert_capture_image_id(ctx, true) {
                Ok(image_id) => image_id,
                Err(err) => {
                    ctx.unknown.record_note(&format!(
                        "OBJECT.CREATE_FROM_CAPTURE_FILE.failed:stage={stage_idx}:slot={obj_u}:no_path:{err}"
                    ));
                    push_ok(ctx, ret_form);
                    return true;
                }
            }
        };
        bind_capture_backend(ctx, obj, stage_idx, img_id);
        push_ok(ctx, ret_form);
        return true;
    }

    // Movie creation variants share one implementation.
    {
        let mut loop_flag = false;
        let mut wait_flag = false;
        let mut key_skip_flag = false;
        let mut matched = false;

        if ctx.ids.obj_create_movie != 0 && op == ctx.ids.obj_create_movie {
            matched = true;
        } else if ctx.ids.obj_create_movie_loop != 0 && op == ctx.ids.obj_create_movie_loop {
            matched = true;
            loop_flag = true;
        } else if ctx.ids.obj_create_movie_wait != 0 && op == ctx.ids.obj_create_movie_wait {
            matched = true;
            wait_flag = true;
        } else if ctx.ids.obj_create_movie_wait_key != 0 && op == ctx.ids.obj_create_movie_wait_key
        {
            matched = true;
            wait_flag = true;
            key_skip_flag = true;
        }

        if matched {
            let (pos, named) = split_pos_named(script_args);
            let Some(file) = pos.first().and_then(|v| v.as_str()) else {
                push_ok(ctx, ret_form);
                return true;
            };

            // Named args (id -> bool)
            let mut auto_free_flag = true;
            let mut real_time_flag = true;
            let mut ready_only_flag = false;
            for (id, v) in named {
                match id {
                    0 => auto_free_flag = v.as_i64().unwrap_or(0) != 0,
                    1 => real_time_flag = v.as_i64().unwrap_or(0) != 0,
                    2 => ready_only_flag = v.as_i64().unwrap_or(0) != 0,
                    _ => {}
                }
            }

            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
            obj.used = true;
            obj.object_type = 9;
            obj.file_name = Some(file.to_string());
            obj.string_value = None;
            obj.button.clear();
            obj.clear_runtime_only();

            let movie_path =
                resolve_object_movie_path(&ctx.project_dir, &ctx.globals.append_dir, file);
            let (total_ms, movie_width, movie_height) = movie_path
                .as_ref()
                .map(|_| object_movie_info(ctx, file))
                .unwrap_or((None, 0, 0));
            sg_debug_stage!(
                "CREATE_MOVIE stage={} obj={} file={} resolved={:?} loop={} wait={} key_skip={} auto_free={} real_time={} ready_only={} total_ms={:?}",
                stage_idx,
                obj_u,
                file,
                movie_path,
                loop_flag,
                wait_flag,
                key_skip_flag,
                auto_free_flag,
                real_time_flag,
                ready_only_flag,
                total_ms
            );
            obj.movie.start(
                total_ms,
                loop_flag,
                auto_free_flag,
                real_time_flag,
                ready_only_flag,
            );
            obj.movie.width = movie_width;
            obj.movie.height = movie_height;

            // Optional (disp, x, y) via al_id.
            // Use the raw argument vector when al_id selects a positional overload.
            // CD_COMMAND can wrap trailing values as NamedArg before dispatch; if we
            // only look at split_pos_named(), create_movie_loop(file, 1, 0, 0) can
            // lose disp and stay invisible while frames are decoding correctly.
            let argc = pos.len();
            let raw_arg_i64 = |index: usize, default: i64| -> i64 {
                script_args
                    .get(index)
                    .and_then(|v| v.as_i64())
                    .unwrap_or(default)
            };
            let disp_i = if al_id.unwrap_or(-1) >= 1 {
                raw_arg_i64(1, 0)
            } else if argc >= 2 {
                positional_ref_i64(&pos, 1, 0)
            } else {
                0
            };
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
            if al_id.unwrap_or(-1) >= 2 || argc >= 4 {
                let x = if al_id.unwrap_or(-1) >= 2 {
                    raw_arg_i64(2, 0)
                } else {
                    pos.get(2).and_then(|v| v.as_i64()).unwrap_or(0)
                };
                let y = if al_id.unwrap_or(-1) >= 2 {
                    raw_arg_i64(3, 0)
                } else {
                    pos.get(3).and_then(|v| v.as_i64()).unwrap_or(0)
                };
                if ctx.ids.obj_x != 0 {
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
                }
                if ctx.ids.obj_y != 0 {
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
                }
            }
            if sg_debug_enabled_local() {
                eprintln!(
                    "[SG_DEBUG][MOV] object_movie.create_args stage={} obj={} file={} al_id={:?} raw_argc={} pos_argc={} disp={} x={} y={}",
                    stage_idx,
                    obj_u,
                    file,
                    al_id,
                    script_args.len(),
                    argc,
                    obj.get_int_prop(&ctx.ids, ctx.ids.obj_disp),
                    obj.get_int_prop(&ctx.ids, ctx.ids.obj_x),
                    obj.get_int_prop(&ctx.ids, ctx.ids.obj_y),
                );
            }

            if wait_flag {
                // create_movie_wait(_key) calls wait_movie(key_skip_flag, key_skip_flag).
                ctx.wait.wait_object_movie(
                    current_stage_form_id(ctx),
                    stage_idx,
                    obj_runtime_slot,
                    key_skip_flag,
                    key_skip_flag,
                );
                if key_skip_flag && ret_form.unwrap_or(0) != 0 {
                    return true;
                }
            }

            push_ok(ctx, ret_form);
            return true;
        }
    }

    if ctx.ids.obj_create_emote != 0 && op == ctx.ids.obj_create_emote {
        let (pos, named) = split_pos_named(script_args);

        let width = pos.first().and_then(|v| v.as_i64()).unwrap_or(0);
        let height = pos.get(1).and_then(|v| v.as_i64()).unwrap_or(0);
        let Some(file) = pos.get(2).and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };

        let mut rep_x: i64 = 0;
        let mut rep_y: i64 = 0;
        for (id, v) in named {
            let iv = v.as_i64().unwrap_or(0);
            match id {
                0 => rep_x = iv,
                1 => rep_y = iv,
                _ => {}
            }
        }

        object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);

        // Original cmd_object.cpp performs reinit first, then reports
        // PCT_NOT_FOUND and leaves the object in its reinitialized NONE state
        // when CREATE_EMOTE receives an empty file name.
        if file.is_empty() {
            log::error!("OBJECT.CREATE_EMOTE: empty file name (original PCT_NOT_FOUND)");
            push_ok(ctx, ret_form);
            return true;
        }

        obj.used = true;
        obj.object_type = 12;
        obj.emote.width = width;
        obj.emote.height = height;
        obj.emote.file_name = Some(file.to_string());
        obj.emote.rep_x = rep_x;
        obj.emote.rep_y = rep_y;

        obj.file_name = Some(file.to_string());
        obj.movie.reset();
        obj.init_param_like();

        match load_siglus_emote_runtime(ctx, file) {
            Ok(runtime) => obj.emote.runtime = Some(runtime),
            Err(err) => {
                log::error!("OBJECT.CREATE_EMOTE failed: {err:#}");
                // Original create_emote returns false when restructuring fails,
                // while the command itself is void. Keep the EMOTE type/file
                // state, but there is no player/texture to render.
                obj.emote.runtime = None;
            }
        }

        // Optional (disp, x, y) via al_id.
        let argc = pos.len();
        let disp_i = if overload_at_least(al_id, argc, 1, 4) {
            positional_ref_i64(&pos, 3, 0)
        } else {
            0
        };
        obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp_i != 0 { 1 } else { 0 });
        if overload_at_least(al_id, argc, 2, 6) {
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_x,
                    pos.get(4).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(
                    &ctx.ids,
                    ctx.ids.obj_y,
                    pos.get(5).and_then(|v| v.as_i64()).unwrap_or(0),
                );
            }
        }

        bind_emote_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
        push_ok(ctx, ret_form);
        return true;
    }

    // ---------------------------------------------------------------------
    // WEATHER params
    // ---------------------------------------------------------------------

    if ctx.ids.obj_set_weather_param_type_a != 0 && op == ctx.ids.obj_set_weather_param_type_a {
        if obj.object_type != 4 {
            push_ok(ctx, ret_form);
            return true;
        }
        let (_pos, named) = split_pos_named(script_args);
        let mut wp = ObjectWeatherParam {
            weather_type: 1,
            cnt: 0,
            pat_mode: 0,
            pat_no_00: 0,
            pat_no_01: 0,
            pat_time: 0,
            move_time_x: 0,
            move_time_y: 0,
            sin_time_x: 0,
            sin_power_x: 0,
            sin_time_y: 0,
            sin_power_y: 0,
            center_x: 0,
            center_y: 0,
            appear_range: 0,
            move_time: 0,
            center_rotate: 0,
            zoom_min: 0,
            zoom_max: 0,
            scale_x: TNM_SCALE_UNIT,
            scale_y: TNM_SCALE_UNIT,
            active_time: 45000,
            real_time_flag: false,
        };

        for (id, v) in named {
            let iv = v.as_i64().unwrap_or(0);
            match id {
                0 => {
                    wp.cnt = iv
                        .saturating_mul(TNM_SCREEN_RATE)
                        .saturating_mul(TNM_SCREEN_RATE)
                }
                1 => wp.pat_mode = iv,
                2 => wp.pat_no_00 = iv,
                3 => wp.pat_no_01 = iv,
                4 => wp.pat_time = iv,
                5 => wp.move_time_x = iv,
                6 => wp.move_time_y = iv,
                7 => wp.sin_time_x = iv,
                8 => wp.sin_power_x = iv,
                9 => wp.sin_time_y = iv,
                10 => wp.sin_power_y = iv,
                11 => wp.real_time_flag = iv != 0,
                12 => wp.scale_x = iv,
                13 => wp.scale_y = iv,
                14 => wp.active_time = iv,
                _ => {}
            }
        }

        obj.weather_param = wp;
        obj.restruct_weather_work(ctx.screen_w as i64, ctx.screen_h as i64);
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_weather_param_type_b != 0 && op == ctx.ids.obj_set_weather_param_type_b {
        if obj.object_type != 4 {
            push_ok(ctx, ret_form);
            return true;
        }
        let (_pos, named) = split_pos_named(script_args);
        let mut wp = ObjectWeatherParam {
            weather_type: 2,
            cnt: 0,
            pat_mode: 0,
            pat_no_00: 0,
            pat_no_01: 0,
            pat_time: 0,
            move_time_x: 1000,
            move_time_y: 1000,
            sin_time_x: 0,
            sin_power_x: 0,
            sin_time_y: 0,
            sin_power_y: 0,
            center_x: 0,
            center_y: 0,
            appear_range: 100,
            move_time: 1000,
            center_rotate: 0,
            zoom_min: TNM_SCALE_UNIT,
            zoom_max: TNM_SCALE_UNIT,
            scale_x: TNM_SCALE_UNIT,
            scale_y: TNM_SCALE_UNIT,
            active_time: 0,
            real_time_flag: false,
        };

        for (id, v) in named {
            let iv = v.as_i64().unwrap_or(0);
            match id {
                0 => wp.cnt = iv,
                1 => wp.pat_mode = iv,
                2 => wp.pat_no_00 = iv,
                3 => wp.pat_no_01 = iv,
                4 => wp.pat_time = iv,
                5 => {
                    wp.move_time = iv;
                    wp.move_time_x = iv;
                    wp.move_time_y = iv;
                }
                7 => wp.sin_time_x = iv,
                8 => wp.sin_power_x = iv,
                9 => wp.sin_time_y = iv,
                10 => wp.sin_power_y = iv,
                11 => wp.center_x = iv,
                12 => wp.center_y = iv,
                13 => wp.appear_range = iv,
                14 => wp.zoom_min = iv,
                15 => wp.zoom_max = iv,
                16 => wp.center_rotate = iv,
                17 => wp.real_time_flag = iv != 0,
                18 => wp.scale_x = iv,
                19 => wp.scale_y = iv,
                _ => {}
            }
        }

        obj.weather_param = wp;
        obj.restruct_weather_work(ctx.screen_w as i64, ctx.screen_h as i64);
        push_ok(ctx, ret_form);
        return true;
    }

    // ---------------------------------------------------------------------
    // MOVIE ops
    // ---------------------------------------------------------------------

    if ctx.ids.obj_pause_movie != 0 && op == ctx.ids.obj_pause_movie {
        obj.movie.pause_flag = true;
        if let Some(id) = obj.movie.audio_id {
            ctx.movie.pause_audio(id);
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_resume_movie != 0 && op == ctx.ids.obj_resume_movie {
        obj.movie.pause_flag = false;
        // If a movie was created in ready-only mode, resume starts playback.
        obj.movie.playing = true;
        if let Some(id) = obj.movie.audio_id {
            ctx.movie.resume_audio(id);
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_seek_movie != 0 && op == ctx.ids.obj_seek_movie {
        let t = script_args
            .first()
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .max(0) as u64;
        // Explicit seeks must also bypass the decoder's jitter clamp.
        obj.movie.release_playback(&mut ctx.movie);
        obj.movie.seek(t);
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_get_movie_seek_time != 0 && op == ctx.ids.obj_get_movie_seek_time {
        ctx.stack.push(Value::Int(obj.movie.get_seek_time() as i64));
        return true;
    }
    if ctx.ids.obj_check_movie != 0 && op == ctx.ids.obj_check_movie {
        ctx.stack
            .push(Value::Int(if obj.movie.check_movie() { 1 } else { 0 }));
        return true;
    }
    if ctx.ids.obj_wait_movie != 0 && op == ctx.ids.obj_wait_movie {
        if obj.movie.check_movie() {
            ctx.wait.wait_object_movie(
                current_stage_form_id(ctx),
                stage_idx,
                obj_runtime_slot,
                false,
                false,
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_wait_movie_key != 0 && op == ctx.ids.obj_wait_movie_key {
        if obj.movie.check_movie() {
            // wait_movie(true, true)
            ctx.wait.wait_object_movie(
                current_stage_form_id(ctx),
                stage_idx,
                obj_runtime_slot,
                true,
                true,
            );
            if ret_form.unwrap_or(0) != 0 {
                return true;
            }
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_end_movie_loop != 0 && op == ctx.ids.obj_end_movie_loop {
        obj.movie.loop_flag = false;
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_set_movie_auto_free != 0 && op == ctx.ids.obj_set_movie_auto_free {
        obj.movie.auto_free_flag = script_args.first().and_then(|v| v.as_i64()).unwrap_or(0) != 0;
        push_ok(ctx, ret_form);
        return true;
    }

    // ---------------------------------------------------------------------
    // BUTTON ops (ID-mapped)
    // ---------------------------------------------------------------------

    if ctx.ids.obj_clear_button != 0 && op == ctx.ids.obj_clear_button {
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] CLEAR_BUTTON stage={} obj_slot={} file={:?} button_no={} group_no={} action_no={} state={} enabled={}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.action_no,
                obj.button.state,
                obj.button.enabled
            );
        }
        obj.button.clear();
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_button != 0 && op == ctx.ids.obj_set_button {
        let (pos, _named) = split_pos_named(script_args);
        let ints = [
            pos.first().and_then(|v| v.as_i64()).unwrap_or(0),
            pos.get(1).and_then(|v| v.as_i64()).unwrap_or(0),
            pos.get(2).and_then(|v| v.as_i64()).unwrap_or(0),
            pos.get(3).and_then(|v| v.as_i64()).unwrap_or(0),
        ];
        let mut button_no = 0i64;
        let mut group_no = 0i64;
        let mut action_no = 0i64;
        let mut se_no = 0i64;
        match al_id.unwrap_or(0) {
            2 => {
                button_no = ints[0];
                group_no = ints[1];
                action_no = ints[2];
                se_no = ints[3];
            }
            1 => {
                button_no = ints[0];
                group_no = ints[1];
            }
            _ => {
                button_no = ints[0];
            }
        }
        obj.button.enabled = true;
        obj.button.button_no = button_no;
        obj.button.set_group_no(group_no);
        obj.button.action_no = action_no;
        obj.button.se_no = se_no;
        if group_no >= 0 {
            stage.ensure_group(stage_idx, group_no as usize);
        }
        obj.button.hit = false;
        obj.button.pushed = false;
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] SET_BUTTON stage={} obj_slot={} file={:?} al_id={:?} args={:?} button_no={} group_no={} group_idx={:?} action_no={} se_no={} state={} enabled={} call={}::{}/{}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                al_id,
                script_args,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.group_idx(),
                obj.button.action_no,
                obj.button.se_no,
                obj.button.state,
                obj.button.enabled,
                obj.button.decided_action_scn_name,
                obj.button.decided_action_cmd_name,
                obj.button.decided_action_z_no
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_button_group != 0 && op == ctx.ids.obj_set_button_group {
        // Original C++ accepts either a numeric group number or a GROUP element.
        // A GROUP element is a STAGE.OBJBTNGROUP[...] item/reference, not OBJECT.CHILD.
        if al_id == Some(1) {
            if let Some(Value::Element(element)) = script_args.first() {
                obj.button.set_group_element(element.clone());
            }
        } else {
            let g = script_args.first().and_then(|v| v.as_i64()).unwrap_or(0);
            obj.button.set_group_no(g);
        }
        if let Some(gidx) = obj.button.group_idx() {
            stage.ensure_group(stage_idx, gidx);
        }
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] SET_BUTTON_GROUP stage={} obj_slot={} file={:?} al_id={:?} args={:?} button_no={} group_no={} group_idx={:?} action_no={} state={} enabled={}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                al_id,
                script_args,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.group_idx(),
                obj.button.action_no,
                obj.button.state,
                obj.button.enabled
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_button_pushkeep != 0 && op == ctx.ids.obj_set_button_pushkeep {
        obj.button.push_keep = script_args.first().and_then(|v| v.as_i64()).unwrap_or(0) != 0;
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_get_button_pushkeep != 0 && op == ctx.ids.obj_get_button_pushkeep {
        ctx.stack
            .push(Value::Int(if obj.button.push_keep { 1 } else { 0 }));
        return true;
    }

    if ctx.ids.obj_set_button_alpha_test != 0 && op == ctx.ids.obj_set_button_alpha_test {
        obj.button.alpha_test = script_args.first().and_then(|v| v.as_i64()).unwrap_or(0) != 0;
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_get_button_alpha_test != 0 && op == ctx.ids.obj_get_button_alpha_test {
        ctx.stack
            .push(Value::Int(if obj.button.alpha_test { 1 } else { 0 }));
        return true;
    }

    if ctx.ids.obj_set_button_state_normal != 0 && op == ctx.ids.obj_set_button_state_normal {
        obj.button.state = TNM_BTN_STATE_NORMAL;
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] SET_BUTTON_STATE_NORMAL stage={} obj_slot={} file={:?} button_no={} group_no={} action_no={} enabled={}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.action_no,
                obj.button.enabled
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_set_button_state_select != 0 && op == ctx.ids.obj_set_button_state_select {
        obj.button.state = TNM_BTN_STATE_SELECT;
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] SET_BUTTON_STATE_SELECT stage={} obj_slot={} file={:?} button_no={} group_no={} action_no={} enabled={}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.action_no,
                obj.button.enabled
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }
    if ctx.ids.obj_set_button_state_disable != 0 && op == ctx.ids.obj_set_button_state_disable {
        obj.button.state = TNM_BTN_STATE_DISABLE;
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON_TRACE][STAGE] SET_BUTTON_STATE_DISABLE stage={} obj_slot={} file={:?} button_no={} group_no={} action_no={} enabled={}",
                stage_idx,
                obj_runtime_slot,
                obj.file_name,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.action_no,
                obj.button.enabled
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_get_button_state != 0 && op == ctx.ids.obj_get_button_state {
        ctx.stack.push(Value::Int(obj.button.state));
        return true;
    }

    // Newer system scripts used by this title call OBJECT opcode 188 for
    // C_elm_object::get_button_no(). The original C++ accessor returns button_no
    // stored by SET_BUTTON verbatim; it does not consult group hit/decide
    // state. __ui_slider uses it to compare $$get_pushed_btn() with the
    // background/handle button identities.
    if op == constants::elm_value::OBJECT_GET_BUTTON_NO {
        ctx.stack.push(Value::Int(obj.button.button_no));
        return true;
    }

    if ctx.ids.obj_get_button_hit_state != 0 && op == ctx.ids.obj_get_button_hit_state {
        ctx.stack
            .push(Value::Int(if obj.button.action_no >= 0 && obj.button.hit {
                TNM_BTN_STATE_HIT
            } else {
                TNM_BTN_STATE_NORMAL
            }));
        return true;
    }

    if ctx.ids.obj_get_button_real_state != 0 && op == ctx.ids.obj_get_button_real_state {
        if obj.button.action_no < 0 {
            ctx.stack.push(Value::Int(TNM_BTN_STATE_NORMAL));
            return true;
        }
        // Conservative: incorporate group selection.
        let mut stt = obj.button.state;
        if stt != TNM_BTN_STATE_SELECT && stt != TNM_BTN_STATE_DISABLE {
            if let Some(gidx) = obj.button.group_idx() {
                if let Some(gl) = stage.group_lists.get(&stage_idx).and_then(|v| v.get(gidx)) {
                    if gl.decided_button_no == obj.button.button_no {
                        stt = TNM_BTN_STATE_PUSH;
                    } else if gl.hit_button_no == obj.button.button_no {
                        stt = TNM_BTN_STATE_HIT;
                    } else if gl.pushed_button_no == obj.button.button_no {
                        stt = TNM_BTN_STATE_PUSH;
                    }
                }
            } else if obj.button.pushed {
                stt = TNM_BTN_STATE_PUSH;
            } else if obj.button.hit {
                stt = TNM_BTN_STATE_HIT;
            }
        }
        ctx.stack.push(Value::Int(stt));
        return true;
    }

    if ctx.ids.obj_set_button_call != 0 && op == ctx.ids.obj_set_button_call {
        let cmd = script_args.first().and_then(|v| v.as_str()).unwrap_or("");
        obj.button.decided_action_scn_name = ctx.current_scene_name.clone().unwrap_or_default();
        obj.button.decided_action_cmd_name = cmd.to_string();
        obj.button.decided_action_z_no = -1;
        if sg_debug_enabled_local() {
            eprintln!(
                "[SG_DEBUG][BUTTON] SET_BUTTON_CALL scene={} cmd={} slot={} button_no={} group_no={} action_no={}",
                obj.button.decided_action_scn_name,
                obj.button.decided_action_cmd_name,
                obj_runtime_slot,
                obj.button.button_no,
                obj.button.group_no,
                obj.button.action_no
            );
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_clear_button_call != 0 && op == ctx.ids.obj_clear_button_call {
        obj.button.decided_action_scn_name.clear();
        obj.button.decided_action_cmd_name.clear();
        obj.button.decided_action_z_no = -1;
        push_ok(ctx, ret_form);
        return true;
    }

    // ---------------------------------------------------------------------
    // FRAME_ACTION / GAN
    // ---------------------------------------------------------------------

    if op == crate::runtime::forms::codes::ELM_OBJECT_LOAD_GAN {
        let Some(name) = script_args.first().and_then(|v| v.as_str()) else {
            push_ok(ctx, ret_form);
            return true;
        };
        obj.gan_file = Some(name.to_string());
        if let Err(err) = obj
            .gan
            .load_gan(&ctx.project_dir, &ctx.globals.append_dir, name)
        {
            eprintln!("[GAN] load failed: {} ({})", name, err);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if op == crate::runtime::forms::codes::ELM_OBJECT_START_GAN {
        let mut set_no = 0i64;
        let mut loop_flag = true;
        let mut real_time_flag = false;
        match al_id.unwrap_or(0) {
            1 => {
                set_no = script_args.first().and_then(as_i64).unwrap_or(0);
                loop_flag = script_args.get(1).and_then(as_i64).unwrap_or(1) != 0;
                real_time_flag = script_args.get(2).and_then(as_i64).unwrap_or(0) != 0;
            }
            0 => {
                set_no = script_args.first().and_then(as_i64).unwrap_or(0);
                loop_flag = script_args.get(1).and_then(as_i64).unwrap_or(1) != 0;
            }
            _ => {}
        }
        obj.gan.start_anm(set_no as i32, loop_flag, real_time_flag);
        push_ok(ctx, ret_form);
        return true;
    }

    // Multi-arg setters.
    if ctx.ids.obj_set_pos != 0 && op == ctx.ids.obj_set_pos {
        let x = script_args.first().and_then(as_i64).unwrap_or(0);
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
        let z = script_args.get(2).and_then(as_i64);
        if (30..=59).contains(&obj_runtime_slot)
            || obj
                .file_name
                .as_deref()
                .map(object_file_is_cgm)
                .unwrap_or(false)
        {
            sg_cgm_coord_trace!(
                ctx,
                "OBJECT.SET_POS compact stage={} obj={} runtime_slot={} file={:?} x={} y={} z={:?} backend={:?}",
                stage_idx,
                obj_u,
                obj_runtime_slot,
                obj.file_name.as_deref(),
                x,
                y,
                z,
                &obj.backend
            );
        }

        // Keep the logical ObjectState in sync even when a live backend exists.
        // Stage wipe copies ObjectState first and then duplicates the backend from
        // those logical properties; if SET_POS only moved the backend, BACK->FRONT
        // copying recreated the object at stale coordinates.
        if ctx.ids.obj_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
        }
        if ctx.ids.obj_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
        }
        if let Some(zv) = z
            && ctx.ids.obj_z != 0
        {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_z, zv);
        }

        match obj.backend {
            ObjectBackend::Rect {
                layer_id,
                sprite_id,
                ..
            } => {
                if let Some(layer) = ctx.layers.layer_mut(layer_id)
                    && let Some(spr) = layer.sprite_mut(sprite_id)
                {
                    spr.x = x as i32;
                    spr.y = y as i32;
                }
            }
            ObjectBackend::Gfx => {
                let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                let _ =
                    gfx.object_set_pos(images, layers, stage_idx, obj_runtime_slot as i64, x, y);
                if let Some(zv) = z {
                    let _ = ctx.gfx.object_set_z(stage_idx, obj_runtime_slot as i64, zv);
                }
            }
            _ => {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
                if let Some(zv) = z {
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_z, zv);
                }
            }
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_center != 0 && op == ctx.ids.obj_set_center {
        let x = script_args.first().and_then(as_i64).unwrap_or(0);
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
        let z = script_args.get(2).and_then(as_i64);
        if ctx.ids.obj_center_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_x, x);
        }
        if ctx.ids.obj_center_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_y, y);
        }
        if let Some(zv) = z
            && ctx.ids.obj_center_z != 0
        {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_z, zv);
        }
        match obj.backend {
            ObjectBackend::Rect {
                layer_id,
                sprite_id,
                ..
            } => {
                if let Some(layer) = ctx.layers.layer_mut(layer_id)
                    && let Some(spr) = layer.sprite_mut(sprite_id)
                {
                    spr.pivot_x = x as f32;
                    spr.pivot_y = y as f32;
                }
            }
            ObjectBackend::Gfx => {
                let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                let _ =
                    gfx.object_set_center(images, layers, stage_idx, obj_runtime_slot as i64, x, y);
            }
            _ => {}
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_center_rep != 0 && op == ctx.ids.obj_set_center_rep {
        let x = script_args.first().and_then(as_i64).unwrap_or(0);
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
        let z = script_args.get(2).and_then(as_i64);
        if ctx.ids.obj_center_rep_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_rep_x, x);
        }
        if ctx.ids.obj_center_rep_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_rep_y, y);
        }
        if let Some(zv) = z
            && ctx.ids.obj_center_rep_z != 0
        {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_rep_z, zv);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_scale != 0 && op == ctx.ids.obj_set_scale {
        let x = script_args.first().and_then(as_i64).unwrap_or(0);
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
        let z = script_args.get(2).and_then(as_i64);
        if ctx.ids.obj_scale_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_x, x);
        }
        if ctx.ids.obj_scale_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_y, y);
        }
        if let Some(zv) = z
            && ctx.ids.obj_scale_z != 0
        {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_z, zv);
        }
        match obj.backend {
            ObjectBackend::Rect {
                layer_id,
                sprite_id,
                ..
            } => {
                if let Some(layer) = ctx.layers.layer_mut(layer_id)
                    && let Some(spr) = layer.sprite_mut(sprite_id)
                {
                    spr.scale_x = x as f32 / 1000.0;
                    spr.scale_y = y as f32 / 1000.0;
                }
            }
            ObjectBackend::Gfx => {
                let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                let _ =
                    gfx.object_set_scale(images, layers, stage_idx, obj_runtime_slot as i64, x, y);
            }
            _ => {}
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_rotate != 0 && op == ctx.ids.obj_set_rotate {
        let x = script_args.first().and_then(as_i64).unwrap_or(0);
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
        let z = script_args.get(2).and_then(as_i64);
        if ctx.ids.obj_rotate_x != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_x, x);
        }
        if ctx.ids.obj_rotate_y != 0 {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_y, y);
        }
        if let Some(zv) = z
            && ctx.ids.obj_rotate_z != 0
        {
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_z, zv);
        }
        if let Some(zv) = z {
            match obj.backend {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.rotate = zv as f32 * std::f32::consts::PI / 1800.0;
                    }
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_rotate(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        zv,
                    );
                }
                _ => {}
            }
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_clip != 0 && op == ctx.ids.obj_set_clip {
        // (use, left, top, right, bottom)
        if script_args.len() >= 5 {
            let use_flag = script_args.first().and_then(as_i64).unwrap_or(0);
            let left = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let top = script_args.get(2).and_then(as_i64).unwrap_or(0);
            let right = script_args.get(3).and_then(as_i64).unwrap_or(0);
            let bottom = script_args.get(4).and_then(as_i64).unwrap_or(0);
            if ctx.ids.obj_clip_use != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_use, use_flag);
            }
            if ctx.ids.obj_clip_left != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_left, left);
            }
            if ctx.ids.obj_clip_top != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_top, top);
            }
            if ctx.ids.obj_clip_right != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_right, right);
            }
            if ctx.ids.obj_clip_bottom != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_bottom, bottom);
            }
            match obj.backend {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.dst_clip = if use_flag != 0 {
                            Some(crate::layer::ClipRect {
                                left: left as i32,
                                top: top as i32,
                                right: right as i32,
                                bottom: bottom as i32,
                            })
                        } else {
                            None
                        };
                    }
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_clip(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        use_flag,
                        left,
                        top,
                        right,
                        bottom,
                    );
                }
                _ => {}
            }
            sync_object_dst_clip_backend(ctx, obj, stage_idx, obj_runtime_slot);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if ctx.ids.obj_set_src_clip != 0 && op == ctx.ids.obj_set_src_clip {
        // (use, left, top, right, bottom)
        if script_args.len() >= 5 {
            let use_flag = script_args.first().and_then(as_i64).unwrap_or(0);
            let left = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let top = script_args.get(2).and_then(as_i64).unwrap_or(0);
            let right = script_args.get(3).and_then(as_i64).unwrap_or(0);
            let bottom = script_args.get(4).and_then(as_i64).unwrap_or(0);
            if ctx.ids.obj_src_clip_use != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_use, use_flag);
            }
            if ctx.ids.obj_src_clip_left != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_left, left);
            }
            if ctx.ids.obj_src_clip_top != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_top, top);
            }
            if ctx.ids.obj_src_clip_right != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_right, right);
            }
            if ctx.ids.obj_src_clip_bottom != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_bottom, bottom);
            }
            match obj.backend {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.src_clip = if use_flag != 0 {
                            Some(crate::layer::ClipRect {
                                left: left as i32,
                                top: top as i32,
                                right: right as i32,
                                bottom: bottom as i32,
                            })
                        } else {
                            None
                        };
                    }
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_src_clip(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        use_flag,
                        left,
                        top,
                        right,
                        bottom,
                    );
                }
                _ => {}
            }
            sync_object_src_clip_backend(ctx, obj, stage_idx, obj_runtime_slot);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    {
        let mesh_anim_str_ids = [
            ctx.ids.obj_mesh_anim_clip_name,
            ctx.ids.obj_mesh_anim_blend_clip_name,
        ];
        if mesh_anim_str_ids.iter().any(|&id| id != 0 && op == id) {
            if let Some(s) = rhs.and_then(as_str).or_else(|| {
                if al_id == Some(1) && script_args.len() == 1 {
                    script_args.first().and_then(as_str)
                } else {
                    None
                }
            }) {
                let text = s.to_string();
                obj.set_str_prop(&ctx.ids, op, text.clone());
                let mut next = obj.mesh_animation_state.clone();
                if ctx.ids.obj_mesh_anim_clip_name != 0 && op == ctx.ids.obj_mesh_anim_clip_name {
                    next.change_animation_clip(Some(text), None);
                    if ctx.ids.obj_mesh_anim_clip != 0 {
                        obj.set_int_prop(&ctx.ids, ctx.ids.obj_mesh_anim_clip, -1);
                    }
                } else if ctx.ids.obj_mesh_anim_blend_clip_name != 0
                    && op == ctx.ids.obj_mesh_anim_blend_clip_name
                {
                    next.blend_clip_name = Some(text);
                    next.blend_clip_index = None;
                    if ctx.ids.obj_mesh_anim_blend_clip != 0 {
                        obj.set_int_prop(&ctx.ids, ctx.ids.obj_mesh_anim_blend_clip, -1);
                    }
                }
                obj.set_mesh_animation_state(next);
                ctx.stack.push(Value::Int(0));
            } else {
                let out = if ctx.ids.obj_mesh_anim_clip_name != 0
                    && op == ctx.ids.obj_mesh_anim_clip_name
                {
                    obj.mesh_animation_state
                        .clip_name
                        .clone()
                        .unwrap_or_default()
                } else if ctx.ids.obj_mesh_anim_blend_clip_name != 0
                    && op == ctx.ids.obj_mesh_anim_blend_clip_name
                {
                    obj.mesh_animation_state
                        .blend_clip_name
                        .clone()
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                ctx.stack.push(Value::Str(out));
            }
            return true;
        }

        let mesh_anim_int_ids = [
            ctx.ids.obj_mesh_anim_clip,
            ctx.ids.obj_mesh_anim_rate,
            ctx.ids.obj_mesh_anim_time_offset,
            ctx.ids.obj_mesh_anim_pause,
            ctx.ids.obj_mesh_anim_hold_time,
            ctx.ids.obj_mesh_anim_shift_time,
            ctx.ids.obj_mesh_anim_loop,
            ctx.ids.obj_mesh_anim_blend_clip,
            ctx.ids.obj_mesh_anim_blend_weight,
        ];
        if mesh_anim_int_ids.iter().any(|&id| id != 0 && op == id) {
            let set_v = rhs.and_then(as_i64).or_else(|| {
                if al_id == Some(1) && script_args.len() == 1 {
                    script_args.first().and_then(as_i64)
                } else {
                    None
                }
            });
            if let Some(v) = set_v {
                obj.set_int_prop(&ctx.ids, op, v);
                let mut next = obj.mesh_animation_state.clone();
                if ctx.ids.obj_mesh_anim_clip != 0 && op == ctx.ids.obj_mesh_anim_clip {
                    let clip_index = if v >= 0 { Some(v as usize) } else { None };
                    next.change_animation_clip(None, clip_index);
                    if ctx.ids.obj_mesh_anim_clip_name != 0 {
                        obj.remove_str_prop(&ctx.ids, ctx.ids.obj_mesh_anim_clip_name);
                    }
                } else if ctx.ids.obj_mesh_anim_rate != 0 && op == ctx.ids.obj_mesh_anim_rate {
                    next.rate = (v as f32) / 1000.0;
                } else if ctx.ids.obj_mesh_anim_time_offset != 0
                    && op == ctx.ids.obj_mesh_anim_time_offset
                {
                    next.time_offset_sec = (v as f32) / 1000.0;
                } else if ctx.ids.obj_mesh_anim_pause != 0 && op == ctx.ids.obj_mesh_anim_pause {
                    next.paused = v != 0;
                    next.is_anim = !next.paused;
                } else if ctx.ids.obj_mesh_anim_hold_time != 0
                    && op == ctx.ids.obj_mesh_anim_hold_time
                {
                    next.hold_time_sec = ((v as f32) / 1000.0).max(0.0);
                    next.time_sec = if next.rate > 0.0 {
                        next.hold_time_sec / next.rate.max(0.000_001)
                    } else {
                        0.0
                    };
                } else if ctx.ids.obj_mesh_anim_shift_time != 0
                    && op == ctx.ids.obj_mesh_anim_shift_time
                {
                    next.set_anim_shift_time_sec(((v as f32) / 1000.0).max(0.0));
                } else if ctx.ids.obj_mesh_anim_loop != 0 && op == ctx.ids.obj_mesh_anim_loop {
                    next.looped = v != 0;
                } else if ctx.ids.obj_mesh_anim_blend_clip != 0
                    && op == ctx.ids.obj_mesh_anim_blend_clip
                {
                    next.blend_clip_index = if v >= 0 { Some(v as usize) } else { None };
                    next.blend_clip_name = None;
                    if ctx.ids.obj_mesh_anim_blend_clip_name != 0 {
                        obj.remove_str_prop(&ctx.ids, ctx.ids.obj_mesh_anim_blend_clip_name);
                    }
                } else if ctx.ids.obj_mesh_anim_blend_weight != 0
                    && op == ctx.ids.obj_mesh_anim_blend_weight
                {
                    next.blend_weight = ((v as f32) / 1000.0).clamp(0.0, 1.0);
                }
                obj.set_mesh_animation_state(next);
                ctx.stack.push(Value::Int(0));
            } else {
                let out = if ctx.ids.obj_mesh_anim_clip != 0 && op == ctx.ids.obj_mesh_anim_clip {
                    obj.mesh_animation_state
                        .clip_index
                        .map(|v| v as i64)
                        .unwrap_or(-1)
                } else if ctx.ids.obj_mesh_anim_rate != 0 && op == ctx.ids.obj_mesh_anim_rate {
                    (obj.mesh_animation_state.rate * 1000.0).round() as i64
                } else if ctx.ids.obj_mesh_anim_time_offset != 0
                    && op == ctx.ids.obj_mesh_anim_time_offset
                {
                    (obj.mesh_animation_state.time_offset_sec * 1000.0).round() as i64
                } else if ctx.ids.obj_mesh_anim_pause != 0 && op == ctx.ids.obj_mesh_anim_pause {
                    if obj.mesh_animation_state.paused {
                        1
                    } else {
                        0
                    }
                } else if ctx.ids.obj_mesh_anim_hold_time != 0
                    && op == ctx.ids.obj_mesh_anim_hold_time
                {
                    (obj.mesh_animation_state.hold_time_sec * 1000.0).round() as i64
                } else if ctx.ids.obj_mesh_anim_shift_time != 0
                    && op == ctx.ids.obj_mesh_anim_shift_time
                {
                    (obj.mesh_animation_state.anim_shift_time_sec * 1000.0).round() as i64
                } else if ctx.ids.obj_mesh_anim_loop != 0 && op == ctx.ids.obj_mesh_anim_loop {
                    if obj.mesh_animation_state.looped {
                        1
                    } else {
                        0
                    }
                } else if ctx.ids.obj_mesh_anim_blend_clip != 0
                    && op == ctx.ids.obj_mesh_anim_blend_clip
                {
                    obj.mesh_animation_state
                        .blend_clip_index
                        .map(|v| v as i64)
                        .unwrap_or(-1)
                } else if ctx.ids.obj_mesh_anim_blend_weight != 0
                    && op == ctx.ids.obj_mesh_anim_blend_weight
                {
                    (obj.mesh_animation_state.blend_weight * 1000.0).round() as i64
                } else {
                    obj.lookup_int_prop(&ctx.ids, op).unwrap_or(0)
                };
                ctx.stack.push(Value::Int(out));
            }
            return true;
        }
    }

    // Simple int properties that do not currently affect the renderer.
    {
        let simple_ids = [
            ctx.ids.obj_world,
            ctx.ids.obj_x_rep,
            ctx.ids.obj_y_rep,
            ctx.ids.obj_z_rep,
            ctx.ids.obj_center_x,
            ctx.ids.obj_center_y,
            ctx.ids.obj_center_z,
            ctx.ids.obj_center_rep_x,
            ctx.ids.obj_center_rep_y,
            ctx.ids.obj_center_rep_z,
            ctx.ids.obj_scale_x,
            ctx.ids.obj_scale_y,
            ctx.ids.obj_scale_z,
            ctx.ids.obj_rotate_x,
            ctx.ids.obj_rotate_y,
            ctx.ids.obj_rotate_z,
            ctx.ids.obj_clip_use,
            ctx.ids.obj_clip_left,
            ctx.ids.obj_clip_top,
            ctx.ids.obj_clip_right,
            ctx.ids.obj_clip_bottom,
            ctx.ids.obj_src_clip_use,
            ctx.ids.obj_src_clip_left,
            ctx.ids.obj_src_clip_top,
            ctx.ids.obj_src_clip_right,
            ctx.ids.obj_src_clip_bottom,
            ctx.ids.obj_tr,
            ctx.ids.obj_tr_rep,
            ctx.ids.obj_mono,
            ctx.ids.obj_reverse,
            ctx.ids.obj_bright,
            ctx.ids.obj_dark,
            ctx.ids.obj_color_r,
            ctx.ids.obj_color_g,
            ctx.ids.obj_color_b,
            ctx.ids.obj_color_rate,
            ctx.ids.obj_color_add_r,
            ctx.ids.obj_color_add_g,
            ctx.ids.obj_color_add_b,
            ctx.ids.obj_mask_no,
            ctx.ids.obj_tonecurve_no,
            ctx.ids.obj_culling,
            ctx.ids.obj_alpha_test,
            ctx.ids.obj_alpha_blend,
            ctx.ids.obj_blend,
            ctx.ids.obj_light_no,
            ctx.ids.obj_fog_use,
        ];

        if simple_ids.iter().any(|&id| id != 0 && op == id) {
            let set_v = rhs.and_then(as_i64).or_else(|| {
                if al_id == Some(1) && script_args.len() == 1 {
                    script_args.first().and_then(as_i64)
                } else {
                    None
                }
            });
            if let Some(v) = set_v {
                if ctx.ids.obj_tr != 0 && op == ctx.ids.obj_tr {
                    trace_config_visual_prop_write(
                        ctx,
                        stage_idx,
                        obj_u,
                        obj_runtime_slot,
                        obj,
                        "TR",
                        obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr),
                        v,
                        "OBJECT.TR",
                    );
                } else if ctx.ids.obj_tr_rep != 0 && op == ctx.ids.obj_tr_rep {
                    trace_config_visual_prop_write(
                        ctx,
                        stage_idx,
                        obj_u,
                        obj_runtime_slot,
                        obj,
                        "TR_REP",
                        obj.get_int_prop(&ctx.ids, ctx.ids.obj_tr_rep),
                        v,
                        "OBJECT.TR_REP",
                    );
                }
                obj.set_int_prop(&ctx.ids, op, v);
                if ctx.ids.obj_alpha_test != 0 && op == ctx.ids.obj_alpha_test {
                    obj.button.alpha_test = v != 0;
                }
                if op == ctx.ids.obj_clip_use
                    || op == ctx.ids.obj_clip_left
                    || op == ctx.ids.obj_clip_top
                    || op == ctx.ids.obj_clip_right
                    || op == ctx.ids.obj_clip_bottom
                {
                    sync_object_dst_clip_backend(ctx, obj, stage_idx, obj_runtime_slot);
                }
                if op == ctx.ids.obj_src_clip_use
                    || op == ctx.ids.obj_src_clip_left
                    || op == ctx.ids.obj_src_clip_top
                    || op == ctx.ids.obj_src_clip_right
                    || op == ctx.ids.obj_src_clip_bottom
                {
                    sync_object_src_clip_backend(ctx, obj, stage_idx, obj_runtime_slot);
                }
                if op == ctx.ids.obj_tr
                    || op == ctx.ids.obj_mono
                    || op == ctx.ids.obj_reverse
                    || op == ctx.ids.obj_bright
                    || op == ctx.ids.obj_dark
                    || op == ctx.ids.obj_color_rate
                    || op == ctx.ids.obj_color_add_r
                    || op == ctx.ids.obj_color_add_g
                    || op == ctx.ids.obj_color_add_b
                    || op == ctx.ids.obj_color_r
                    || op == ctx.ids.obj_color_g
                    || op == ctx.ids.obj_color_b
                    || op == ctx.ids.obj_blend
                    || op == ctx.ids.obj_light_no
                    || op == ctx.ids.obj_fog_use
                {
                    match obj.backend.clone() {
                        ObjectBackend::Gfx => {
                            let (gfx, images, layers) =
                                (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                            if op == ctx.ids.obj_tr {
                                let _ = gfx.object_set_tr(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_mono {
                                let _ = gfx.object_set_mono(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_reverse {
                                let _ = gfx.object_set_reverse(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_bright {
                                let _ = gfx.object_set_bright(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_dark {
                                let _ = gfx.object_set_dark(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_color_rate {
                                let _ = gfx.object_set_color_rate(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_color_add_r {
                                let g = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_g);
                                let b = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_b);
                                let _ = gfx.object_set_color_add(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                    g,
                                    b,
                                );
                            } else if op == ctx.ids.obj_color_add_g {
                                let r = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_r);
                                let b = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_b);
                                let _ = gfx.object_set_color_add(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    r,
                                    v,
                                    b,
                                );
                            } else if op == ctx.ids.obj_color_add_b {
                                let r = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_r);
                                let g = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_add_g);
                                let _ = gfx.object_set_color_add(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    r,
                                    g,
                                    v,
                                );
                            } else if op == ctx.ids.obj_color_r {
                                let g = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_g);
                                let b = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_b);
                                let _ = gfx.object_set_color(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                    g,
                                    b,
                                );
                            } else if op == ctx.ids.obj_color_g {
                                let r = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_r);
                                let b = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_b);
                                let _ = gfx.object_set_color(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    r,
                                    v,
                                    b,
                                );
                            } else if op == ctx.ids.obj_color_b {
                                let r = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_r);
                                let g = obj.get_int_prop(&ctx.ids, ctx.ids.obj_color_g);
                                let _ = gfx.object_set_color(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    r,
                                    g,
                                    v,
                                );
                            } else if op == ctx.ids.obj_blend {
                                let _ = gfx.object_set_blend(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_light_no {
                                let _ = gfx.object_set_light_no(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            } else if op == ctx.ids.obj_fog_use {
                                let _ = gfx.object_set_fog_use(
                                    images,
                                    layers,
                                    stage_idx,
                                    obj_runtime_slot as i64,
                                    v,
                                );
                            }
                        }
                        backend => {
                            let ids = ctx.ids.clone();
                            mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                                sync_sprite_visual_from_object_props(&ids, obj, sprite);
                            });
                        }
                    }
                }
                ctx.stack.push(Value::Int(0));
            } else {
                let value = obj
                    .runtime
                    .prop_events
                    .get(ctx.ids.object_op_tables().prop_target(op))
                    .map_or_else(
                        || obj.get_int_prop(&ctx.ids, op),
                        |event| i64::from(event.get_value()),
                    );
                ctx.stack.push(Value::Int(value));
            }
            return true;
        }
    }

    // Query helpers.
    if ctx.ids.obj_get_pat_cnt != 0 && op == ctx.ids.obj_get_pat_cnt {
        // Only PCT and NUMBER expose their texture count to scripts.
        if !matches!(obj.object_type, 2 | 5) {
            ctx.stack.push(Value::Int(0));
            return true;
        }
        let cnt = bound_object_album(ctx, obj, stage_idx, obj_runtime_slot)
            .or_else(|| {
                obj.file_name
                    .as_deref()
                    .and_then(|name| ctx.images.load_g00(name, 0).ok())
            })
            .map_or(0, |id| ctx.images.album_len(&id) as i64);
        ctx.stack.push(Value::Int(cnt));
        return true;
    }

    if compact_size_alias_x
        || compact_size_alias_y
        || (ctx.ids.obj_get_size_x != 0 && op == ctx.ids.obj_get_size_x)
        || (ctx.ids.obj_get_size_y != 0 && op == ctx.ids.obj_get_size_y)
        || (ctx.ids.obj_get_size_z != 0 && op == ctx.ids.obj_get_size_z)
    {
        // C_elm_object::get_size_* dispatches on the logical type. A solid
        // rectangle shares its backend with captures but has no texture album.
        let cut = if al_id == Some(1) {
            script_args.first().and_then(as_i64).unwrap_or(0)
        } else {
            0
        };
        let (sx, sy, sz) = match obj.object_type {
            2 | 5 => {
                let image = if let Some(album) =
                    bound_object_album(ctx, obj, stage_idx, obj_runtime_slot)
                {
                    usize::try_from(cut)
                        .ok()
                        .and_then(|pat| album.album_cut(pat))
                } else {
                    obj.file_name
                        .as_deref()
                        .and_then(|name| ctx.images.load_g00(name, u32::try_from(cut).ok()?).ok())
                };
                image
                    .and_then(|id| ctx.images.original_size(&id))
                    .map_or((0, 0, 0), |(w, h)| (i64::from(w), i64::from(h), 0))
            }
            6 => obj
                .file_name
                .as_deref()
                .and_then(|name| {
                    match load_mesh_asset(&ctx.project_dir, ctx.images.current_append_dir(), name) {
                        Ok(asset) => Some(asset.bounds_size()),
                        Err(e) => {
                            log::error!("object.get_size mesh load failed '{name}': {e}");
                            None
                        }
                    }
                })
                .map_or((0, 0, 0), |[x, y, z]| (x as i64, y as i64, z as i64)),
            8 | 10 | 11 if cut == 0 => match obj.backend {
                ObjectBackend::Rect { width, height, .. } => {
                    (i64::from(width), i64::from(height), 0)
                }
                _ => (0, 0, 0),
            },
            9 if cut == 0 => (i64::from(obj.movie.width), i64::from(obj.movie.height), 0),
            12 => (obj.emote.width, obj.emote.height, 0),
            _ => (0, 0, 0),
        };

        if compact_size_alias_x || (ctx.ids.obj_get_size_x != 0 && op == ctx.ids.obj_get_size_x) {
            ctx.stack.push(Value::Int(sx));
            if sg_title_hit_trace_enabled()
                && let Some(name) = obj.file_name.as_deref()
            {
                eprintln!(
                    "[SG_TITLE_HIT_TRACE] GET_SIZE_X file={} al_id={:?} pat={} -> {}",
                    name, al_id, cut, sx
                );
            }
        } else if compact_size_alias_y
            || (ctx.ids.obj_get_size_y != 0 && op == ctx.ids.obj_get_size_y)
        {
            ctx.stack.push(Value::Int(sy));
            if sg_title_hit_trace_enabled()
                && let Some(name) = obj.file_name.as_deref()
            {
                eprintln!(
                    "[SG_TITLE_HIT_TRACE] GET_SIZE_Y file={} al_id={:?} pat={} -> {}",
                    name, al_id, cut, sy
                );
            }
        } else {
            ctx.stack.push(Value::Int(sz));
        }
        return true;
    }

    if (ctx.ids.obj_get_pixel_color_r != 0 && op == ctx.ids.obj_get_pixel_color_r)
        || (ctx.ids.obj_get_pixel_color_g != 0 && op == ctx.ids.obj_get_pixel_color_g)
        || (ctx.ids.obj_get_pixel_color_b != 0 && op == ctx.ids.obj_get_pixel_color_b)
        || (ctx.ids.obj_get_pixel_color_a != 0 && op == ctx.ids.obj_get_pixel_color_a)
    {
        // C++ dispatch: al_id 0 uses cut_no=0, al_id 1 uses the third argument.
        // Unsupported object types, missing textures, out-of-range pixels, or unsupported overloads return 0.
        let channel = if ctx.ids.obj_get_pixel_color_r != 0 && op == ctx.ids.obj_get_pixel_color_r {
            0usize
        } else if ctx.ids.obj_get_pixel_color_g != 0 && op == ctx.ids.obj_get_pixel_color_g {
            1usize
        } else if ctx.ids.obj_get_pixel_color_b != 0 && op == ctx.ids.obj_get_pixel_color_b {
            2usize
        } else {
            3usize
        };
        let out = match al_id {
            Some(0) | None => {
                let x = script_args.first().and_then(as_i64).unwrap_or(0);
                let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
                sample_object_pixel_component(
                    ctx,
                    obj,
                    stage_idx,
                    obj_runtime_slot,
                    x,
                    y,
                    0,
                    channel,
                )
            }
            Some(1) => {
                let x = script_args.first().and_then(as_i64).unwrap_or(0);
                let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
                let cut_no = script_args.get(2).and_then(as_i64).unwrap_or(0);
                sample_object_pixel_component(
                    ctx,
                    obj,
                    stage_idx,
                    obj_runtime_slot,
                    x,
                    y,
                    cut_no,
                    channel,
                )
            }
            _ => 0,
        };
        ctx.stack.push(Value::Int(out));
        return true;
    }

    if op == constants::elm_value::OBJECT_SET_CHILD_SORT_TYPE_DEFAULT {
        obj.base.child_sort_type = 0;
        ctx.stack.push(Value::Int(0));
        return true;
    }
    if op == constants::elm_value::OBJECT_SET_CHILD_SORT_TYPE_TEST {
        obj.base.child_sort_type = 1;
        ctx.stack.push(Value::Int(0));
        return true;
    }

    // ------------------------------------------------------------------
    // E-mote.  These follow cmd_object.cpp/C_elm_object exactly: the eight
    // slots are Siglus-side references to player timelines, not eight players.
    // ------------------------------------------------------------------
    if op == constants::elm_value::OBJECT_EMOTE_PLAY_TIMELINE {
        let buf = script_args.first().and_then(as_i64).unwrap_or(-1);
        let timeline = script_args.get(1).and_then(|v| v.as_str()).unwrap_or("");
        let option = if al_id.unwrap_or(0) >= 1 || script_args.len() >= 3 {
            script_args.get(2).and_then(as_i64).unwrap_or(0)
        } else {
            0
        };
        if (0..8).contains(&buf) {
            let idx = buf as usize;
            let old = std::mem::take(&mut obj.emote.timeline_names[idx]);
            obj.emote.timeline_options[idx] = 0;

            if !old.is_empty()
                && !obj.emote.timeline_names.iter().any(|name| name == &old)
                && let Some(runtime) = obj.emote.runtime.as_mut()
                && let Err(err) = runtime.stop_timeline(&old)
            {
                log::error!("OBJECT.EMOTE_PLAY_TIMELINE StopTimeline({old:?}) failed: {err:#}");
            }

            if !timeline.is_empty()
                && !obj.emote.timeline_names.iter().any(|name| name == timeline)
                && let Some(runtime) = obj.emote.runtime.as_mut()
                && let Err(err) = runtime.play_timeline(timeline, option)
            {
                log::error!(
                    "OBJECT.EMOTE_PLAY_TIMELINE PlayTimeline({timeline:?}) failed: {err:#}"
                );
            }
            obj.emote.timeline_names[idx] = timeline.to_string();
            obj.emote.timeline_options[idx] = option;
            refresh_emote_sprite(ctx, obj);
        }
        push_ok(ctx, ret_form);
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_STOP_TIMELINE {
        if al_id.unwrap_or(0) == 0 && script_args.is_empty() {
            obj.emote.timeline_names = std::array::from_fn(|_| String::new());
            obj.emote.timeline_options = [0; 8];
            if let Some(runtime) = obj.emote.runtime.as_mut()
                && let Err(err) = runtime.stop_all_timelines()
            {
                log::error!("OBJECT.EMOTE_STOP_TIMELINE StopTimeline() failed: {err:#}");
            }
        } else {
            let buf = script_args.first().and_then(as_i64).unwrap_or(-1);
            if (0..8).contains(&buf) {
                let idx = buf as usize;
                let old = std::mem::take(&mut obj.emote.timeline_names[idx]);
                obj.emote.timeline_options[idx] = 0;
                if !old.is_empty() && !obj.emote.timeline_names.iter().any(|name| name == &old) {
                    // The original emote_stop_timeline(buf) invokes the
                    // no-argument StopTimeline overload when the last slot
                    // reference disappears.
                    if let Some(runtime) = obj.emote.runtime.as_mut()
                        && let Err(err) = runtime.stop_all_timelines()
                    {
                        log::error!("OBJECT.EMOTE_STOP_TIMELINE StopTimeline() failed: {err:#}");
                    }
                }
            }
        }
        refresh_emote_sprite(ctx, obj);
        push_ok(ctx, ret_form);
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_CHECK_PLAYING {
        ctx.stack
            .push(Value::Int(if obj.emote.is_animating() { 1 } else { 0 }));
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_WAIT_PLAYING
        || op == constants::elm_value::OBJECT_EMOTE_WAIT_PLAYING_KEY
    {
        let key_skip = op == constants::elm_value::OBJECT_EMOTE_WAIT_PLAYING_KEY;
        ctx.wait.wait_object_emote(
            current_stage_form_id(ctx),
            stage_idx,
            obj_runtime_slot,
            key_skip,
            key_skip,
        );
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_SKIP {
        if let Some(runtime) = obj.emote.runtime.as_mut()
            && let Err(err) = runtime.skip()
        {
            log::error!("OBJECT.EMOTE_SKIP failed: {err:#}");
        }
        refresh_emote_sprite(ctx, obj);
        push_ok(ctx, ret_form);
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_PASS {
        if let Some(runtime) = obj.emote.runtime.as_mut()
            && let Err(err) = runtime.pass()
        {
            log::error!("OBJECT.EMOTE_PASS failed: {err:#}");
        }
        refresh_emote_sprite(ctx, obj);
        push_ok(ctx, ret_form);
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_KOE_CHARA_NO {
        if al_id == Some(1) || rhs.is_some() || !script_args.is_empty() {
            if let Some(v) = rhs
                .and_then(as_i64)
                .or_else(|| script_args.first().and_then(as_i64))
            {
                obj.emote.koe_chara_no = v;
            }
            push_ok(ctx, ret_form);
        } else {
            ctx.stack.push(Value::Int(obj.emote.koe_chara_no));
        }
        return true;
    }

    if op == constants::elm_value::OBJECT_EMOTE_MOUTH_VOLUME {
        if al_id == Some(1) || rhs.is_some() || !script_args.is_empty() {
            if let Some(v) = rhs
                .and_then(as_i64)
                .or_else(|| script_args.first().and_then(as_i64))
            {
                obj.emote.koe_mouth_volume = v;
            }
            push_ok(ctx, ret_form);
        } else {
            ctx.stack.push(Value::Int(obj.emote.koe_mouth_volume));
        }
        return true;
    }

    // def_element_Siglus.h declares raw OBJECT op 173 as __IAPP_DUMMY:
    //   ELEMENT(COMMAND, OBJECT, INT, __IAPP_DUMMY, 0, 0, 173,
    //           "0:int,int,int,int,int,int,int,int,int,int;")
    // It is therefore a defined compatibility command, not an unknown OBJECT
    // element.  The desktop cmd_object.cpp snapshot has no handler for the
    // iApp-only placeholder, but Rewrite+ scene data can still execute it.
    // Preserve the declared INT return contract while leaving genuinely
    // unknown OBJECT opcodes on the fatal path below.
    if op == constants::elm_value::OBJECT___IAPP_DUMMY {
        ctx.stack.push(Value::Int(0));
        return true;
    }

    let k = resolve_object_op(&ctx.ids, op);
    match k {
        ObjectOpKind::Init => {
            // INIT => reinit(true)
            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
            obj.runtime.child_objects.clear();
            obj.init_type_like();
            obj.init_param_like();
            // reinit(true) leaves the fixed slot use_flag untouched but the
            // mutable object payload is type NONE.
            obj.used = false;
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::Free => {
            // C++ C_elm_object::free() => init_type(true), whose free path is
            // free_type(false): release only this object's type resources.
            // CHILD objects remain intact.  Recursive release belongs to
            // reinit(true)/copy(..., true), not OBJECT.FREE.
            object_init_type_free_self_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
            obj.used = false;
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::InitParam => {
            // INIT_PARAM => init_param(true)
            obj.init_param_like();
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::ClearButton => {
            obj.button.clear();
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::SetButton => {
            // Should have been handled by the early SetButton path.
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::SetButtonGroup => {
            // Should have been handled by the early SetButtonGroup path.
            ctx.stack.push(Value::Int(0));
            true
        }
        ObjectOpKind::CreateCopyFrom => {
            // CREATE_COPY_FROM is handled before the match after cloning the source object.
            // If the source element could not be resolved, match C++ command behavior by
            // returning from the command without falling into Unknown.
            push_ok(ctx, ret_form);
            true
        }

        ObjectOpKind::CreateRect => {
            if script_args.len() < 8 {
                push_ok(ctx, ret_form);
                return true;
            }
            let l = script_args.first().and_then(as_i64).unwrap_or(0);
            let t = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let r = script_args.get(2).and_then(as_i64).unwrap_or(l);
            let b = script_args.get(3).and_then(as_i64).unwrap_or(t);

            let rr = script_args
                .get(4)
                .and_then(as_i64)
                .unwrap_or(0)
                .clamp(0, 255) as u8;
            let gg = script_args
                .get(5)
                .and_then(as_i64)
                .unwrap_or(0)
                .clamp(0, 255) as u8;
            let bb = script_args
                .get(6)
                .and_then(as_i64)
                .unwrap_or(0)
                .clamp(0, 255) as u8;
            let aa = script_args
                .get(7)
                .and_then(as_i64)
                .unwrap_or(255)
                .clamp(0, 255) as u8;

            // optional args depend on al_id; here we derive from argc.
            let disp = if script_args.len() >= 9 {
                script_args.get(8).and_then(as_i64).unwrap_or(0) != 0
            } else {
                false
            };
            let (x, y) = if script_args.len() >= 11 {
                (
                    script_args.get(9).and_then(as_i64).unwrap_or(0) as i32,
                    script_args.get(10).and_then(as_i64).unwrap_or(0) as i32,
                )
            } else {
                (0, 0)
            };

            let w = (l.abs_diff(r)).clamp(1, 32767) as u32;
            let h = (t.abs_diff(b)).clamp(1, 32767) as u32;

            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);

            let layer_id = stage.ensure_rect_layer(ctx, stage_idx);
            let Some(sprite_id) = ctx
                .layers
                .layer_mut(layer_id)
                .map(|layer| layer.create_sprite())
            else {
                push_ok(ctx, ret_form);
                return true;
            };

            if let Some(layer) = ctx.layers.layer_mut(layer_id)
                && let Some(spr) = layer.sprite_mut(sprite_id)
            {
                let img = ctx.images.solid_rgba((rr, gg, bb, aa));
                spr.image_id = Some(img);
                spr.fit = SpriteFit::PixelRect;
                spr.size_mode = SpriteSizeMode::Explicit {
                    width: w,
                    height: h,
                };
                spr.visible = disp;
                spr.x = x;
                spr.y = y;
            }

            obj.used = true;
            obj.backend = ObjectBackend::Rect {
                layer_id,
                sprite_id,
                width: w,
                height: h,
            };
            obj.object_type = 1;
            obj.rect_param.left = l;
            obj.rect_param.top = t;
            obj.rect_param.right = r;
            obj.rect_param.bottom = b;
            obj.rect_param.color_argb =
                ((aa as u32) << 24) | ((rr as u32) << 16) | ((gg as u32) << 8) | bb as u32;
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp { 1 } else { 0 });
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x as i64);
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y as i64);
            }
            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::CreateString => {
            let Some(s0) = script_args.first().and_then(as_str) else {
                push_ok(ctx, ret_form);
                return true;
            };

            // optional disp and pos depend on al_id; derive from argc.
            let disp = if script_args.len() >= 2 {
                script_args.get(1).and_then(as_i64).unwrap_or(0) != 0
            } else {
                false
            };
            let (x, y) = if script_args.len() >= 4 {
                (
                    script_args.get(2).and_then(as_i64).unwrap_or(0),
                    script_args.get(3).and_then(as_i64).unwrap_or(0),
                )
            } else {
                (0, 0)
            };

            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);
            obj.init_type_like();
            obj.init_param_like();
            obj.used = true;
            obj.backend = ObjectBackend::None;
            obj.object_type = 3;
            obj.string_param = cpp_default_string_param(ctx);
            obj.string_value = Some(s0.to_string());

            // Preserve representable base params through the fixed object base state.
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp { 1 } else { 0 });
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);

            update_string_backend_with_layers(ctx, &mut *stage.rect_layers, obj, stage_idx);
            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::CreatePct => {
            let Some(file) = script_args.first().and_then(as_str) else {
                push_ok(ctx, ret_form);
                return true;
            };
            let (resource_file, tonecurve_no) = split_create_pct_file_name_like_cpp(file);

            // Original cmd_object.cpp uses fall-through by al_id:
            //   al_id==1 => disp
            //   al_id==2 => disp,x,y
            //   al_id==3 => disp,x,y,patno
            let argc = script_args.len();
            let disp = if overload_at_least(al_id, argc, 1, 2) {
                script_i64(script_args, 1, 0) != 0
            } else {
                false
            };
            let x = if overload_at_least(al_id, argc, 2, 4) {
                script_i64(script_args, 2, 0)
            } else {
                0
            };
            let y = if overload_at_least(al_id, argc, 2, 4) {
                script_i64(script_args, 3, 0)
            } else {
                0
            };
            let patno = if overload_at_least(al_id, argc, 3, 5) {
                script_i64(script_args, 4, 0)
            } else {
                0
            };
            sg_debug_stage!(
                "stage={} obj={} CREATE file={} al_id={:?} disp={} x={} y={} patno={}",
                stage_idx,
                obj_u,
                file,
                al_id,
                disp,
                x,
                y,
                patno
            );
            if object_file_is_cgm(file) || (30..=59).contains(&obj_runtime_slot) {
                sg_cgm_coord_trace!(
                    ctx,
                    "OBJECT.CREATE stage={} obj={} runtime_slot={} file={} al_id={:?} disp={} x={} y={} patno={} old_backend={:?}",
                    stage_idx,
                    obj_u,
                    obj_runtime_slot,
                    file,
                    al_id,
                    disp,
                    x,
                    y,
                    patno,
                    &obj.backend
                );
            }

            object_reinit_finish_free_like_cpp(ctx, obj, stage_idx, obj_runtime_slot);

            // Early Siglus system-script generations intentionally feed empty
            // background slots through OBJECT.CREATE.  Their observable behavior
            // is the reinit/clear above with no PCT backing created.  A later
            // engine generation added PCT_NOT_FOUND validation for the empty
            // argument, but valid non-empty CREATE behavior is identical.
            if file.is_empty() {
                sg_debug_stage!(
                    "stage={} obj={} CREATE(empty): clear-only compatibility path",
                    stage_idx,
                    obj_u
                );
                push_ok(ctx, ret_form);
                return true;
            }

            if let Some(tonecurve_no) = tonecurve_no {
                obj.base.tonecurve_no = tonecurve_no;
            }

            let create_result = {
                let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                gfx.object_create(
                    images,
                    layers,
                    stage_idx,
                    obj_runtime_slot as i64,
                    resource_file,
                    disp as i64,
                    x,
                    y,
                    patno,
                )
            };
            let create_ok = create_result.is_ok();
            if let Err(ref err) = create_result {
                ctx.unknown.record_note(&format!(
                    "OBJECT.CREATE.image.failed:stage={stage_idx}:slot={obj_u}:file={file}:patno={patno}:{err}"
                ));
                log::error!(
                    "OBJECT.CREATE PCT load failed: stage={} slot={} runtime_slot={} file={} patno={}: {err:#}",
                    stage_idx,
                    obj_u,
                    obj_runtime_slot,
                    file,
                    patno
                );
                clear_failed_gfx_backing(
                    ctx,
                    stage_idx,
                    obj_runtime_slot,
                    "OBJECT.CREATE PCT load failure",
                );
            }
            if create_ok && obj.nested_runtime_slot.is_some() {
                hide_embedded_gfx_backing(ctx, stage.embedded_tree, stage_idx, obj_runtime_slot);
            }
            obj.used = true;
            obj.backend = if create_ok {
                ObjectBackend::Gfx
            } else {
                ObjectBackend::None
            };
            obj.object_type = 2;
            obj.number_value = 0;
            obj.string_param = Default::default();
            obj.number_param = Default::default();
            obj.file_name = create_ok.then(|| resource_file.to_string());
            obj.string_value = None;
            if create_ok {
                mark_cgtable_look_from_object_create(
                    &mut ctx.tables,
                    ctx.globals.cg_table_off,
                    resource_file,
                );
            }
            obj.set_int_prop(&ctx.ids, ctx.ids.obj_disp, if disp { 1 } else { 0 });
            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
            }
            if ctx.ids.obj_patno != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_patno, patno);
            }
            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetPos => {
            let x = script_args.first().and_then(as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let z = script_args.get(2).and_then(as_i64);

            if (30..=59).contains(&obj_runtime_slot)
                || obj
                    .file_name
                    .as_deref()
                    .map(object_file_is_cgm)
                    .unwrap_or(false)
            {
                sg_cgm_coord_trace!(
                    ctx,
                    "OBJECT.SET_POS stage={} obj={} runtime_slot={} file={:?} x={} y={} z={:?} backend={:?}",
                    stage_idx,
                    obj_u,
                    obj_runtime_slot,
                    obj.file_name.as_deref(),
                    x,
                    y,
                    z,
                    &obj.backend
                );
            }

            if ctx.ids.obj_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
            }
            if ctx.ids.obj_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
            }
            if let Some(zv) = z
                && ctx.ids.obj_z != 0
            {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_z, zv);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.x = x as i32;
                        spr.y = y as i32;
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.x = x as i32;
                        sprite.y = y as i32;
                    });
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
                }
                ObjectBackend::Gfx => {
                    {
                        let (gfx, images, layers) =
                            (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                        let _ = gfx.object_set_pos(
                            images,
                            layers,
                            stage_idx,
                            obj_runtime_slot as i64,
                            x,
                            y,
                        );
                    }
                    if let Some(zv) = z {
                        let _ = ctx.gfx.object_set_z(stage_idx, obj_runtime_slot as i64, zv);
                    }
                }
                _ => {
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_x, x);
                    obj.set_int_prop(&ctx.ids, ctx.ids.obj_y, y);
                    if let Some(zv) = z
                        && ctx.ids.obj_z != 0
                    {
                        obj.set_int_prop(&ctx.ids, ctx.ids.obj_z, zv);
                    }
                }
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetCenter => {
            let x = script_args.first().and_then(as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let z = script_args.get(2).and_then(as_i64).unwrap_or(0);

            if ctx.ids.obj_center_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_x, x);
            }
            if ctx.ids.obj_center_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_y, y);
            }
            if ctx.ids.obj_center_z != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_center_z, z);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.pivot_x = x as f32;
                        spr.pivot_y = y as f32;
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.pivot_x = x as f32;
                        sprite.pivot_y = y as f32;
                    });
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_center(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        x,
                        y,
                    );
                }
                _ => {}
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetScale => {
            let x = script_args.first().and_then(as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let z = script_args.get(2).and_then(as_i64).unwrap_or(0);

            if ctx.ids.obj_scale_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_x, x);
            }
            if ctx.ids.obj_scale_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_y, y);
            }
            if ctx.ids.obj_scale_z != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_scale_z, z);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.scale_x = x as f32 / 1000.0;
                        spr.scale_y = y as f32 / 1000.0;
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.scale_x = x as f32 / 1000.0;
                        sprite.scale_y = y as f32 / 1000.0;
                    });
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_scale(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        x,
                        y,
                    );
                }
                _ => {}
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetRotate => {
            let x = script_args.first().and_then(as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let z = script_args.get(2).and_then(as_i64).unwrap_or(0);

            if ctx.ids.obj_rotate_x != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_x, x);
            }
            if ctx.ids.obj_rotate_y != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_y, y);
            }
            if ctx.ids.obj_rotate_z != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_rotate_z, z);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.rotate = z as f32 * std::f32::consts::PI / 1800.0;
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.rotate = z as f32 * std::f32::consts::PI / 1800.0;
                    });
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_rotate(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        z,
                    );
                }
                _ => {}
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetClip => {
            let use_flag = script_args.first().and_then(as_i64).unwrap_or(0);
            let left = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let top = script_args.get(2).and_then(as_i64).unwrap_or(0);
            let right = script_args.get(3).and_then(as_i64).unwrap_or(0);
            let bottom = script_args.get(4).and_then(as_i64).unwrap_or(0);

            if ctx.ids.obj_clip_use != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_use, use_flag);
            }
            if ctx.ids.obj_clip_left != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_left, left);
            }
            if ctx.ids.obj_clip_top != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_top, top);
            }
            if ctx.ids.obj_clip_right != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_right, right);
            }
            if ctx.ids.obj_clip_bottom != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_clip_bottom, bottom);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.dst_clip = if use_flag != 0 {
                            Some(crate::layer::ClipRect {
                                left: left as i32,
                                top: top as i32,
                                right: right as i32,
                                bottom: bottom as i32,
                            })
                        } else {
                            None
                        };
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    let clip = if use_flag != 0 {
                        Some(crate::layer::ClipRect {
                            left: left as i32,
                            top: top as i32,
                            right: right as i32,
                            bottom: bottom as i32,
                        })
                    } else {
                        None
                    };
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.dst_clip = clip;
                    });
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_clip(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        use_flag,
                        left,
                        top,
                        right,
                        bottom,
                    );
                }
                _ => {}
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::SetSrcClip => {
            let use_flag = script_args.first().and_then(as_i64).unwrap_or(0);
            let left = script_args.get(1).and_then(as_i64).unwrap_or(0);
            let top = script_args.get(2).and_then(as_i64).unwrap_or(0);
            let right = script_args.get(3).and_then(as_i64).unwrap_or(0);
            let bottom = script_args.get(4).and_then(as_i64).unwrap_or(0);

            if ctx.ids.obj_src_clip_use != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_use, use_flag);
            }
            if ctx.ids.obj_src_clip_left != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_left, left);
            }
            if ctx.ids.obj_src_clip_top != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_top, top);
            }
            if ctx.ids.obj_src_clip_right != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_right, right);
            }
            if ctx.ids.obj_src_clip_bottom != 0 {
                obj.set_int_prop(&ctx.ids, ctx.ids.obj_src_clip_bottom, bottom);
            }

            match obj.backend.clone() {
                ObjectBackend::Rect {
                    layer_id,
                    sprite_id,
                    ..
                } => {
                    if let Some(layer) = ctx.layers.layer_mut(layer_id)
                        && let Some(spr) = layer.sprite_mut(sprite_id)
                    {
                        spr.src_clip = if use_flag != 0 {
                            Some(crate::layer::ClipRect {
                                left: left as i32,
                                top: top as i32,
                                right: right as i32,
                                bottom: bottom as i32,
                            })
                        } else {
                            None
                        };
                    }
                }
                backend @ ObjectBackend::String { .. } => {
                    let clip = if use_flag != 0 {
                        Some(crate::layer::ClipRect {
                            left: left as i32,
                            top: top as i32,
                            right: right as i32,
                            bottom: bottom as i32,
                        })
                    } else {
                        None
                    };
                    mutate_layer_backed_object_sprites(ctx, &backend, |sprite| {
                        sprite.src_clip = clip;
                    });
                }
                ObjectBackend::Gfx => {
                    let (gfx, images, layers) = (&mut ctx.gfx, &mut ctx.images, &mut ctx.layers);
                    let _ = gfx.object_set_src_clip(
                        images,
                        layers,
                        stage_idx,
                        obj_runtime_slot as i64,
                        use_flag,
                        left,
                        top,
                        right,
                        bottom,
                    );
                }
                _ => {}
            }

            push_ok(ctx, ret_form);
            true
        }
        ObjectOpKind::Unknown => {
            panic!(
                "unsupported OBJECT op {} tail={:?} al_id={:?}",
                op, tail, al_id
            );
        }
        _ => false,
    }
}

fn dispatch_world_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    let ids = ctx.ids.clone();
    let list = st.world_lists.entry(stage_idx).or_default();

    if ids.worldlist_create != 0 && op == ids.worldlist_create {
        let old = list.len() as i64;
        list.push(WorldState::new(list.len() as i32));
        ctx.stack.push(Value::Int(old));
        return true;
    }

    if ids.worldlist_destroy != 0 && op == ids.worldlist_destroy {
        if !list.is_empty() {
            list.pop();
        }
        ctx.stack.push(Value::Int(0));
        return true;
    }

    if script_args.is_empty() && ret_form.unwrap_or(0) != 0 {
        ctx.stack.push(Value::Int(list.len() as i64));
        return true;
    }

    if script_args.is_empty() && ret_form.unwrap_or(0) == 0 {
        let old = list.len() as i64;
        list.push(WorldState::new(list.len() as i32));
        ctx.stack.push(Value::Int(old));
        return true;
    }

    false
}

fn dispatch_world_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    idx: usize,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    extend_stage_world_list_at_least(st, stage_idx, idx + 1);
    let list = st.world_lists.get_mut(&stage_idx).unwrap();
    let w = &mut list[idx];
    let ids = ctx.ids.clone();

    let set_v = rhs.and_then(as_i64).or_else(|| {
        if al_id == Some(1) && script_args.len() == 1 {
            script_args.first().and_then(as_i64)
        } else {
            None
        }
    });

    let is_event_tail = !tail.is_empty() && (0..=4).contains(&tail[0]);

    if ids.world_init != 0 && op == ids.world_init {
        w.reinit();
        push_ok(ctx, ret_form);
        return true;
    }
    if ids.world_get_no != 0 && op == ids.world_get_no {
        ctx.stack.push(Value::Int(w.world_no as i64));
        return true;
    }
    if ids.world_mode != 0 && op == ids.world_mode {
        if let Some(v) = set_v {
            w.mode = if v == 0 { 0 } else { 1 };
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.mode as i64));
        }
        return true;
    }

    if let Some(ev) = w.camera_event_mut(&ids, op) {
        if dispatch_int_event_arg_slot(ctx, ev, tail, script_args, rhs, al_id, ret_form).is_some() {
            return true;
        }
        match tail
            .first()
            .and_then(|&subop| dispatch_int_event_subop(ev, subop, script_args, al_id))
        {
            Some(IntEventDispatchAction::Done) if tail[0] == int_event_op::CHECK => {
                ctx.push(Value::Int(i64::from(ev.check_event())));
            }
            Some(IntEventDispatchAction::Done) => push_ok(ctx, ret_form),
            Some(IntEventDispatchAction::Wait { key_skip }) => {
                ctx.wait.wait_world_camera(
                    current_stage_form_id(ctx),
                    stage_idx,
                    idx,
                    op,
                    key_skip,
                );
            }
            // Preserve scalar access for bare events and extension opcodes
            // outside the shared command set.
            None => {
                if let Some(value) = set_v {
                    ev.set_value(value as i32);
                    push_ok(ctx, ret_form);
                } else {
                    ctx.push(Value::Int(ev.get_value() as i64));
                }
            }
        }
        return true;
    }

    // ELM_WORLD_CAMERA_EYE_X is canonically opcode zero. Zero is a valid
    // element id here, not the "unavailable" sentinel used by optional forms.
    if constants::matches_element_id(
        op,
        ids.world_camera_eye_x,
        constants::elm_value::WORLD_CAMERA_EYE_X,
    ) {
        if let Some(v) = set_v {
            w.camera_eye_x.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_eye_x.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_eye_y != 0 && op == ids.world_camera_eye_y {
        if let Some(v) = set_v {
            w.camera_eye_y.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_eye_y.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_eye_z != 0 && op == ids.world_camera_eye_z {
        if let Some(v) = set_v {
            w.camera_eye_z.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_eye_z.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_pint_x != 0 && op == ids.world_camera_pint_x {
        if let Some(v) = set_v {
            w.camera_pint_x.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_pint_x.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_pint_y != 0 && op == ids.world_camera_pint_y {
        if let Some(v) = set_v {
            w.camera_pint_y.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_pint_y.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_pint_z != 0 && op == ids.world_camera_pint_z {
        if let Some(v) = set_v {
            w.camera_pint_z.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack
                .push(Value::Int(w.camera_pint_z.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_up_x != 0 && op == ids.world_camera_up_x {
        if let Some(v) = set_v {
            w.camera_up_x.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.camera_up_x.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_up_y != 0 && op == ids.world_camera_up_y {
        if let Some(v) = set_v {
            w.camera_up_y.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.camera_up_y.get_value() as i64));
        }
        return true;
    }
    if ids.world_camera_up_z != 0 && op == ids.world_camera_up_z {
        if let Some(v) = set_v {
            w.camera_up_z.set_value(v as i32);
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.camera_up_z.get_value() as i64));
        }
        return true;
    }

    if ids.world_camera_view_angle != 0 && op == ids.world_camera_view_angle {
        if let Some(v) = set_v {
            w.camera_view_angle = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.camera_view_angle as i64));
        }
        return true;
    }
    if ids.world_mono != 0 && op == ids.world_mono {
        if let Some(v) = set_v {
            w.mono = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.mono as i64));
        }
        return true;
    }
    if ids.world_order != 0 && op == ids.world_order {
        if let Some(v) = set_v {
            w.order = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.order as i64));
        }
        return true;
    }
    if ids.world_layer != 0 && op == ids.world_layer {
        if let Some(v) = set_v {
            w.layer = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.layer as i64));
        }
        return true;
    }
    if ids.world_wipe_copy != 0 && op == ids.world_wipe_copy {
        if let Some(v) = set_v {
            w.wipe_copy = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.wipe_copy as i64));
        }
        return true;
    }
    if ids.world_wipe_erase != 0 && op == ids.world_wipe_erase {
        if let Some(v) = set_v {
            w.wipe_erase = v as i32;
            ctx.stack.push(Value::Int(0));
        } else {
            ctx.stack.push(Value::Int(w.wipe_erase as i64));
        }
        return true;
    }

    if ids.world_set_camera_eye != 0 && op == ids.world_set_camera_eye {
        let x = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
        let z = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
        w.camera_eye_x.set_value(x);
        w.camera_eye_y.set_value(y);
        w.camera_eye_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if ids.world_set_camera_pint != 0 && op == ids.world_set_camera_pint {
        let x = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
        let z = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
        w.camera_pint_x.set_value(x);
        w.camera_pint_y.set_value(y);
        w.camera_pint_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if ids.world_set_camera_up != 0 && op == ids.world_set_camera_up {
        let x = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
        let y = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
        let z = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
        w.camera_up_x.set_value(x);
        w.camera_up_y.set_value(y);
        w.camera_up_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if ids.world_calc_camera_eye != 0 && op == ids.world_calc_camera_eye {
        let distance = script_args.first().and_then(as_i64).unwrap_or(0) as f64;
        let rotate_h =
            (script_args.get(1).and_then(as_i64).unwrap_or(0) as f64 / 10.0).to_radians();
        let rotate_v =
            (script_args.get(2).and_then(as_i64).unwrap_or(0) as f64 / 10.0).to_radians();
        let px = w.camera_pint_x.get_value() as f64;
        let py = w.camera_pint_y.get_value() as f64;
        let pz = w.camera_pint_z.get_value() as f64;
        let x = (px - distance * rotate_h.sin() * rotate_v.cos()) as i32;
        let y = (py + distance * rotate_v.sin()) as i32;
        let z = (pz - distance * rotate_h.cos() * rotate_v.cos()) as i32;
        w.camera_eye_x.set_value(x);
        w.camera_eye_y.set_value(y);
        w.camera_eye_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if ids.world_calc_camera_pint != 0 && op == ids.world_calc_camera_pint {
        let distance = script_args.first().and_then(as_i64).unwrap_or(0) as f64;
        let rotate_h =
            (script_args.get(1).and_then(as_i64).unwrap_or(0) as f64 / 10.0).to_radians();
        let rotate_v =
            (script_args.get(2).and_then(as_i64).unwrap_or(0) as f64 / 10.0).to_radians();
        let ex = w.camera_eye_x.get_value() as f64;
        let ey = w.camera_eye_y.get_value() as f64;
        let ez = w.camera_eye_z.get_value() as f64;
        let x = (ex + distance * rotate_h.sin() * rotate_v.cos()) as i32;
        let y = (ey + distance * rotate_v.sin()) as i32;
        let z = (ez + distance * rotate_h.cos() * rotate_v.cos()) as i32;
        w.camera_pint_x.set_value(x);
        w.camera_pint_y.set_value(y);
        w.camera_pint_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if ids.world_set_camera_eve_xz_rotate != 0 && op == ids.world_set_camera_eve_xz_rotate {
        let x = script_args.first().and_then(as_i64).unwrap_or(0) as i32;
        let z = script_args.get(1).and_then(as_i64).unwrap_or(0) as i32;
        let time = script_args.get(2).and_then(as_i64).unwrap_or(0) as i32;
        let rep_time = script_args.get(3).and_then(as_i64).unwrap_or(0) as i32;
        let speed_type = script_args.get(4).and_then(as_i64).unwrap_or(0) as i32;

        w.camera_eye_xz_eve.loop_type = 0;
        w.camera_eye_xz_eve.cur_time = 0;
        w.camera_eye_xz_eve.end_time = time;
        w.camera_eye_xz_eve.delay_time = rep_time;
        w.camera_eye_xz_eve.speed_type = speed_type;

        w.camera_eye_x.start_value = w.camera_eye_x.value;
        w.camera_eye_z.start_value = w.camera_eye_z.value;
        w.camera_eye_x.end_value = x;
        w.camera_eye_z.end_value = z;

        w.camera_eye_x.set_value(x);
        w.camera_eye_z.set_value(z);
        push_ok(ctx, ret_form);
        return true;
    }

    if is_event_tail {
        let ev = w
            .script_events
            .entry(op)
            .or_insert_with(|| IntEvent::new(0));
        if let Some(v) = dispatch_int_event_like(ev, script_args, ret_form) {
            ctx.stack.push(v);
        } else {
            push_ok(ctx, ret_form);
        }
        return true;
    }

    if let Some(Value::Str(v)) = rhs {
        w.extra_str.insert(op, v.clone());
        ctx.stack.push(Value::Int(0));
        return true;
    }
    if let Some(Value::Int(v)) = rhs {
        w.extra_int.insert(op, *v);
        ctx.stack.push(Value::Int(0));
        return true;
    }
    if rhs.is_none() {
        if let Some(s) = w.extra_str.get(&op) {
            ctx.stack.push(Value::Str(s.to_string()));
        } else {
            ctx.stack
                .push(Value::Int(*w.extra_int.get(&op).unwrap_or(&0)));
        }
        return true;
    }

    push_ok(ctx, ret_form);
    true
}

fn resolve_group_list_op(_ids: &constants::RuntimeConstants, op: i32) -> Option<GroupListOpKind> {
    match op {
        constants::GROUPLIST_ALLOC => Some(GroupListOpKind::Alloc),
        constants::GROUPLIST_FREE => Some(GroupListOpKind::Free),
        _ => None,
    }
}

fn resolve_group_op(_ids: &constants::RuntimeConstants, op: i32) -> Option<GroupOpKind> {
    match op {
        constants::GROUP_SEL_CANCEL => Some(GroupOpKind::SelCancel),
        constants::GROUP_SEL => Some(GroupOpKind::Sel),
        constants::GROUP_INIT => Some(GroupOpKind::Init),
        constants::GROUP_START_CANCEL => Some(GroupOpKind::StartCancel),
        constants::GROUP_START => Some(GroupOpKind::Start),
        constants::GROUP_END => Some(GroupOpKind::End),
        constants::GROUP_GET_HIT_NO => Some(GroupOpKind::GetHitNo),
        constants::GROUP_GET_PUSHED_NO => Some(GroupOpKind::GetPushedNo),
        constants::GROUP_GET_DECIDED_NO => Some(GroupOpKind::GetDecidedNo),
        constants::GROUP_GET_RESULT_BUTTON_NO => Some(GroupOpKind::GetResultButtonNo),
        constants::GROUP_GET_RESULT => Some(GroupOpKind::GetResult),
        constants::GROUP_ORDER => Some(GroupOpKind::Order),
        constants::GROUP_LAYER => Some(GroupOpKind::Layer),
        constants::GROUP_CANCEL_PRIORITY => Some(GroupOpKind::CancelPriority),
        _ => None,
    }
}

fn resolve_mwnd_list_op(_ids: &constants::RuntimeConstants, op: i32) -> Option<MwndListOpKind> {
    match op {
        constants::MWNDLIST_CLOSE_NOWAIT => Some(MwndListOpKind::CloseAllNowait),
        constants::MWNDLIST_CLOSE_WAIT => Some(MwndListOpKind::CloseAllWait),
        constants::MWNDLIST_CLOSE => Some(MwndListOpKind::CloseAll),
        _ => None,
    }
}

fn resolve_mwnd_op(_ids: &constants::RuntimeConstants, op: i32) -> Option<MwndOpKind> {
    match op {
        constants::MWND_MSG_BLOCK | constants::MWND_MSG_PP_BLOCK => Some(MwndOpKind::MsgBlock),
        constants::MWND_OPEN | constants::MWND_OPEN_WAIT => Some(MwndOpKind::OpenWait),
        constants::MWND_OPEN_NOWAIT => Some(MwndOpKind::OpenNowait),
        constants::MWND_CLOSE | constants::MWND_CLOSE_WAIT => Some(MwndOpKind::CloseWait),
        constants::MWND_CLOSE_NOWAIT => Some(MwndOpKind::CloseNowait),
        constants::MWND_END_CLOSE => Some(MwndOpKind::EndClose),
        constants::MWND_CHECK_OPEN => Some(MwndOpKind::CheckOpen),
        constants::MWND____NOVEL_CLEAR => Some(MwndOpKind::NovelClear),
        constants::MWND_CLEAR => Some(MwndOpKind::Clear),
        constants::MWND_PRINT | constants::MWND____OVER_FLOW_PRINT => Some(MwndOpKind::Print),
        constants::MWND_NL => Some(MwndOpKind::NewLineNoIndent),
        constants::MWND_NLI => Some(MwndOpKind::NewLineIndent),
        constants::MWND_WAIT_MSG => Some(MwndOpKind::WaitMsg),
        constants::MWND_PP => Some(MwndOpKind::Pp),
        constants::MWND_R => Some(MwndOpKind::R),
        constants::MWND_PAGE => Some(MwndOpKind::PageWait),
        constants::MWND_SET_NAMAE | constants::MWND____OVER_FLOW_NAMAE => Some(MwndOpKind::SetName),
        constants::MWND_NEXT_MSG => Some(MwndOpKind::NextMsg),
        constants::MWND_MULTI_MSG => Some(MwndOpKind::MultiMsg),
        constants::MWND_RUBY => Some(MwndOpKind::Ruby),
        constants::MWND_KOE_PLAY_WAIT_KEY | constants::MWND_EXKOE_PLAY_WAIT_KEY => {
            Some(MwndOpKind::KoePlayWaitKey)
        }
        constants::MWND_KOE_PLAY_WAIT | constants::MWND_EXKOE_PLAY_WAIT => {
            Some(MwndOpKind::KoePlayWait)
        }
        constants::MWND_KOE | constants::MWND_EXKOE => Some(MwndOpKind::Koe),
        constants::MWND_LAYER => Some(MwndOpKind::Layer),
        constants::MWND_WORLD => Some(MwndOpKind::World),
        constants::MWND_SIZE => Some(MwndOpKind::SetMojiSize),
        constants::MWND_COLOR => Some(MwndOpKind::SetMojiColor),
        constants::MWND_INDENT => Some(MwndOpKind::SetIndent),
        constants::MWND_CLEAR_INDENT => Some(MwndOpKind::ClearIndent),
        constants::MWND_START_SLIDE_MSG => Some(MwndOpKind::StartSlideMsg),
        constants::MWND_END_SLIDE_MSG => Some(MwndOpKind::EndSlideMsg),
        constants::MWND____SLIDE_MSG => Some(MwndOpKind::SlideMsg),
        constants::MWND_INIT_OPEN_ANIME_TYPE => Some(MwndOpKind::InitOpenAnimeType),
        constants::MWND_INIT_OPEN_ANIME_TIME => Some(MwndOpKind::InitOpenAnimeTime),
        constants::MWND_INIT_CLOSE_ANIME_TYPE => Some(MwndOpKind::InitCloseAnimeType),
        constants::MWND_INIT_CLOSE_ANIME_TIME => Some(MwndOpKind::InitCloseAnimeTime),
        constants::MWND_SET_OPEN_ANIME_TYPE => Some(MwndOpKind::SetOpenAnimeType),
        constants::MWND_SET_OPEN_ANIME_TIME => Some(MwndOpKind::SetOpenAnimeTime),
        constants::MWND_SET_CLOSE_ANIME_TYPE => Some(MwndOpKind::SetCloseAnimeType),
        constants::MWND_SET_CLOSE_ANIME_TIME => Some(MwndOpKind::SetCloseAnimeTime),
        constants::MWND_GET_OPEN_ANIME_TYPE => Some(MwndOpKind::GetOpenAnimeType),
        constants::MWND_GET_OPEN_ANIME_TIME => Some(MwndOpKind::GetOpenAnimeTime),
        constants::MWND_GET_CLOSE_ANIME_TYPE => Some(MwndOpKind::GetCloseAnimeType),
        constants::MWND_GET_CLOSE_ANIME_TIME => Some(MwndOpKind::GetCloseAnimeTime),
        constants::MWND_GET_DEFAULT_OPEN_ANIME_TYPE => Some(MwndOpKind::GetDefaultOpenAnimeType),
        constants::MWND_GET_DEFAULT_OPEN_ANIME_TIME => Some(MwndOpKind::GetDefaultOpenAnimeTime),
        constants::MWND_GET_DEFAULT_CLOSE_ANIME_TYPE => Some(MwndOpKind::GetDefaultCloseAnimeType),
        constants::MWND_GET_DEFAULT_CLOSE_ANIME_TIME => Some(MwndOpKind::GetDefaultCloseAnimeTime),
        constants::MWND_SELMSG_CANCEL => Some(MwndOpKind::SelMsgCancel),
        constants::MWND_SELMSG => Some(MwndOpKind::SelMsg),
        constants::MWND_SEL_CANCEL => Some(MwndOpKind::SelCancel),
        constants::MWND_SEL => Some(MwndOpKind::Sel),
        constants::MWND_SET_WAKU => Some(MwndOpKind::SetWaku),
        constants::MWND_INIT_WAKU_FILE => Some(MwndOpKind::InitWakuFile),
        constants::MWND_SET_WAKU_FILE => Some(MwndOpKind::SetWakuFile),
        constants::MWND_GET_WAKU_FILE => Some(MwndOpKind::GetWakuFile),
        constants::MWND_INIT_FILTER_FILE => Some(MwndOpKind::InitFilterFile),
        constants::MWND_SET_FILTER_FILE => Some(MwndOpKind::SetFilterFile),
        constants::MWND_GET_FILTER_FILE => Some(MwndOpKind::GetFilterFile),
        constants::MWND_CLEAR_FACE => Some(MwndOpKind::ClearFace),
        constants::MWND_SET_FACE => Some(MwndOpKind::SetFace),
        constants::MWND_REP_POS => Some(MwndOpKind::SetRepPos),
        constants::MWND_MSGBTN => Some(MwndOpKind::MsgBtn),
        constants::MWND_INIT_WINDOW_POS => Some(MwndOpKind::InitWindowPos),
        constants::MWND_INIT_WINDOW_SIZE => Some(MwndOpKind::InitWindowSize),
        constants::MWND_SET_WINDOW_POS => Some(MwndOpKind::SetWindowPos),
        constants::MWND_SET_WINDOW_SIZE => Some(MwndOpKind::SetWindowSize),
        constants::MWND_GET_WINDOW_POS_X => Some(MwndOpKind::GetWindowPosX),
        constants::MWND_GET_WINDOW_POS_Y => Some(MwndOpKind::GetWindowPosY),
        constants::MWND_GET_WINDOW_SIZE_X => Some(MwndOpKind::GetWindowSizeX),
        constants::MWND_GET_WINDOW_SIZE_Y => Some(MwndOpKind::GetWindowSizeY),
        constants::MWND_INIT_WINDOW_MOJI_CNT => Some(MwndOpKind::InitWindowMojiCnt),
        constants::MWND_SET_WINDOW_MOJI_CNT => Some(MwndOpKind::SetWindowMojiCnt),
        constants::MWND_GET_WINDOW_MOJI_CNT_X => Some(MwndOpKind::GetWindowMojiCntX),
        constants::MWND_GET_WINDOW_MOJI_CNT_Y => Some(MwndOpKind::GetWindowMojiCntY),
        _ => None,
    }
}

fn resolve_group_list_op_kind(ids: &constants::RuntimeConstants, op: i32) -> GroupListOpKind {
    resolve_group_list_op(ids, op).unwrap_or(GroupListOpKind::Unknown)
}

fn resolve_group_op_kind(ids: &constants::RuntimeConstants, op: i32) -> GroupOpKind {
    resolve_group_op(ids, op).unwrap_or(GroupOpKind::Unknown)
}

fn dispatch_group_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    let k = resolve_group_list_op_kind(&ctx.ids, op);
    match k {
        GroupListOpKind::Alloc => {
            let cnt = script_args.iter().find_map(as_i64).unwrap_or(0).max(0) as usize;
            st.clear_group_list(stage_idx);
            st.ensure_group_list(stage_idx, cnt);
            if let Some(rf) = ret_form
                && rf != 0
            {
                ctx.stack.push(default_for_ret_form(rf));
            }
            true
        }
        GroupListOpKind::Free => {
            st.clear_group_list(stage_idx);
            if let Some(rf) = ret_form
                && rf != 0
            {
                ctx.stack.push(default_for_ret_form(rf));
            }
            true
        }
        GroupListOpKind::Unknown => false,
    }
}

fn dispatch_group_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    group_idx: usize,
    op: i32,
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    ensure_group(ctx, st, stage_idx, group_idx);
    let k = resolve_group_op_kind(&ctx.ids, op);

    let list = st.group_lists.get_mut(&stage_idx).unwrap();
    let g = &mut list[group_idx];

    match k {
        GroupOpKind::Order => {
            if let Some(v) = rhs.and_then(as_i64) {
                g.order = v;
                ctx.stack.push(Value::Int(0));
            } else {
                ctx.stack.push(Value::Int(g.order));
            }
            true
        }
        GroupOpKind::Layer => {
            if let Some(v) = rhs.and_then(as_i64) {
                g.layer = v;
                ctx.stack.push(Value::Int(0));
            } else {
                ctx.stack.push(Value::Int(g.layer));
            }
            true
        }
        GroupOpKind::CancelPriority => {
            if let Some(v) = rhs.and_then(as_i64) {
                g.cancel_priority = v;
                ctx.stack.push(Value::Int(0));
            } else {
                ctx.stack.push(Value::Int(g.cancel_priority));
            }
            true
        }
        GroupOpKind::Init => {
            g.reinit();
            if let Some(rf) = ret_form {
                if rf != 0 {
                    ctx.stack.push(default_for_ret_form(rf));
                }
            } else {
                ctx.stack.push(Value::Int(0));
            }
            true
        }
        GroupOpKind::Start | GroupOpKind::StartCancel => {
            ctx.input.use_current();
            g.init_sel();
            if k == GroupOpKind::StartCancel {
                g.cancel_flag = true;
                g.cancel_se_no = script_args.iter().find_map(as_i64).unwrap_or(-1);
            }
            g.start();
            if let Some(rf) = ret_form {
                if rf != 0 {
                    ctx.stack.push(default_for_ret_form(rf));
                }
            } else {
                ctx.stack.push(Value::Int(0));
            }
            true
        }
        GroupOpKind::Sel | GroupOpKind::SelCancel => {
            // Mirror group_sel(_cancel) behavior:
            // - consume current input edges
            // - reset selection state
            // - start selection
            // - set wait flag and focus so Enter/Esc can drive it
            ctx.input.use_current();
            g.init_sel();
            g.cancel_flag = (k == GroupOpKind::SelCancel);
            if k == GroupOpKind::SelCancel {
                g.cancel_se_no = script_args.iter().find_map(as_i64).unwrap_or(-1);
            }
            g.wait_flag = true;
            g.start();

            // Focus this group for runtime key mapping (see runtime::CommandContext::on_key_down).
            ctx.globals.focused_stage_group =
                Some((current_stage_form_id(ctx), stage_idx, group_idx));

            // Block VM until a decision is produced by the runtime input bridge.
            // The original engine pushes the result only when the selection is decided.
            ctx.wait
                .wait_group_selection(current_stage_form_id(ctx), stage_idx, group_idx);
            true
        }
        GroupOpKind::End => {
            g.end();
            if ctx.globals.focused_stage_group
                == Some((current_stage_form_id(ctx), stage_idx, group_idx))
            {
                ctx.globals.focused_stage_group = None;
            }
            if let Some(rf) = ret_form {
                if rf != 0 {
                    ctx.stack.push(default_for_ret_form(rf));
                }
            } else {
                ctx.stack.push(Value::Int(0));
            }
            true
        }
        GroupOpKind::GetHitNo => {
            ctx.stack.push(Value::Int(g.hit_button_no));
            true
        }
        GroupOpKind::GetPushedNo => {
            ctx.stack.push(Value::Int(g.pushed_button_no));
            true
        }
        GroupOpKind::GetDecidedNo => {
            ctx.stack.push(Value::Int(g.decided_button_no));
            true
        }
        GroupOpKind::GetResult => {
            ctx.stack.push(Value::Int(g.result));
            true
        }
        GroupOpKind::GetResultButtonNo => {
            ctx.stack.push(Value::Int(g.result_button_no));
            true
        }
        GroupOpKind::Unknown => {
            if let Some(s) = rhs.and_then(as_str) {
                g.aux_str_props.insert(op, s.to_string());
                ctx.stack.push(Value::Int(0));
                true
            } else if let Some(v) = rhs.and_then(as_i64) {
                g.props.insert(op, v);
                ctx.stack.push(Value::Int(0));
                true
            } else if rhs.is_none() && script_args.len() == 1 {
                if let Some(v) = script_args[0].as_i64()
                    && matches!(al_id, Some(1))
                {
                    g.props.insert(op, v);
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                if let Some(s) = script_args[0].as_str()
                    && matches!(al_id, Some(1))
                {
                    g.aux_str_props.insert(op, s.to_string());
                    ctx.stack.push(Value::Int(0));
                    return true;
                }
                if let Some(rf) = ret_form {
                    if rf == 2 {
                        ctx.stack.push(Value::Str(
                            g.aux_str_props.get(&op).cloned().unwrap_or_default(),
                        ));
                        return true;
                    }
                    if rf != 0 {
                        ctx.stack.push(Value::Int(*g.props.get(&op).unwrap_or(&0)));
                        return true;
                    }
                }
                false
            } else if let Some(rf) = ret_form {
                if rf == 2 {
                    ctx.stack.push(Value::Str(
                        g.aux_str_props.get(&op).cloned().unwrap_or_default(),
                    ));
                    true
                } else if rf != 0 {
                    ctx.stack.push(Value::Int(*g.props.get(&op).unwrap_or(&0)));
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }
    }
}

fn resolve_mwnd_list_op_kind(ids: &constants::RuntimeConstants, op: i32) -> MwndListOpKind {
    resolve_mwnd_list_op(ids, op).unwrap_or(MwndListOpKind::Unknown)
}

fn resolve_mwnd_op_kind(ids: &constants::RuntimeConstants, op: i32) -> MwndOpKind {
    resolve_mwnd_op(ids, op).unwrap_or(MwndOpKind::Unknown)
}

fn dispatch_mwnd_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    let k = resolve_mwnd_list_op_kind(&ctx.ids, op);
    match k {
        MwndListOpKind::CloseAll
        | MwndListOpKind::CloseAllWait
        | MwndListOpKind::CloseAllNowait => {
            let close_anim_time = st
                .mwnd_lists
                .get(&stage_idx)
                .map(|list| list.iter().map(|m| m.close_anime_time).max().unwrap_or(0))
                .unwrap_or(0);
            if let Some(list) = st.mwnd_lists.get_mut(&stage_idx) {
                for mwnd in list {
                    mwnd_commit_read_flags(ctx, mwnd);
                }
            }
            st.close_all_mwnd(stage_idx);
            if matches!(ctx.globals.focused_stage_mwnd, Some((form_id, sidx, _))
                if form_id == current_stage_form_id(ctx) && sidx == stage_idx)
            {
                ctx.globals.focused_stage_mwnd = None;
            }
            msgbk_next(ctx);
            let anim_time = match k {
                MwndListOpKind::CloseAllNowait => 0,
                _ => close_anim_time,
            };
            ctx.ui.begin_mwnd_close(0, anim_time);
            if matches!(k, MwndListOpKind::CloseAll | MwndListOpKind::CloseAllWait) && anim_time > 0
            {
                ctx.wait.wait_mwnd_animation(anim_time.max(0) as u64);
            }
            if let Some(rf) = ret_form
                && rf != 0
            {
                ctx.stack.push(default_for_ret_form(rf));
            }
            true
        }
        MwndListOpKind::Unknown => false,
    }
}

fn global_mwnd_op_from_global_op(op: i32) -> Option<i32> {
    match op {
        constants::GLOBAL_SEL => Some(constants::MWND_SEL),
        constants::GLOBAL_SEL_CANCEL => Some(constants::MWND_SEL_CANCEL),
        constants::GLOBAL_SELMSG => Some(constants::MWND_SELMSG),
        constants::GLOBAL_SELMSG_CANCEL => Some(constants::MWND_SELMSG_CANCEL),
        constants::GLOBAL_OPEN => Some(constants::MWND_OPEN),
        constants::GLOBAL_OPEN_WAIT => Some(constants::MWND_OPEN_WAIT),
        constants::GLOBAL_OPEN_NOWAIT => Some(constants::MWND_OPEN_NOWAIT),
        constants::GLOBAL_CLOSE => Some(constants::MWND_CLOSE),
        constants::GLOBAL_CLOSE_WAIT => Some(constants::MWND_CLOSE_WAIT),
        constants::GLOBAL_CLOSE_NOWAIT => Some(constants::MWND_CLOSE_NOWAIT),
        constants::GLOBAL_END_CLOSE => Some(constants::MWND_END_CLOSE),
        constants::GLOBAL_MSG_BLOCK => Some(constants::MWND_MSG_BLOCK),
        constants::GLOBAL_MSG_PP_BLOCK => Some(constants::MWND_MSG_PP_BLOCK),
        constants::GLOBAL_CLEAR => Some(constants::MWND_CLEAR),
        constants::GLOBAL_PRINT => Some(constants::MWND_PRINT),
        constants::GLOBAL_NL => Some(constants::MWND_NL),
        constants::GLOBAL_NLI => Some(constants::MWND_NLI),
        constants::GLOBAL_WAIT_MSG => Some(constants::MWND_WAIT_MSG),
        constants::GLOBAL_PP => Some(constants::MWND_PP),
        constants::GLOBAL_R => Some(constants::MWND_R),
        constants::GLOBAL_PAGE => Some(constants::MWND_PAGE),
        constants::GLOBAL_SET_NAMAE => Some(constants::MWND_SET_NAMAE),
        constants::GLOBAL_NEXT_MSG => Some(constants::MWND_NEXT_MSG),
        constants::GLOBAL_MULTI_MSG => Some(constants::MWND_MULTI_MSG),
        constants::GLOBAL_RUBY => Some(constants::MWND_RUBY),
        constants::GLOBAL_KOE => Some(constants::MWND_KOE),
        constants::GLOBAL_KOE_PLAY_WAIT => Some(constants::MWND_KOE_PLAY_WAIT),
        constants::GLOBAL_KOE_PLAY_WAIT_KEY => Some(constants::MWND_KOE_PLAY_WAIT_KEY),
        constants::GLOBAL_SIZE => Some(constants::MWND_SIZE),
        constants::GLOBAL_COLOR => Some(constants::MWND_COLOR),
        constants::GLOBAL_INDENT => Some(constants::MWND_INDENT),
        constants::GLOBAL_CLEAR_INDENT => Some(constants::MWND_CLEAR_INDENT),
        constants::GLOBAL_START_SLIDE_MSG => Some(constants::MWND_START_SLIDE_MSG),
        constants::GLOBAL_END_SLIDE_MSG => Some(constants::MWND_END_SLIDE_MSG),
        constants::GLOBAL_SET_WAKU => Some(constants::MWND_SET_WAKU),
        constants::GLOBAL_CLEAR_FACE => Some(constants::MWND_CLEAR_FACE),
        constants::GLOBAL_SET_FACE => Some(constants::MWND_SET_FACE),
        constants::GLOBAL_REP_POS => Some(constants::MWND_REP_POS),
        constants::GLOBAL_MSGBTN => Some(constants::MWND_MSGBTN),
        _ => None,
    }
}

pub fn dispatch_current_mwnd_global_op(
    ctx: &mut CommandContext,
    global_op: i32,
    script_args: &[Value],
) -> bool {
    let Some(mwnd_op) = global_mwnd_op_from_global_op(global_op) else {
        return false;
    };
    let (form_id, stage_idx, mwnd_idx) = if matches!(
        global_op,
        constants::GLOBAL_SEL | constants::GLOBAL_SEL_CANCEL
    ) {
        (
            current_stage_form_id(ctx),
            ctx.globals.current_sel_mwnd_stage_idx,
            ctx.globals
                .current_sel_mwnd_no
                .unwrap_or(ctx.tables.mwnd_render.default_sel_mwnd_no.max(0) as usize),
        )
    } else {
        current_mwnd_target(ctx)
    };
    let (al_id, ret_form) = prop_access::current_vm_meta(ctx);
    let rhs_owned = if al_id == Some(1) {
        script_args.first().cloned()
    } else {
        None
    };
    with_stage_state(ctx, form_id, |ctx, st| {
        dispatch_mwnd_item_op(
            ctx,
            st,
            form_id,
            stage_idx,
            mwnd_idx,
            mwnd_op,
            &[],
            script_args,
            rhs_owned.as_ref(),
            al_id,
            ret_form,
        )
    })
}

fn current_mwnd_target(ctx: &CommandContext) -> (u32, i64, usize) {
    let form_id = current_stage_form_id(ctx);
    (
        form_id,
        ctx.globals.current_mwnd_stage_idx,
        ctx.globals
            .current_mwnd_no
            .unwrap_or(ctx.tables.mwnd_render.default_mwnd_no.max(0) as usize),
    )
}

fn is_mwnd_kinsoku_moji(ch: char) -> bool {
    matches!(
        ch,
        '。' | '、'
            | '！'
            | '？'
            | '：'
            | '；'
            | '」'
            | '』'
            | '）'
            | '】'
            | '〕'
            | '〉'
            | '》'
            | '］'
            | '｝'
            | 'ー'
            | '～'
            | '…'
            | '‥'
            | '・'
            | 'ゝ'
            | 'ゞ'
            | 'ヽ'
            | 'ヾ'
            | '々'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'っ'
            | 'ゃ'
            | 'ゅ'
            | 'ょ'
            | 'ゎ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ッ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ヮ'
            | 'ヵ'
            | 'ヶ'
            | '!'
            | '?'
            | ':'
            | ';'
            | '%'
            | ')'
            | ']'
            | '>'
            | '}'
            | '\''
            | '"'
            | '°'
            | '′'
            | '.'
            | ','
    )
}

fn mwnd_is_indent_open(ch: char) -> bool {
    matches!(ch, '「' | '『' | '（')
}

fn mwnd_matching_indent_close(open: char, close: char) -> bool {
    matches!((open, close), ('「', '」') | ('『', '』') | ('（', '）'))
}

fn mwnd_current_moji_size(m: &MwndState) -> i64 {
    m.moji_size.unwrap_or(m.default_moji_size.max(1)).max(1)
}

fn mwnd_message_extent(m: &MwndState) -> (i64, i64) {
    let def_size = m.default_moji_size.max(1);
    let (space_x, space_y) = m.moji_space.unwrap_or((-1, 10));
    let (cols, rows) = m.window_moji_cnt.unwrap_or((32, 4));
    if m.vertical_writing {
        (
            (def_size * rows.max(1) + space_y * (rows.max(1) - 1)).max(1),
            (def_size * cols.max(1) + space_x * (cols.max(1) - 1)).max(1),
        )
    } else {
        (
            (def_size * cols.max(1) + space_x * (cols.max(1) - 1)).max(1),
            (def_size * rows.max(1) + space_y * (rows.max(1) - 1)).max(1),
        )
    }
}

fn mwnd_add_msg_check(m: &MwndState, new_line_flag: bool) -> bool {
    let check_size = m.overflow_check_size.max(0);
    let (max_w, max_h) = mwnd_message_extent(m);
    let (_space_x, space_y) = m.moji_space.unwrap_or((-1, 10));
    let size = mwnd_current_moji_size(m);
    let (mut x, mut y) = m.cursor_pos;

    // C_elm_mwnd_msg::add_msg_check() performs the same prospective wrap
    // check as add_msg(), optionally including one explicit new line.
    if m.vertical_writing {
        if y.saturating_add(size) > max_h.saturating_add(m.default_moji_size.max(1)) {
            x = x.saturating_sub(size.saturating_add(space_y));
        }
        if new_line_flag {
            x = x.saturating_sub(size.saturating_add(space_y));
        }
        x > check_size.saturating_sub(max_w)
    } else {
        if x.saturating_add(size) > max_w.saturating_add(m.default_moji_size.max(1)) {
            y = y.saturating_add(size).saturating_add(space_y);
        }
        if new_line_flag {
            y = y.saturating_add(size).saturating_add(space_y);
        }
        y < max_h.saturating_sub(check_size)
    }
}

fn mwnd_resolved_color_nos(ctx: &CommandContext, m: &MwndState) -> (i64, i64, i64) {
    let use_chara = ctx.globals.syscom.original_config.message_chrcolor_flag;
    let moji = m
        .moji_color
        .or(if use_chara { m.chara_moji_color } else { None })
        .unwrap_or(m.default_moji_color);
    let shadow = m
        .shadow_color
        .or(if use_chara {
            m.chara_shadow_color
        } else {
            None
        })
        .unwrap_or(m.default_shadow_color);
    let fuchi = m
        .fuchi_color
        .or(if use_chara { m.chara_fuchi_color } else { None })
        .unwrap_or(m.default_fuchi_color);
    (moji, shadow, fuchi)
}

/// Rebuild C_elm_mwnd_name::m_moji_list from the original inline name
/// control language. Name text is not one baked line in Siglus: every
/// character owns its own shadow/fuchi/body sprite and its own position,
/// size and colour state.
fn mwnd_rebuild_name_glyphs(ctx: &CommandContext, m: &mut MwndState, mwnd_idx: usize, name: &str) {
    m.name_glyphs.clear();

    let template = ctx
        .tables
        .mwnd_templates
        .get(mwnd_idx)
        .cloned()
        .unwrap_or_default();
    let default_size = template.name_moji_size.max(1);
    let (space_x, _space_y) = template.name_moji_space;
    let mut cur_size = default_size;
    let default_color_no = m.name_moji_color.unwrap_or(-1);
    let mut cur_color_no = default_color_no;
    let mut x = 0i64;
    let mut y = 0i64;
    if name.is_empty() {
        let width = m.name_window_size.0.max(1);
        let height = m.name_window_size.1.max(1);
        let left = match m.name_window_align {
            1 => -(width / 2),
            2 => -width,
            _ => 0,
        };
        m.name_window_rect = (left, 0, left.saturating_add(width), height);
        return;
    }
    let chars: Vec<char> = ctx
        .font_cache
        .layout_profile()
        .chars(name)
        .into_iter()
        .map(|c| c.ch)
        .collect();
    let mut i = 0usize;
    let (draw_shadow, draw_fuchi) =
        crate::text_render::font_shadow_mode_flags(ctx.effective_font_shadow_mode());
    let use_chara = ctx.globals.syscom.original_config.message_chrcolor_flag;

    while i < chars.len() {
        let mut emit = None;
        if chars[i] != '#' {
            emit = Some(chars[i]);
            i += 1;
        } else if chars.get(i + 1) == Some(&'#') {
            emit = Some('#');
            i += 2;
        } else if chars.get(i + 1) == Some(&'S') {
            cur_size = default_size;
            i += 2;
        } else if chars.get(i + 1) == Some(&'C') {
            cur_color_no = default_color_no;
            i += 2;
        } else if let Some((number, mut next)) = parse_object_string_integer(&chars, i + 1) {
            let command = if chars.get(next) == Some(&'R')
                && matches!(chars.get(next + 1).copied(), Some('X' | 'Y'))
            {
                let axis = chars[next + 1];
                next += 2;
                Some((true, axis))
            } else if matches!(chars.get(next).copied(), Some('C' | 'S' | 'X' | 'Y')) {
                let axis = chars[next];
                next += 1;
                Some((false, axis))
            } else {
                None
            };
            if let Some((relative, command)) = command {
                match command {
                    'C' => cur_color_no = number,
                    'S' => cur_size = number.max(1),
                    'X' if relative => x = x.saturating_add(number),
                    'Y' if relative => y = y.saturating_add(number),
                    'X' => x = number,
                    'Y' => y = number,
                    _ => {}
                }
                i = next;
            } else {
                emit = Some('#');
                i += 1;
            }
        } else {
            emit = Some('#');
            i += 1;
        }

        let Some(ch) = emit else {
            continue;
        };
        let moji_color_no = if cur_color_no >= 0 {
            cur_color_no
        } else if use_chara {
            m.chara_moji_color.unwrap_or(m.default_name_moji_color)
        } else {
            m.default_name_moji_color
        };
        let shadow_color_no = m.name_shadow_color.unwrap_or_else(|| {
            if use_chara {
                m.chara_shadow_color.unwrap_or(m.default_name_shadow_color)
            } else {
                m.default_name_shadow_color
            }
        });
        let fuchi_color_no = m.name_fuchi_color.unwrap_or_else(|| {
            if use_chara {
                m.chara_fuchi_color.unwrap_or(m.default_name_fuchi_color)
            } else {
                m.default_name_fuchi_color
            }
        });
        let glyph_x = if ctx.font_cache.layout_profile().columns(ch) == 0 {
            m.name_glyphs.last().map(|g| g.x).unwrap_or(x)
        } else {
            x
        };
        m.name_glyphs.push(MwndGlyphState {
            moji_type: 0,
            code: ch as i32,
            ch,
            x: glyph_x,
            y,
            size: cur_size,
            moji_color_no,
            shadow_color_no,
            fuchi_color_no,
            shadow: draw_shadow,
            fuchi: draw_fuchi,
            bold: ctx.effective_font_bold(),
            reveal_index: 0,
            ruby: false,
            appeared: true,
            message_button: None,
        });
        let advance = if ctx.font_cache.layout_profile().uses_font_metrics(ch) {
            ctx.font_cache.display_cell_width(ch, cur_size + space_x)
        } else if ctx.font_cache.layout_profile().columns(ch) == 0 {
            0
        } else if ctx.font_cache.layout_profile().columns(ch) == 1 {
            (cur_size + space_x) / 2
        } else {
            cur_size + space_x
        };
        x = x.saturating_add(advance);
    }

    let name_width = x.saturating_sub(space_x).max(0);
    let shift_x = match m.name_window_align {
        1 => name_width / 2,
        2 => name_width,
        _ => 0,
    };
    if shift_x != 0 {
        for glyph in &mut m.name_glyphs {
            glyph.x = glyph.x.saturating_sub(shift_x);
        }
    }

    // C_elm_mwnd_name::set_name() records m_msg_rect using the aligned name
    // width and the current (possibly inline-overridden) glyph size.
    let name_msg_rect: (i64, i64, i64, i64) = match m.name_window_align {
        1 => (-(name_width / 2), 0, name_width / 2, cur_size),
        2 => (-name_width, 0, 0, cur_size),
        _ => (0, 0, name_width, cur_size),
    };

    // C_elm_mwnd::restruct_name_waku().  Note that extend type 1 really uses
    // the main MWND message margin here; name_message_margin is only used for
    // the name text's render origin.
    if m.name_extend_type == 1 {
        let (ml, mt, mr, mb) = m.message_margin.unwrap_or((0, 0, 0, 0));
        m.name_window_rect = (
            name_msg_rect.0.saturating_sub(ml),
            name_msg_rect.1.saturating_sub(mt),
            name_msg_rect.2.saturating_add(mr),
            name_msg_rect.3.saturating_add(mb),
        );
    } else {
        let width = m.name_window_size.0.max(1);
        let height = m.name_window_size.1.max(1);
        let left = match m.name_window_align {
            1 => -(width / 2),
            2 => -width,
            _ => 0,
        };
        m.name_window_rect = (left, 0, left.saturating_add(width), height);
    }
}

fn mwnd_snapshot_active_page(m: &MwndState) -> MwndMessagePageState {
    MwndMessagePageState {
        msg_text: m.msg_text.clone(),
        glyphs: m.glyphs.clone(),
        disp_moji_cnt: m.disp_moji_cnt,
        hide_moji_cnt: m.hide_moji_cnt,
        cur_msg_type: m.cur_msg_type,
        cur_msg_type_decided: m.cur_msg_type_decided,
        ruby_start_pos: m.ruby_start_pos,
        ruby_start_ready: m.ruby_start_ready,
        cursor_pos: m.cursor_pos,
        moji_rep_pos: m.moji_rep_pos,
        indent_pos: m.indent_pos,
        indent_moji: m.indent_moji,
        indent_count: m.indent_count,
        line_head: m.line_head,
        ruby_pending: m.ruby_pending.clone(),
        moji_size: m.moji_size,
        moji_color: m.moji_color,
        shadow_color: m.shadow_color,
        fuchi_color: m.fuchi_color,
        chara_moji_color: m.chara_moji_color,
        chara_shadow_color: m.chara_shadow_color,
        chara_fuchi_color: m.chara_fuchi_color,
        msgbtn: m.msgbtn,
    }
}

fn mwnd_begin_next_message_page(m: &mut MwndState) {
    let previous_cursor = m.cursor_pos;
    m.message_pages.push(mwnd_snapshot_active_page(m));
    m.target_msg_no = m.message_pages.len() as i64;
    m.msg_text.clear();
    m.glyphs.clear();
    m.disp_moji_cnt = 0;
    m.hide_moji_cnt = 0;
    m.cur_msg_type = -1;
    m.cur_msg_type_decided = false;
    m.ruby_start_pos = (0, 0);
    m.ruby_start_ready = false;
    m.cursor_pos = previous_cursor;
    m.moji_rep_pos = (0, 0);
    m.indent_pos = 0;
    m.indent_moji = None;
    m.indent_count = 0;
    m.indent = false;
    m.line_head = true;
    m.ruby_pending = None;
    m.moji_size = None;
    m.moji_color = None;
    m.shadow_color = None;
    m.fuchi_color = None;
    m.chara_moji_color = None;
    m.chara_shadow_color = None;
    m.chara_fuchi_color = None;
    m.msgbtn = None;
}

fn mwnd_clear_message_layout(m: &mut MwndState) {
    m.message_pages.clear();
    m.auto_mode_end_moji_cnt = 0;
    m.target_msg_no = 0;
    m.msg_text.clear();
    m.glyphs.clear();
    m.cursor_pos = (0, 0);
    m.indent_pos = 0;
    m.indent_moji = None;
    m.indent_count = 0;
    m.indent = false;
    m.line_head = true;
    m.ruby_pending = None;
    m.ruby_start_pos = (0, 0);
    m.ruby_start_ready = false;
    m.disp_moji_cnt = 0;
    m.hide_moji_cnt = 0;
    m.cur_msg_type = -1;
    m.cur_msg_type_decided = false;
}

fn mwnd_new_line_indent_state(m: &mut MwndState) {
    let (space_x, space_y) = m.moji_space.unwrap_or((-1, 10));
    if m.vertical_writing {
        m.cursor_pos.1 = m.indent_pos;
        m.cursor_pos.0 = m
            .cursor_pos
            .0
            .saturating_sub((mwnd_current_moji_size(m) + space_y).max(1));
    } else {
        m.cursor_pos.0 = m.indent_pos;
        m.cursor_pos.1 = m
            .cursor_pos
            .1
            .saturating_add((mwnd_current_moji_size(m) + space_y).max(1));
    }
    let _ = space_x;
    m.line_head = true;
}

fn mwnd_new_line_no_indent_state(m: &mut MwndState) {
    mwnd_clear_indent_state(m);
    mwnd_new_line_indent_state(m);
    m.line_head = true;
}

fn mwnd_set_indent_state(m: &mut MwndState, ch: Option<char>) {
    m.indent_pos = if m.vertical_writing {
        m.cursor_pos.1
    } else {
        m.cursor_pos.0
    };
    m.indent_moji = ch;
    m.indent_count = 1;
    m.indent = true;
}

fn mwnd_clear_indent_state(m: &mut MwndState) {
    m.indent_pos = 0;
    m.indent_moji = None;
    m.indent_count = 0;
    m.indent = false;
}

/// Refresh the per-glyph `appeared` flags from the current reveal count.
///
/// Mirrors `C_elm_mwnd_msg::disp_one_moji()`: the next body glyph becomes
/// visible, and any ruby glyph attached to it becomes visible at the same
/// time.  A ruby glyph shares the reveal index of the body glyph it annotates,
/// so it must not bypass that order — forcing ruby on would paint all furigana
/// before the text it belongs to has been typed.
pub(crate) fn refresh_mwnd_glyph_appearance(glyphs: &mut [MwndGlyphState], visible: usize) {
    for glyph in glyphs {
        glyph.appeared = glyph.reveal_index <= visible;
    }
}

fn mwnd_append_glyph(
    ctx: &CommandContext,
    m: &mut MwndState,
    moji_type: i32,
    code: i32,
    ch: char,
    ruby: bool,
    x: i64,
    y: i64,
    size: i64,
) {
    let (mut moji_color_no, shadow_color_no, fuchi_color_no) = mwnd_resolved_color_nos(ctx, m);
    // Original A-type emoji is not colorized.
    if moji_type == 1 {
        moji_color_no = 0;
    }
    let script_bold = ctx.effective_font_bold();
    let shadow_mode = ctx.effective_font_shadow_mode();
    let (script_shadow, script_fuchi) = crate::text_render::font_shadow_mode_flags(shadow_mode);
    let body = m
        .message_pages
        .iter()
        .flat_map(|page| page.glyphs.iter())
        .chain(m.glyphs.iter())
        .filter(|g| !g.ruby);
    let body_count =
        if ctx.font_cache.layout_profile() == crate::text_layout::TextLayoutProfile::Native {
            body.count()
        } else {
            body.map(|g| g.reveal_index).max().unwrap_or(0)
        };
    let reveal_index = if ruby {
        body_count.max(1)
    } else {
        body_count + 1
    };
    let button = m.msgbtn.map(
        |(btn_no, group_no, action_no, se_no)| MwndMessageButtonState {
            btn_no,
            group_no,
            action_no,
            se_no,
        },
    );
    m.glyphs.push(MwndGlyphState {
        moji_type,
        code,
        ch,
        x: x.saturating_add(m.moji_rep_pos.0),
        y: y.saturating_add(m.moji_rep_pos.1),
        size: size.max(1),
        moji_color_no,
        shadow_color_no,
        fuchi_color_no,
        shadow: script_shadow,
        fuchi: script_fuchi,
        bold: script_bold && moji_type == 0,
        reveal_index,
        ruby,
        appeared: false,
        message_button: button,
    });
}

#[derive(Clone, Copy)]
struct MwndTextToken {
    moji_type: i32,
    code: i32,
    ch: char,
    byte_start: usize,
    byte_end: usize,
    cluster_start: bool,
}

fn mwnd_text_tokens(
    text: &str,
    profile: crate::text_layout::TextLayoutProfile,
) -> Vec<MwndTextToken> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::with_capacity(chars.len());
    let mut i = 0usize;
    while i < chars.len() {
        let (start, ch) = chars[i];
        if ch == '＄' && i + 2 < chars.len() && matches!(chars[i + 1].1, 'Ａ' | 'Ｂ') {
            let mut j = i + 2;
            let mut code = 0i32;
            let mut digits = 0usize;
            while j < chars.len() {
                let digit = match chars[j].1 {
                    '０'..='９' => chars[j].1 as u32 - '０' as u32,
                    _ => break,
                };
                code = code.saturating_mul(10).saturating_add(digit as i32);
                digits += 1;
                j += 1;
            }
            if digits > 0 {
                let end = chars.get(j).map(|v| v.0).unwrap_or(text.len());
                out.push(MwndTextToken {
                    moji_type: if chars[i + 1].1 == 'Ａ' { 1 } else { 2 },
                    code,
                    ch: '\0',
                    byte_start: start,
                    byte_end: end,
                    cluster_start: true,
                });
                i = j;
                continue;
            }
        }
        let end = chars.get(i + 1).map(|v| v.0).unwrap_or(text.len());
        out.push(MwndTextToken {
            moji_type: 0,
            code: ch as i32,
            ch,
            byte_start: start,
            byte_end: end,
            cluster_start: true,
        });
        i += 1;
    }
    if profile == crate::text_layout::TextLayoutProfile::Native {
        return out;
    }
    let mut projected = Vec::new();
    let mut i = 0;
    while i < out.len() {
        if out[i].moji_type != 0 {
            projected.push(out[i]);
            i += 1;
            continue;
        }
        let start = out[i].byte_start;
        let mut end = out[i].byte_end;
        i += 1;
        while i < out.len() && out[i].moji_type == 0 {
            end = out[i].byte_end;
            i += 1;
        }
        for display in profile.chars(&text[start..end]) {
            projected.push(MwndTextToken {
                moji_type: 0,
                code: display.ch as i32,
                ch: display.ch,
                byte_start: start + display.bytes.start,
                byte_end: start + display.bytes.end,
                cluster_start: display.cluster_start,
            });
        }
    }
    projected
}

/// Direct translation of C_elm_mwnd_msg::add_msg_sub for both horizontal and
/// vertical writing. Returns the unconsumed suffix from the first token that
/// cannot fit.
fn mwnd_append_styled_text(ctx: &CommandContext, m: &mut MwndState, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let tokens = mwnd_text_tokens(text, ctx.font_cache.layout_profile());
    let (max_w, max_h) = mwnd_message_extent(m);
    let (space_x, _) = m.moji_space.unwrap_or((-1, 10));
    let def_size = m.default_moji_size.max(1);

    for token in tokens {
        let ch = token.ch;
        if token.moji_type == 0 && ch == '\r' {
            continue;
        }
        if token.moji_type == 0 && ch == '\n' {
            mwnd_new_line_indent_state(m);
            continue;
        }
        if token.moji_type == 0 && ch == '\u{0007}' {
            mwnd_new_line_no_indent_state(m);
            continue;
        }

        let size = mwnd_current_moji_size(m);
        let cell = if token.moji_type == 0 && ctx.font_cache.layout_profile().uses_font_metrics(ch)
        {
            ctx.font_cache.display_cell_width(ch, size)
        } else if token.moji_type == 0 && ctx.font_cache.layout_profile().columns(ch) == 0 {
            0
        } else if token.moji_type == 0 && ctx.font_cache.layout_profile().columns(ch) == 1 {
            (size / 2).max(1)
        } else {
            size
        };
        let check = if cell == 0 {
            0
        } else {
            cell.saturating_add(space_x)
        };
        let axis = if m.vertical_writing {
            m.cursor_pos.1
        } else {
            m.cursor_pos.0
        };
        let axis_max = if m.vertical_writing { max_h } else { max_w };
        let force_wrap =
            token.cluster_start && axis.saturating_add(check) > axis_max.saturating_add(def_size);
        let soft_wrap = token.cluster_start
            && axis.saturating_add(check) > axis_max
            && !(token.moji_type == 0 && is_mwnd_kinsoku_moji(ch));
        let mut auto_indent = false;
        if force_wrap || soft_wrap {
            mwnd_new_line_indent_state(m);
            auto_indent = true;
        }
        if auto_indent && token.moji_type == 0 && matches!(ch, ' ' | '\u{3000}') {
            continue;
        }
        let overflow = if m.vertical_writing {
            m.cursor_pos.0 <= -max_w
        } else {
            m.cursor_pos.1 >= max_h
        };
        if overflow {
            return text[token.byte_start..].to_string();
        }

        if let Some(pending) = m.ruby_pending.as_mut()
            && pending.start_pos.is_none()
        {
            pending.start_pos = Some(m.cursor_pos);
            m.ruby_start_pos = m.cursor_pos;
            m.ruby_start_ready = false;
        }

        let (mut x, mut y) = m.cursor_pos;
        let previous = m.glyphs.last().map(|g| (g.x, g.y, g.reveal_index));
        if cell == 0
            && let Some((px, py, _)) = previous
        {
            x = px.saturating_sub(m.moji_rep_pos.0);
            y = py.saturating_sub(m.moji_rep_pos.1);
        }
        mwnd_append_glyph(ctx, m, token.moji_type, token.code, ch, false, x, y, size);
        if !token.cluster_start
            && let Some((_, _, index)) = previous
            && let Some(glyph) = m.glyphs.last_mut()
        {
            glyph.reveal_index = index;
        }
        if m.vertical_writing {
            m.cursor_pos.1 =
                m.cursor_pos
                    .1
                    .saturating_add(if cell == 0 { 0 } else { check.max(1) });
        } else {
            m.cursor_pos.0 =
                m.cursor_pos
                    .0
                    .saturating_add(if cell == 0 { 0 } else { check.max(1) });
        }

        if token.moji_type == 0 && mwnd_is_indent_open(ch) {
            if m.line_head {
                mwnd_set_indent_state(m, Some(ch));
            } else if m.indent_moji == Some(ch) {
                m.indent_count = m.indent_count.saturating_add(1);
            }
        }
        if token.moji_type == 0
            && m.indent_count > 0
            && let Some(open) = m.indent_moji
            && mwnd_matching_indent_close(open, ch)
        {
            m.indent_count -= 1;
            if m.indent_count == 0 {
                mwnd_clear_indent_state(m);
            }
        }
        m.line_head = false;
        let _ = token.byte_end;
    }
    String::new()
}

fn mwnd_finish_ruby(ctx: &CommandContext, m: &mut MwndState) {
    let Some(pending) = m.ruby_pending.take() else {
        return;
    };
    if pending.text.is_empty() {
        return;
    }
    let Some((start_x, start_y)) = pending.start_pos else {
        log::error!("MWND.RUBY ended without any body glyph");
        return;
    };
    let (end_x, end_y) = m.cursor_pos;
    let ruby_chars: Vec<char> = ctx
        .font_cache
        .layout_profile()
        .chars(&pending.text)
        .into_iter()
        .map(|c| c.ch)
        .collect();
    if ruby_chars.is_empty() {
        return;
    }
    // Preserve original ruby distribution and integer rounding whenever the
    // display widths are unchanged, including ordinary Japanese annotations.
    if ctx.font_cache.layout_profile() == crate::text_layout::TextLayoutProfile::UnicodeCells
        && ruby_chars.iter().any(|&ch| {
            ctx.font_cache.display_cell_width(ch, m.ruby_size.max(1))
                != crate::text_layout::TextLayoutProfile::Native.cell(ch, m.ruby_size.max(1))
        })
    {
        let profile = ctx.font_cache.layout_profile();
        let size = m.ruby_size.max(1);
        if (m.vertical_writing && start_x != end_x) || (!m.vertical_writing && start_y != end_y) {
            log::error!("MWND.RUBY body crossed a line or column; suppressing ruby");
            return;
        }
        let display = profile.chars(&pending.text);
        let clusters = display.iter().filter(|c| c.cluster_start).count() as i64;
        let extent: i64 = display
            .iter()
            .map(|c| ctx.font_cache.display_cell_width(c.ch, size))
            .sum();
        let body = if m.vertical_writing {
            end_y - start_y
        } else {
            end_x - start_x
        };
        let spacing = ((body - extent) / (clusters + 1)).max(0);
        let start = if m.vertical_writing { start_y } else { start_x };
        let mut axis = (start + (body - extent - spacing * (clusters - 1).max(0)) / 2).max(0);
        let mut anchor = axis;
        let mut display = display.into_iter().peekable();
        while let Some(c) = display.next() {
            let cell = ctx.font_cache.display_cell_width(c.ch, size);
            if c.cluster_start {
                anchor = axis;
            }
            let pos = if cell == 0 { anchor } else { axis };
            let (x, y) = if m.vertical_writing {
                (start_x + size + m.ruby_space, pos)
            } else {
                (pos, start_y - size - m.ruby_space)
            };
            mwnd_append_glyph(ctx, m, 0, c.ch as i32, c.ch, true, x, y, size);
            axis += cell;
            // Spacing belongs between complete clusters, not between marks.
            if display.peek().is_some_and(|next| next.cluster_start) {
                axis += spacing;
            }
        }
        m.ruby_start_pos = (0, 0);
        m.ruby_start_ready = false;
        return;
    }
    let ruby_size = m.ruby_size.max(1);
    let n = ruby_chars.len() as i64;
    let (max_w, max_h) = mwnd_message_extent(m);

    if m.vertical_writing {
        if start_x != end_x {
            log::error!("MWND.RUBY body crossed a column; original engine suppresses this ruby");
            return;
        }
        let msg_height = end_y.saturating_sub(start_y).max(0);
        let mut spacing = (msg_height - ruby_size.saturating_mul(n)) / (n + 1);
        let mut y = start_y.saturating_add(spacing);
        if spacing < 0 {
            spacing = 0;
            let total = ruby_size.saturating_mul(n);
            y = start_y + msg_height / 2 - total / 2;
            if y < 0 {
                y = start_y;
            }
            if y.saturating_add(total) >= max_h.saturating_add(m.default_moji_size.max(1)) {
                y = start_y.saturating_add(msg_height).saturating_sub(total);
            }
        }
        let x = start_x
            .saturating_add(ruby_size)
            .saturating_add(m.ruby_space);
        for ch in ruby_chars {
            let half_rep = if ctx.font_cache.layout_profile().columns(ch) == 1 {
                ruby_size / 4
            } else {
                0
            };
            mwnd_append_glyph(
                ctx,
                m,
                0,
                ch as i32,
                ch,
                true,
                x,
                y.saturating_add(half_rep),
                ruby_size,
            );
            y = y.saturating_add(ruby_size).saturating_add(spacing);
        }
    } else {
        if start_y != end_y {
            log::error!("MWND.RUBY body crossed a line; original engine suppresses this ruby");
            return;
        }
        let msg_width = end_x.saturating_sub(start_x).max(0);
        let mut spacing = (msg_width - ruby_size.saturating_mul(n)) / (n + 1);
        let mut x = start_x.saturating_add(spacing);
        if spacing < 0 {
            spacing = 0;
            let total = ruby_size.saturating_mul(n);
            x = start_x + msg_width / 2 - total / 2;
            if x < 0 {
                x = start_x;
            }
            if x.saturating_add(total) >= max_w.saturating_add(m.default_moji_size.max(1)) {
                x = start_x.saturating_add(msg_width).saturating_sub(total);
            }
        }
        let y = start_y
            .saturating_sub(ruby_size)
            .saturating_sub(m.ruby_space);
        for ch in ruby_chars {
            let half_rep = if ctx.font_cache.layout_profile().columns(ch) == 1 {
                ruby_size / 4
            } else {
                0
            };
            mwnd_append_glyph(
                ctx,
                m,
                0,
                ch as i32,
                ch,
                true,
                x.saturating_add(half_rep),
                y,
                ruby_size,
            );
            x = x.saturating_add(ruby_size).saturating_add(spacing);
        }
    }
    m.ruby_start_pos = (0, 0);
    m.ruby_start_ready = false;
}

fn mwnd_message_cursor_pos(m: &MwndState) -> (i64, i64) {
    let (base_x, base_y) = m.message_pos.unwrap_or((0, 0));
    (
        base_x
            .saturating_add(m.cursor_pos.0)
            .saturating_add(m.moji_rep_pos.0),
        base_y
            .saturating_add(m.cursor_pos.1)
            .saturating_add(m.moji_rep_pos.1),
    )
}

fn set_mwnd_key_icon_wait(ctx: &mut CommandContext, m: &mut MwndState, mode: i64) {
    m.key_icon_appear = true;
    m.key_icon_mode = mode;
    if m.icon_pos_type == 1 {
        m.key_icon_pos = Some(mwnd_message_cursor_pos(m));
    }
    if mode == 1 {
        ctx.ui.begin_wait_page_message();
    } else {
        ctx.ui.begin_wait_message();
    }
    let msg = &mut ctx.ui.mwnd.msg;
    msg.wait_for_voice = m.koe_play_flag
        && m.koe.is_some_and(|(no, _)| no >= 0)
        && (!m.koe_no_auto_mode_flag || ctx.globals.syscom.original_config.koe_mode == 2);
    let end = msg.wait_message_len;
    msg.wait_message_len = end.saturating_sub(m.auto_mode_end_moji_cnt.max(0) as usize);
    m.auto_mode_end_moji_cnt = end as i64;
}

fn start_mwnd_auto_message(ctx: &mut CommandContext, m: &mut MwndState) {
    m.name_appear = true;
    m.key_icon_appear = false;
    m.key_icon_pos = None;
    m.key_icon_mode = 0;
    if !m.open {
        let old_open = m.open;
        m.open = true;
        m.window_appear = true;
        mwnd_state_trace_event(
            ctx,
            "AUTO_MESSAGE_OPEN",
            -1,
            usize::MAX,
            old_open,
            m.open,
            m,
        );
        ctx.ui.begin_mwnd_open(
            m.open_anime_type,
            ctx.mwnd_animation_time(m.open_anime_time),
        );
    } else {
        ctx.ui.show_message_bg(true);
    }
}

fn clear_mwnd_face_list(ctx: &mut CommandContext, stage_idx: i64, m: &mut MwndState) {
    m.face_file.clear();
    m.face_no = 0;
    let mut face_list = std::mem::take(&mut m.face_list);
    for obj in &mut face_list {
        if let Some(slot) = obj.nested_runtime_slot {
            object_clear_backend(ctx, obj, stage_idx, slot);
        }
        let slot = obj.nested_runtime_slot;
        *obj = ObjectState::default();
        obj.nested_runtime_slot = slot;
    }
    m.face_list = face_list;
}

fn clear_mwnd_message_block_now(ctx: &mut CommandContext, stage_idx: i64, m: &mut MwndState) {
    clear_mwnd_face_list(ctx, stage_idx, m);
    mwnd_clear_message_layout(m);
    m.name_text.clear();
    m.name_glyphs.clear();
    m.name_appear = false;
    m.chara_color_mod = None;
    m.chara_moji_color = None;
    m.chara_shadow_color = None;
    m.chara_fuchi_color = None;
    m.key_icon_appear = false;
    m.key_icon_pos = None;
    ctx.ui.clear_message();
    ctx.ui.clear_name();
    m.multi_msg = false;
    ctx.globals.script.multi_msg_mode = false;
    m.text_dirty = false;
    m.clear_ready = false;
    m.msg_block_started = false;
}

fn clear_mwnd_for_novel_one_msg(m: &mut MwndState) {
    m.chara_color_mod = None;
    m.chara_moji_color = None;
    m.chara_shadow_color = None;
    m.chara_fuchi_color = None;
    m.koe = None;
    m.koe_play_flag = false;
    m.koe_no_auto_mode_flag = false;
}

fn start_mwnd_msg_block_if_needed(ctx: &mut CommandContext, stage_idx: i64, m: &mut MwndState) {
    if m.msg_block_started {
        return;
    }

    // tnm_msg_proc_start_msg_block(): a deferred CLEAR is materialized here.
    // Even without CLEAR, the original proactively clears when the configured
    // overflow margin says that another message cannot safely fit.
    if m.clear_ready || (m.overflow_check_size > 0 && !mwnd_add_msg_check(m, false)) {
        clear_mwnd_message_block_now(ctx, stage_idx, m);
        ctx.globals.syscom.current_save_full_message.clear();
    }
    clear_mwnd_for_novel_one_msg(m);
    // The original advances message-back once for every newly started block,
    // independent of whether the visible window already contains text.
    msgbk_next(ctx);
    m.clear_ready = false;
    m.msg_block_started = true;

    // Mirror C++ `tnm_msg_proc_start_msg_block` (eng_message.cpp): clear the
    // m_local_save buffer and (unless dont_set_save_point is on) take a fresh
    // savepoint. Without this hook, SAVEPOINT only fires on the explicit
    // GLOBAL_SAVEPOINT script command - games that rely on the engine's
    // automatic per-message-block savepoint (Rewrite included) would otherwise
    // never accumulate a snapshot, and every SAVE would silently no-op.
    ctx.local_save_snapshot = None;
    ctx.request_auto_savepoint();
}

fn mwnd_add_read_flag(m: &mut MwndState, scene_no: i64, flag_no: i64) {
    m.read_flag_stock.push((scene_no, flag_no));
}

fn mwnd_commit_read_flags(ctx: &mut CommandContext, m: &mut MwndState) {
    for (scene_no, flag_no) in std::mem::take(&mut m.read_flag_stock) {
        ctx.globals.set_read_flag(scene_no, flag_no);
    }
}

fn apply_mwnd_novel_clear(ctx: &mut CommandContext, m: &mut MwndState) {
    mwnd_commit_read_flags(ctx, m);
    mwnd_clear_message_layout(m);
    m.key_icon_appear = false;
    m.key_icon_pos = None;
    ctx.ui.clear_message();
    // C_elm_mwnd_msg::novel_clear keeps the cursor on the next indented line.
    mwnd_new_line_indent_state(m);
    m.msg_text.push('\n');
    m.multi_msg = false;
    ctx.globals.script.multi_msg_mode = false;
    ctx.globals.script.cur_koe_no = -1;
    ctx.globals.script.cur_chr_no = -1;
    ctx.globals.syscom.replay_koe = None;
    m.text_dirty = false;
    m.clear_ready = false;
    m.msg_block_started = false;
}

pub(crate) fn novel_clear_current_mwnd_after_wait(ctx: &mut CommandContext) {
    let (form_id, stage_idx, mwnd_idx) = current_mwnd_target(ctx);
    with_stage_state(ctx, form_id, |ctx, st| {
        ensure_mwnd(ctx, st, stage_idx, mwnd_idx);
        let Some(list) = st.mwnd_lists.get_mut(&stage_idx) else {
            return false;
        };
        let Some(m) = list.get_mut(mwnd_idx) else {
            return false;
        };
        apply_mwnd_novel_clear(ctx, m);
        true
    });
}

fn mark_mwnd_clear_ready(ctx: &mut CommandContext, m: &mut MwndState) {
    // C++ tnm_msg_proc_clear_ready clears the global script-trigger skip.
    // NovelClear intentionally does not call this helper.
    ctx.clear_script_trigger_skip();
    m.clear_ready = true;
    m.msg_block_started = false;
    m.multi_msg = false;
    ctx.globals.script.multi_msg_mode = false;
    ctx.globals.script.cur_koe_no = -1;
    ctx.globals.script.cur_chr_no = -1;
    ctx.globals.script.auto_mode_moji_cnt = 0;
    ctx.globals.syscom.replay_koe = None;
    if ctx.globals.script.async_msg_mode_once {
        ctx.globals.script.async_msg_mode = false;
        ctx.globals.script.async_msg_mode_once = false;
    }
    m.text_dirty = false;
    // tnm_msg_proc_clear_ready commits every PRINT/KOE/selection flag that
    // belongs to this message block before the next block can begin.
    mwnd_commit_read_flags(ctx, m);
}

fn wait_after_mwnd_print_if_needed(ctx: &mut CommandContext, m: &mut MwndState) {
    if !ctx.globals.script.async_msg_mode && !m.multi_msg {
        // tnm_msg_proc_print() queues TNM_PROC_TYPE_MESSAGE_WAIT only.  It
        // waits for typewriter reveal completion; it does not wait for a key
        // and must not mark the message block clear-ready.
        m.key_icon_appear = false;
        m.key_icon_pos = None;
        ctx.ui.begin_message_reveal_wait();
        ctx.wait.wait_message_reveal();
        ctx.request_message_wait_proc_boundary();
    }
}

pub fn cd_text_current_mwnd(ctx: &mut CommandContext, text: &str, rf_flag_no: i64) -> bool {
    ctx.prepare_text_font();
    let text = super::global::expand_name_flags(ctx, text);
    let text = text.as_str();
    let (form_id, stage_idx, mwnd_idx) = current_mwnd_target(ctx);
    ctx.globals.last_mwnd_stage_idx = stage_idx;
    ctx.globals.last_mwnd_no = Some(mwnd_idx);
    ctx.globals.last_mwnd_element = ctx.globals.current_mwnd_element.clone();
    with_stage_state(ctx, form_id, |ctx, st| {
        ensure_mwnd(ctx, st, stage_idx, mwnd_idx);
        let Some(list) = st.mwnd_lists.get_mut(&stage_idx) else {
            return false;
        };
        let Some(m) = list.get_mut(mwnd_idx) else {
            return false;
        };

        if !text.is_empty() {
            start_mwnd_msg_block_if_needed(ctx, stage_idx, m);
            let overflow = mwnd_append_styled_text(ctx, m, text);
            let accepted_len = text.len().saturating_sub(overflow.len());
            let accepted = &text[..accepted_len];
            if !accepted.is_empty() {
                syscom::append_current_save_message(ctx, accepted);
                m.msg_text.push_str(accepted);
                start_mwnd_auto_message(ctx, m);
                ctx.ui.append_message(accepted);
                msgbk_add_text(ctx, accepted);
                let read_scene_no = ctx.current_scene_no.unwrap_or(-1);
                ctx.set_current_read_flag_for_skip(read_scene_no, rf_flag_no);
                mwnd_add_read_flag(m, read_scene_no, rf_flag_no);
                m.text_dirty = true;
                wait_after_mwnd_print_if_needed(ctx, m);
            }
        }
        true
    })
}

pub fn cd_name_current_mwnd(ctx: &mut CommandContext, name: &str) -> bool {
    ctx.prepare_text_font();
    let (form_id, stage_idx, mwnd_idx) = current_mwnd_target(ctx);
    ctx.globals.last_mwnd_stage_idx = stage_idx;
    ctx.globals.last_mwnd_no = Some(mwnd_idx);
    ctx.globals.last_mwnd_element = ctx.globals.current_mwnd_element.clone();
    with_stage_state(ctx, form_id, |ctx, st| {
        ensure_mwnd(ctx, st, stage_idx, mwnd_idx);
        let Some(list) = st.mwnd_lists.get_mut(&stage_idx) else {
            return false;
        };
        let Some(m) = list.get_mut(mwnd_idx) else {
            return false;
        };

        start_mwnd_msg_block_if_needed(ctx, stage_idx, m);
        if m.name_text.is_empty() {
            super::syscom::reveal_config_voice_name(ctx, name);
            let resolved_name = resolve_gameexe_namae(&ctx.tables, name);
            let display_name = super::global::expand_name_flags(ctx, &resolved_name.display);
            m.chara_color_mod = resolved_name.color_mod;
            m.chara_moji_color = resolved_name.moji_color_no;
            m.chara_shadow_color = resolved_name.shadow_color_no;
            m.chara_fuchi_color = resolved_name.fuchi_color_no;
            m.name_text = display_name.clone();
            m.name_appear = !display_name.is_empty();
            mwnd_rebuild_name_glyphs(ctx, m, mwnd_idx, &display_name);
            ctx.ui.set_name(display_name.clone());
            if !display_name.is_empty() {
                msgbk_add_name(ctx, &display_name);
            }
        }
        true
    })
}

fn dispatch_mwnd_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    form_id: u32,
    stage_idx: i64,
    mwnd_idx: usize,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    ensure_mwnd(ctx, st, stage_idx, mwnd_idx);

    if matches!(
        op,
        constants::MWND_BUTTON | constants::MWND_FACE | constants::MWND_OBJECT
    ) {
        let selector_key = if op == constants::MWND_BUTTON {
            "button"
        } else if op == constants::MWND_FACE {
            "face"
        } else {
            "object"
        };
        let (mut child_list, mut strict) = {
            let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
            let m = &mut list[mwnd_idx];
            match selector_key {
                "button" => (std::mem::take(&mut m.button_list), m.button_list_strict),
                "face" => (std::mem::take(&mut m.face_list), m.face_list_strict),
                _ => (std::mem::take(&mut m.object_list), m.object_list_strict),
            }
        };
        let handled = if tail.is_empty() {
            push_ok(ctx, ret_form);
            true
        } else if tail.len() == 2
            && (tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
        {
            let child_idx = tail[1] as i64;
            let element_prefix =
                mwnd_embedded_object_prefix(ctx, stage_idx, mwnd_idx, op, child_idx);
            dispatch_embedded_object_item_ref(
                ctx,
                st,
                stage_idx,
                &mut child_list,
                strict,
                child_idx,
                ret_form,
                al_id,
                &format!("mwnd_{selector_key}_{stage_idx}_{mwnd_idx}"),
                element_prefix,
            )
        } else if tail.len() == 1 {
            dispatch_embedded_object_list_op(
                ctx,
                stage_idx,
                &mut child_list,
                &mut strict,
                tail[0],
                script_args,
                ret_form,
            )
            .unwrap_or(false)
        } else {
            let (child_idx, child_op, child_tail) = if tail.len() >= 3
                && (tail[0] == -1
                    || tail[0] == ctx.ids.elm_array
                    || tail[0] == super::codes::ELM_ARRAY)
            {
                (tail[1] as i64, tail[2], &tail[3..])
            } else if tail.len() >= 2 {
                (tail[0] as i64, tail[1], &tail[2..])
            } else {
                (0, 0, &tail[0..0])
            };
            if child_tail.is_empty() && tail.len() < 2 {
                false
            } else {
                let element_prefix =
                    mwnd_embedded_object_prefix(ctx, stage_idx, mwnd_idx, op, child_idx);
                dispatch_embedded_object_item_op(
                    ctx,
                    st,
                    stage_idx,
                    &mut child_list,
                    strict,
                    child_idx,
                    child_op,
                    child_tail,
                    script_args,
                    ret_form,
                    rhs,
                    al_id,
                    &format!("mwnd_{selector_key}_{stage_idx}_{mwnd_idx}"),
                    Some(element_prefix),
                )
            }
        };
        {
            let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
            let m = &mut list[mwnd_idx];
            match selector_key {
                "button" => {
                    m.button_list = child_list;
                    m.button_list_strict = strict;
                }
                "face" => {
                    m.face_list = child_list;
                    m.face_list_strict = strict;
                }
                _ => {
                    m.object_list = child_list;
                    m.object_list_strict = strict;
                }
            }
        }
        if handled {
            return true;
        }
    }

    let k = resolve_mwnd_op_kind(&ctx.ids, op);

    match k {
        MwndOpKind::SetWaku => {
            let requested = script_args.first().and_then(Value::as_i64);
            let requested_name = script_args.get(1).and_then(Value::as_i64);
            apply_mwnd_waku_from_gameexe(ctx, st, stage_idx, mwnd_idx, requested);
            apply_mwnd_name_waku_from_gameexe(ctx, st, stage_idx, mwnd_idx, requested_name);
            push_ok(ctx, ret_form);
            return true;
        }
        MwndOpKind::InitWakuFile => {
            init_mwnd_waku_file_from_current_template(ctx, st, stage_idx, mwnd_idx);
            push_ok(ctx, ret_form);
            return true;
        }
        MwndOpKind::ClearFace => {
            let m = &mut st.mwnd_lists.get_mut(&stage_idx).unwrap()[mwnd_idx];
            clear_mwnd_face_list(ctx, stage_idx, m);
            push_ok(ctx, ret_form);
            return true;
        }
        MwndOpKind::SetFace => {
            let face_file = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("")
                .to_string();
            let mut ints = script_args.iter().filter_map(Value::as_i64);
            let face_no = ints.next().unwrap_or(0);
            let face_idx = if face_no < 0 {
                None
            } else {
                Some(face_no as usize)
            };
            let mut face_list = {
                let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
                let m = &mut list[mwnd_idx];
                m.face_no = face_no;
                m.face_file = face_file.clone();
                if !face_file.is_empty() {
                    m.aux_str_props.insert(op, face_file.clone());
                }
                m.props.insert(op, face_no);
                if let Some(idx) = face_idx
                    && m.face_list.len() <= idx
                {
                    m.face_list.resize_with(idx + 1, ObjectState::default);
                }
                std::mem::take(&mut m.face_list)
            };
            if let Some(idx) = face_idx {
                create_mwnd_face_object(
                    ctx,
                    st,
                    stage_idx,
                    mwnd_idx,
                    idx,
                    &face_file,
                    &mut face_list[idx],
                );
            }
            {
                let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
                list[mwnd_idx].face_list = face_list;
            }
            push_ok(ctx, ret_form);
            return true;
        }
        _ => {}
    }

    let list = st.mwnd_lists.get_mut(&stage_idx).unwrap();
    let m = &mut list[mwnd_idx];

    match k {
        MwndOpKind::MsgBlock => {
            start_mwnd_msg_block_if_needed(ctx, stage_idx, m);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::OpenWait | MwndOpKind::OpenNowait => {
            let old_open = m.open;
            m.open = true;
            m.window_appear = true;
            mwnd_state_trace_event(
                ctx,
                if matches!(k, MwndOpKind::OpenWait) {
                    "MWND_OPEN_WAIT"
                } else {
                    "MWND_OPEN_NOWAIT"
                },
                stage_idx,
                mwnd_idx,
                old_open,
                m.open,
                m,
            );
            m.text_dirty = false;
            let anime_time = ctx.mwnd_animation_time(m.open_anime_time);
            ctx.ui.show_message_bg(true);
            ctx.ui.begin_mwnd_open(m.open_anime_type, anime_time);
            if matches!(k, MwndOpKind::OpenWait) && anime_time > 0 {
                ctx.wait.wait_mwnd_animation(anime_time.max(0) as u64);
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::CloseWait | MwndOpKind::CloseNowait => {
            // Original tnm_msg_proc_close() is a strict no-op when the window is
            // already closed. In particular it does not advance backlog state or
            // destroy the pending message-block/clear-ready state.
            if !m.open {
                push_ok(ctx, ret_form);
                return true;
            }

            mwnd_commit_read_flags(ctx, m);
            let old_open = m.open;
            m.open = false;
            m.window_appear = false;
            mwnd_state_trace_event(
                ctx,
                if matches!(k, MwndOpKind::CloseWait) {
                    "MWND_CLOSE_WAIT"
                } else {
                    "MWND_CLOSE_NOWAIT"
                },
                stage_idx,
                mwnd_idx,
                old_open,
                m.open,
                m,
            );

            // C_elm_mwnd::close() terminates the open animation and starts
            // the close animation. It deliberately preserves message text,
            // key-icon, multi-message,
            // selection, clear-ready and message-block state. Those are cleared
            // by the corresponding message operations, not by CLOSE.
            ctx.ui.show_message_bg(false);
            if ctx.globals.focused_stage_mwnd
                == Some((current_stage_form_id(ctx), stage_idx, mwnd_idx))
            {
                ctx.globals.focused_stage_mwnd = None;
            }
            let anime_time = ctx.mwnd_animation_time(m.close_anime_time);
            ctx.ui.begin_mwnd_close(m.close_anime_type, anime_time);
            if matches!(k, MwndOpKind::CloseWait) && anime_time > 0 {
                ctx.wait.wait_mwnd_animation(anime_time.max(0) as u64);
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::EndClose => {
            // C++ ELM_MWND_END_CLOSE calls C_elm_mwnd::end_close(), which only
            // terminates the close animation. It must not change
            // m_window_appear/open or clear message-window state.
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::CheckOpen => {
            ctx.stack.push(Value::Int(if m.open { 1 } else { 0 }));
            true
        }
        MwndOpKind::Clear => {
            mark_mwnd_clear_ready(ctx, m);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::NovelClear => {
            apply_mwnd_novel_clear(ctx, m);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::NewLineNoIndent => {
            m.msg_text.push('\u{0007}');
            mwnd_new_line_no_indent_state(m);
            ctx.ui.append_linebreak();
            msgbk_add_new_line_no_indent(ctx);
            m.text_dirty = true;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::NewLineIndent => {
            m.msg_text.push('\n');
            mwnd_new_line_indent_state(m);
            ctx.ui.append_linebreak();
            msgbk_add_new_line_indent(ctx);
            m.text_dirty = true;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::Print => {
            ctx.request_read_flag_no_for_mwnd(form_id, stage_idx, mwnd_idx);
            let msg = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("");
            let msg = super::global::expand_name_flags(ctx, msg);
            let msg = msg.as_str();
            if !msg.is_empty() {
                let overflow = mwnd_append_styled_text(ctx, m, msg);
                let accepted_len = msg.len().saturating_sub(overflow.len());
                let accepted = &msg[..accepted_len];
                if !accepted.is_empty() {
                    syscom::append_current_save_message(ctx, accepted);
                    m.msg_text.push_str(accepted);
                    start_mwnd_auto_message(ctx, m);
                    ctx.ui.append_message(accepted);
                    msgbk_add_text(ctx, accepted);
                    m.text_dirty = true;
                    wait_after_mwnd_print_if_needed(ctx, m);
                }
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::AddMsg => {
            let msg = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("");
            let overflow = if msg.is_empty() {
                String::new()
            } else {
                let overflow = mwnd_append_styled_text(ctx, m, msg);
                let accepted_len = msg.len().saturating_sub(overflow.len());
                let accepted = &msg[..accepted_len];
                if !accepted.is_empty() {
                    syscom::append_current_save_message(ctx, accepted);
                    m.msg_text.push_str(accepted);
                    start_mwnd_auto_message(ctx, m);
                    ctx.ui.append_message(accepted);
                    msgbk_add_text(ctx, accepted);
                    m.text_dirty = true;
                    wait_after_mwnd_print_if_needed(ctx, m);
                }
                overflow
            };
            if prop_access::ret_form_is_string_opt(ret_form) {
                ctx.stack.push(Value::Str(overflow));
            } else {
                push_ok(ctx, ret_form);
            }
            true
        }
        MwndOpKind::AddMsgCheck => {
            let new_line_flag = script_args.first().and_then(Value::as_i64).unwrap_or(0) != 0;
            ctx.stack
                .push(Value::Int(if mwnd_add_msg_check(m, new_line_flag) {
                    1
                } else {
                    0
                }));
            true
        }
        MwndOpKind::WaitMsg => {
            // TNM_PROC_TYPE_MESSAGE_WAIT: reveal completion only.
            m.key_icon_appear = false;
            m.key_icon_pos = None;
            ctx.ui.begin_message_reveal_wait();
            ctx.wait.wait_message_reveal();
            ctx.request_message_wait_proc_boundary();
            m.text_dirty = false;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::Pp => {
            // Original order is MESSAGE_WAIT then MESSAGE_KEY_WAIT.  Keeping
            // C++ pushes MESSAGE_KEY_WAIT below MESSAGE_WAIT. Preserve that
            // proc order so reveal completion cannot consume the key wait.
            set_mwnd_key_icon_wait(ctx, m, 0);
            ctx.wait.wait_message_reveal_then_key();
            ctx.request_message_wait_proc_boundary();
            m.text_dirty = false;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::R => {
            if ctx.globals.script.ignore_r_flag {
                push_ok(ctx, ret_form);
                return true;
            }
            // Normal-mode R queues MESSAGE_WAIT -> MESSAGE_KEY_WAIT -> CLEAR.
            // Novel mode uses NOVEL_CLEAR unless the prospective newline would
            // overflow, in which case it behaves like PAGE.  The common game
            // path uses clear-ready; preserve the novel immediate-clear helper
            // only for the non-overflow branch below.
            let novel_clear =
                m.novel_mode == 1 && !(m.overflow_check_size > 0 && !mwnd_add_msg_check(m, true));
            let icon_mode = if m.novel_mode == 1 && !novel_clear {
                1
            } else {
                0
            };
            set_mwnd_key_icon_wait(ctx, m, icon_mode);
            // CLEAR/NOVEL_CLEAR runs only after the key wait in C++; defer the
            // mutation until CommandContext::advance_message_wait().
            if novel_clear {
                ctx.ui.request_novel_clear_message_on_wait_end();
            } else {
                ctx.ui.request_clear_message_on_wait_end();
            }
            ctx.wait.wait_message_reveal_then_key();
            ctx.request_message_wait_proc_boundary();
            m.text_dirty = false;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::PageWait => {
            let icon_mode = if m.novel_mode == 1 { 1 } else { 0 };
            set_mwnd_key_icon_wait(ctx, m, icon_mode);
            ctx.ui.request_clear_message_on_wait_end();
            ctx.wait.wait_message_reveal_then_key();
            ctx.request_message_wait_proc_boundary();
            m.text_dirty = false;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetName => {
            if !m.name_text.is_empty() {
                push_ok(ctx, ret_form);
                return true;
            }
            let s = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("");
            super::syscom::reveal_config_voice_name(ctx, s);
            let resolved_name = resolve_gameexe_namae(&ctx.tables, s);
            let display_name = super::global::expand_name_flags(ctx, &resolved_name.display);
            m.chara_color_mod = resolved_name.color_mod;
            m.chara_moji_color = resolved_name.moji_color_no;
            m.chara_shadow_color = resolved_name.shadow_color_no;
            m.chara_fuchi_color = resolved_name.fuchi_color_no;
            m.name_text = display_name.clone();
            m.name_appear = !display_name.is_empty();
            mwnd_rebuild_name_glyphs(ctx, m, mwnd_idx, &display_name);
            ctx.ui.set_name(display_name.clone());
            if !display_name.is_empty() {
                msgbk_add_name(ctx, &display_name);
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::NextMsg => {
            msgbk_next(ctx);
            mwnd_begin_next_message_page(m);
            m.text_dirty = false;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::MultiMsg => {
            m.multi_msg = true;
            ctx.globals.script.multi_msg_mode = true;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::Sel | MwndOpKind::SelCancel | MwndOpKind::SelMsg | MwndOpKind::SelMsgCancel => {
            ctx.request_read_flag_no_for_mwnd(form_id, stage_idx, mwnd_idx);
            if m.clear_ready {
                clear_mwnd_message_block_now(ctx, stage_idx, m);
            }
            if !m.line_head && !m.glyphs.is_empty() {
                mwnd_new_line_no_indent_state(m);
            }
            let mut choices = parse_mwnd_selection_args(script_args, rhs);
            for choice in &mut choices {
                choice.text = super::global::expand_name_flags(ctx, &choice.text);
            }
            let cancel_enable = matches!(k, MwndOpKind::SelCancel | MwndOpKind::SelMsgCancel);
            let close_mwnd = matches!(k, MwndOpKind::Sel | MwndOpKind::SelCancel);

            let old_open = m.open;
            m.open = true;
            m.window_appear = true;
            mwnd_state_trace_event(
                ctx,
                "MWND_SELECTION_OPEN",
                stage_idx,
                mwnd_idx,
                old_open,
                m.open,
                m,
            );
            ctx.ui.begin_mwnd_open(
                m.open_anime_type,
                ctx.mwnd_animation_time(m.open_anime_time),
            );

            layout_mwnd_choices(ctx, m, &mut choices);
            let disp_item_count = choices.len();
            let cursor = choices.iter().position(|c| c.kind == 1).unwrap_or(0);
            m.selection = Some(MwndSelectionState {
                choices,
                disp_item_count,
                cursor,
                cancel_enable,
                close_mwnd,
                pressed_index: None,
                result: crate::runtime::globals::TNM_GROUP_NOT_DECIDED,
            });
            ctx.globals.focused_stage_mwnd = Some((form_id, stage_idx, mwnd_idx));
            ctx.wait.wait_mwnd_selection((form_id, stage_idx, mwnd_idx));
            true
        }
        MwndOpKind::Ruby => {
            let s = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()));
            if let Some(text) = s {
                m.ruby_pending = Some(MwndRubyPendingState {
                    text: super::global::expand_name_flags(ctx, text),
                    start_pos: None,
                });
            } else {
                mwnd_finish_ruby(ctx, m);
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::Koe | MwndOpKind::KoePlayWait | MwndOpKind::KoePlayWaitKey => {
            let is_ex_koe = matches!(
                op,
                constants::MWND_EXKOE
                    | constants::MWND_EXKOE_PLAY_WAIT
                    | constants::MWND_EXKOE_PLAY_WAIT_KEY
            );
            if !is_ex_koe {
                ctx.request_read_flag_no_for_mwnd(form_id, stage_idx, mwnd_idx);
            }
            let koe_no = if is_ex_koe {
                named_i64(script_args, 0).or_else(|| positional_i64(script_args, 0))
            } else {
                positional_i64(script_args, 0)
            }
            .unwrap_or(0);
            let chara_no = if is_ex_koe {
                named_i64(script_args, 1).or_else(|| positional_i64(script_args, 1))
            } else {
                positional_i64(script_args, 1)
            }
            .unwrap_or(-1);
            crate::runtime::forms::global::remember_global_koe(ctx, koe_no, chara_no, is_ex_koe);
            if !is_ex_koe {
                m.koe = Some((koe_no, chara_no));
                m.koe_no_auto_mode_flag =
                    matches!(k, MwndOpKind::Koe) && named_i64(script_args, 0).unwrap_or(0) != 0;
            }
            let append_dir = ctx.globals.append_dir.clone();
            let jitan_rate = ctx.koe_jitan_rate(
                is_ex_koe.then(|| named_i64(script_args, 4).unwrap_or(0) != 0),
                false,
            );
            if let Err(err) = {
                let (koe, audio) = (&mut ctx.koe, &mut ctx.audio);
                koe.play_koe_no_with_rate(audio, koe_no, &append_dir, jitan_rate)
            } {
                eprintln!("[SG_AUDIO] mwnd.koe failed koe_no={koe_no}: {err:#}");
            }
            if !is_ex_koe {
                m.koe_play_flag = ctx.koe.is_playing_any();
                msgbk_add_koe(ctx, koe_no, chara_no);
            }
            let ex_wait = is_ex_koe && named_i64(script_args, 2).unwrap_or(0) != 0;
            let ex_key_skip = is_ex_koe && named_i64(script_args, 3).unwrap_or(0) != 0;
            let mut deferred_return = false;
            match k {
                MwndOpKind::KoePlayWait => {
                    ctx.wait
                        .wait_audio(crate::runtime::wait::AudioWait::KoeAny, false);
                }
                MwndOpKind::KoePlayWaitKey => {
                    let return_value = ret_form.unwrap_or(0) != 0;
                    ctx.wait.wait_audio_with_return(
                        crate::runtime::wait::AudioWait::KoeAny,
                        true,
                        return_value,
                    );
                    deferred_return = return_value;
                }
                _ if ex_wait => {
                    ctx.wait
                        .wait_audio(crate::runtime::wait::AudioWait::KoeAny, ex_key_skip);
                }
                _ => {}
            }
            if !deferred_return {
                push_ok(ctx, ret_form);
            }
            true
        }
        MwndOpKind::Layer => {
            if let Some(v) = script_args.first().and_then(Value::as_i64) {
                m.layer = v;
                push_ok(ctx, ret_form);
            } else {
                ctx.stack.push(Value::Int(m.layer));
            }
            true
        }
        MwndOpKind::World => {
            if let Some(v) = script_args.first().and_then(Value::as_i64) {
                m.world = v;
                push_ok(ctx, ret_form);
            } else {
                ctx.stack.push(Value::Int(m.world));
            }
            true
        }
        MwndOpKind::SetMojiSize => {
            m.moji_size = script_args
                .first()
                .and_then(Value::as_i64)
                .map(|v| v.max(1));
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetMojiColor => {
            m.moji_color = script_args.first().and_then(Value::as_i64);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetIndent => {
            mwnd_set_indent_state(m, None);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::ClearIndent => {
            mwnd_clear_indent_state(m);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::StartSlideMsg => {
            m.slide_msg = true;
            m.slide_time = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::EndSlideMsg => {
            m.slide_msg = false;
            m.slide_time = 0;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SlideMsg => {
            m.slide_msg = true;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitOpenAnimeType => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.open_anime_type = t.open_anime_type;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitOpenAnimeTime => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.open_anime_time = t.open_anime_time;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitCloseAnimeType => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.close_anime_type = t.close_anime_type;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitCloseAnimeTime => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.close_anime_time = t.close_anime_time;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetOpenAnimeType => {
            m.open_anime_type = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetOpenAnimeTime => {
            m.open_anime_time = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetCloseAnimeType => {
            m.close_anime_type = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetCloseAnimeTime => {
            m.close_anime_time = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetOpenAnimeType => {
            ctx.stack.push(Value::Int(m.open_anime_type));
            true
        }
        MwndOpKind::GetOpenAnimeTime => {
            ctx.stack.push(Value::Int(m.open_anime_time));
            true
        }
        MwndOpKind::GetCloseAnimeType => {
            ctx.stack.push(Value::Int(m.close_anime_type));
            true
        }
        MwndOpKind::GetCloseAnimeTime => {
            ctx.stack.push(Value::Int(m.close_anime_time));
            true
        }
        MwndOpKind::GetDefaultOpenAnimeType => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            ctx.stack.push(Value::Int(t.open_anime_type));
            true
        }
        MwndOpKind::GetDefaultOpenAnimeTime => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            ctx.stack.push(Value::Int(t.open_anime_time));
            true
        }
        MwndOpKind::GetDefaultCloseAnimeType => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            ctx.stack.push(Value::Int(t.close_anime_type));
            true
        }
        MwndOpKind::GetDefaultCloseAnimeTime => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            ctx.stack.push(Value::Int(t.close_anime_time));
            true
        }
        MwndOpKind::ClearName => {
            m.name_text.clear();
            m.name_glyphs.clear();
            m.name_appear = false;
            m.chara_color_mod = None;
            m.chara_moji_color = None;
            m.chara_shadow_color = None;
            m.chara_fuchi_color = None;
            ctx.ui.clear_name();
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetName => {
            ctx.stack.push(Value::Str(m.name_text.clone()));
            true
        }
        MwndOpKind::SetWaku => {
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitWakuFile => {
            let fallback = ctx.tables.mwnd_templates.get(mwnd_idx).map(|t| t.waku_no);
            let waku_no = m.msg_waku_no.or(fallback);
            if let Some(waku) = waku_no
                .and_then(|n| (n >= 0).then_some(n as usize))
                .and_then(|idx| ctx.tables.waku_templates.get(idx))
            {
                m.waku_file = waku.waku_file.clone();
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetWakuFile => {
            let s = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("");
            m.waku_file = s.to_string();
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetWakuFile => {
            ctx.stack.push(Value::Str(m.waku_file.clone()));
            true
        }
        MwndOpKind::InitFilterFile => {
            let fallback = ctx.tables.mwnd_templates.get(mwnd_idx).map(|t| t.waku_no);
            let waku_no = m.msg_waku_no.or(fallback);
            if let Some(waku) = waku_no
                .and_then(|n| (n >= 0).then_some(n as usize))
                .and_then(|idx| ctx.tables.waku_templates.get(idx))
            {
                m.filter_file = waku.filter_file.clone();
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetFilterFile => {
            let s = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("");
            m.filter_file = s.to_string();

            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetFilterFile => {
            ctx.stack.push(Value::Str(m.filter_file.clone()));
            true
        }
        MwndOpKind::ClearFace => {
            m.face_file.clear();
            m.face_no = 0;
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetFace => {
            let face_file = rhs
                .and_then(|v| v.as_str())
                .or_else(|| script_args.iter().find_map(|v| v.as_str()))
                .unwrap_or("")
                .to_string();
            let mut ints = script_args.iter().filter_map(Value::as_i64);
            let face_no = ints.next().unwrap_or(0);
            m.face_no = face_no;
            m.face_file = face_file.clone();
            if !face_file.is_empty() {
                m.aux_str_props.insert(op, face_file);
            }
            m.props.insert(op, face_no);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetRepPos => {
            if script_args.is_empty() {
                m.moji_rep_pos = (0, 0);
            } else {
                let x = script_args.first().and_then(Value::as_i64).unwrap_or(0);
                let y = script_args.get(1).and_then(Value::as_i64).unwrap_or(0);
                m.moji_rep_pos = (x, y);
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::MsgBtn => {
            if script_args.is_empty() {
                m.msgbtn = None;
            } else {
                let a = script_args.first().and_then(Value::as_i64).unwrap_or(0);
                let b = script_args.get(1).and_then(Value::as_i64).unwrap_or(0);
                let c = script_args.get(2).and_then(Value::as_i64).unwrap_or(0);
                let d = script_args.get(3).and_then(Value::as_i64).unwrap_or(0);
                m.msgbtn = Some((a, b, c, d));
            }
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitWindowPos => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.window_pos = Some(t.window_pos);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::InitWindowSize => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.window_size = Some(t.window_size);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetWindowPos => {
            let x = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(Value::as_i64).unwrap_or(0);
            m.window_pos = Some((x, y));
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetWindowSize => {
            let x = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(Value::as_i64).unwrap_or(0);
            m.window_size = Some((x, y));
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetWindowPosX => {
            ctx.stack
                .push(Value::Int(m.window_pos.map(|v| v.0).unwrap_or(0)));
            true
        }
        MwndOpKind::GetWindowPosY => {
            ctx.stack
                .push(Value::Int(m.window_pos.map(|v| v.1).unwrap_or(0)));
            true
        }
        MwndOpKind::GetWindowSizeX => {
            ctx.stack
                .push(Value::Int(m.window_size.map(|v| v.0).unwrap_or(0)));
            true
        }
        MwndOpKind::GetWindowSizeY => {
            ctx.stack
                .push(Value::Int(m.window_size.map(|v| v.1).unwrap_or(0)));
            true
        }
        MwndOpKind::InitWindowMojiCnt => {
            let t = ctx
                .tables
                .mwnd_templates
                .get(mwnd_idx)
                .cloned()
                .unwrap_or_default();
            m.window_moji_cnt = Some(t.moji_cnt);
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::SetWindowMojiCnt => {
            let x = script_args.first().and_then(Value::as_i64).unwrap_or(0);
            let y = script_args.get(1).and_then(Value::as_i64).unwrap_or(0);
            m.window_moji_cnt = Some((x, y));
            push_ok(ctx, ret_form);
            true
        }
        MwndOpKind::GetWindowMojiCntX => {
            ctx.stack
                .push(Value::Int(m.window_moji_cnt.map(|v| v.0).unwrap_or(0)));
            true
        }
        MwndOpKind::GetWindowMojiCntY => {
            ctx.stack
                .push(Value::Int(m.window_moji_cnt.map(|v| v.1).unwrap_or(0)));
            true
        }
        MwndOpKind::Unknown => false,
    }
}

fn dispatch_btnselitem_list_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    op: i32,
    script_args: &[Value],
    ret_form: Option<i64>,
) -> bool {
    let list = st.btnselitem_lists.entry(stage_idx).or_default();
    if op == crate::runtime::forms::codes::OBJECTLIST_GET_SIZE {
        ctx.stack.push(Value::Int(list.len() as i64));
        return true;
    }
    if op == crate::runtime::forms::codes::OBJECTLIST_RESIZE {
        let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
        if list.len() <= n {
            list.resize_with(n, BtnSelItemState::default);
        } else {
            list.truncate(n);
        }
        push_ok(ctx, ret_form);
        return true;
    }
    false
}

fn stage_element_prefix(ctx: &CommandContext, stage_idx: i64) -> Vec<i32> {
    vec![
        current_stage_form_id(ctx) as i32,
        ctx.ids.elm_array,
        stage_idx as i32,
    ]
}

fn mwnd_embedded_object_prefix(
    ctx: &CommandContext,
    stage_idx: i64,
    mwnd_idx: usize,
    selector_op: i32,
    child_idx: i64,
) -> Vec<i32> {
    let mut prefix = stage_element_prefix(ctx, stage_idx);
    prefix.push(crate::runtime::forms::codes::STAGE_ELM_MWND);
    prefix.push(ctx.ids.elm_array);
    prefix.push(mwnd_idx as i32);
    prefix.push(selector_op);
    prefix.push(ctx.ids.elm_array);
    prefix.push(child_idx.max(0) as i32);
    prefix
}

fn btnselitem_embedded_object_prefix(
    ctx: &CommandContext,
    stage_idx: i64,
    item_idx: usize,
    child_idx: i64,
) -> Vec<i32> {
    let mut prefix = stage_element_prefix(ctx, stage_idx);
    prefix.push(crate::runtime::forms::codes::STAGE_ELM_BTNSELITEM);
    prefix.push(ctx.ids.elm_array);
    prefix.push(item_idx as i32);
    prefix.push(crate::runtime::forms::codes::ELM_BTNSELITEM_OBJECT);
    prefix.push(ctx.ids.elm_array);
    prefix.push(child_idx.max(0) as i32);
    prefix
}

fn dispatch_btnselitem_item_op(
    ctx: &mut CommandContext,
    st: &mut StageFormState,
    stage_idx: i64,
    item_idx: usize,
    op: i32,
    tail: &[i32],
    script_args: &[Value],
    rhs: Option<&Value>,
    al_id: Option<i64>,
    ret_form: Option<i64>,
) -> bool {
    ensure_btnselitem(ctx, st, stage_idx, item_idx);
    let (mut child_list, mut strict) = {
        let list = st.btnselitem_lists.get_mut(&stage_idx).unwrap();
        let item = &mut list[item_idx];
        (std::mem::take(&mut item.object_list), item.strict)
    };
    let handled = if tail.is_empty() {
        push_ok(ctx, ret_form);
        true
    } else if tail.len() == 2
        && (tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
    {
        let child_idx = tail[1] as i64;
        let element_prefix = btnselitem_embedded_object_prefix(ctx, stage_idx, item_idx, child_idx);
        dispatch_embedded_object_item_ref(
            ctx,
            st,
            stage_idx,
            &mut child_list,
            strict,
            child_idx,
            ret_form,
            al_id,
            &format!("btnselitem_{}_{}_{}", stage_idx, item_idx, op),
            element_prefix,
        )
    } else if tail.len() == 1 {
        dispatch_embedded_object_list_op(
            ctx,
            stage_idx,
            &mut child_list,
            &mut strict,
            tail[0],
            script_args,
            ret_form,
        )
        .unwrap_or(false)
    } else {
        let (child_idx, child_op, child_tail) = if tail.len() >= 3
            && (tail[0] == -1 || tail[0] == ctx.ids.elm_array || tail[0] == super::codes::ELM_ARRAY)
        {
            (tail[1] as i64, tail[2], &tail[3..])
        } else if tail.len() >= 2 {
            (tail[0] as i64, tail[1], &tail[2..])
        } else {
            (0, 0, &tail[0..0])
        };
        if child_tail.is_empty() && tail.len() < 2 {
            false
        } else {
            let element_prefix =
                btnselitem_embedded_object_prefix(ctx, stage_idx, item_idx, child_idx);
            dispatch_embedded_object_item_op(
                ctx,
                st,
                stage_idx,
                &mut child_list,
                strict,
                child_idx,
                child_op,
                child_tail,
                script_args,
                ret_form,
                rhs,
                al_id,
                &format!("btnselitem_{}_{}_{}", stage_idx, item_idx, op),
                Some(element_prefix),
            )
        }
    };
    {
        let list = st.btnselitem_lists.get_mut(&stage_idx).unwrap();
        let item = &mut list[item_idx];
        item.object_list = child_list;
        item.strict = strict;
    }
    handled
}

pub fn dispatch(ctx: &mut CommandContext, args: &[Value]) -> Result<bool> {
    let Some((chain_pos, chain)) =
        crate::runtime::forms::prop_access::parse_current_element_chain(ctx, args)
    else {
        return Ok(false);
    };

    let (mut al_id, mut ret_form) = crate::runtime::forms::prop_access::current_vm_meta(ctx);

    let rhs: Option<&Value> = if al_id == Some(1) {
        if args.len() == 1 {
            args.first()
        } else if chain_pos == args.len() {
            args.last()
        } else if chain_pos >= 3 && args.get(1).and_then(as_i64).is_some() {
            args.get(2)
        } else {
            args.first()
        }
    } else {
        None
    };

    let Some(tgt) = parse_target(ctx, chain) else {
        if sg_debug_enabled_local() {
            sg_debug_stage!("parse_target miss chain={:?}", chain);
        }
        return Ok(false);
    };

    // The first element is the storage owner. EXCALL forwarding rewrites this
    // to STAGE^0x4000; using ctx.ids.form_global_stage here would silently
    // create Config/Save/Load objects in the gameplay stage.
    let form_id = stage_storage_form_id(ctx, chain[0]);

    // Command arguments are the original script arguments preceding the element chain.
    let script_args = crate::runtime::forms::prop_access::script_args(args, chain_pos);

    if sg_debug_enabled_local() {
        sg_debug_stage!(
            "chain={:?} target={:?} al_id={:?} ret_form={:?} chain_pos={} argc={} script_args={:?} rhs={:?}",
            chain,
            tgt,
            al_id,
            ret_form,
            chain_pos,
            script_args.len(),
            script_args,
            rhs,
        );
    }

    match tgt {
        StageTarget::StageCount => {
            // Stage count: expose 3 logical stages (BG/CHR/FX).
            ctx.stack.push(Value::Int(3));
            Ok(true)
        }
        StageTarget::StageOp { stage, op } => {
            with_stage_state(ctx, form_id, |ctx, st| match op as i32 {
                0 => {
                    let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
                    sg_debug_stage!("stage={} CREATE_OBJECT resize {}", stage, n);
                    resize_stage_object_list_like_cpp(ctx, st, stage, n);
                    ctx.stack.push(Value::Int(0));
                }
                1 => {
                    let n = script_args.first().and_then(as_i64).unwrap_or(0).max(0) as usize;
                    sg_debug_stage!("stage={} CREATE_MWND resize {}", stage, n);
                    let old_len = st.mwnd_lists.get(&stage).map(|v| v.len()).unwrap_or(0);
                    if n < old_len
                        && let Some(list) = st.mwnd_lists.get_mut(&stage)
                    {
                        for i in n..old_len {
                            clear_mwnd_embedded_objects_for_stage_wipe(ctx, &mut list[i], stage);
                        }
                    }
                    st.ensure_mwnd_list(stage, n);
                    for i in 0..n {
                        ensure_mwnd(ctx, st, stage, i);
                    }
                    ctx.stack.push(Value::Int(0));
                }
                _ => {
                    if let Some(rf) = ret_form {
                        if rf != 0 {
                            ctx.stack.push(default_for_ret_form(rf));
                        } else {
                            ctx.stack.push(Value::Int(0));
                        }
                    } else {
                        ctx.stack.push(Value::Int(0));
                    }
                }
            });
            Ok(true)
        }
        StageTarget::ChildListOp { stage, child, op } => {
            let stage_elm_object = ctx.ids.stage_elm_object;
            let stage_elm_world = ctx.ids.stage_elm_world;

            let handled = with_stage_state(ctx, form_id, |ctx, st| {
                let stage_object = if stage_elm_object != 0 {
                    stage_elm_object
                } else {
                    crate::runtime::forms::codes::STAGE_ELM_OBJECT
                };
                let stage_world = if stage_elm_world != 0 {
                    stage_elm_world
                } else {
                    crate::runtime::forms::codes::STAGE_ELM_WORLD
                };

                if child == stage_object {
                    dispatch_object_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else if child == crate::runtime::forms::codes::STAGE_ELM_MWND {
                    dispatch_mwnd_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else if child == crate::runtime::forms::codes::STAGE_ELM_OBJBTNGROUP {
                    dispatch_group_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else if child == crate::runtime::forms::codes::STAGE_ELM_BTNSELITEM {
                    dispatch_btnselitem_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else if child == crate::runtime::forms::codes::STAGE_ELM_EFFECT {
                    dispatch_stage_effect_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else if child == crate::runtime::forms::codes::STAGE_ELM_QUAKE {
                    false
                } else if child == stage_world {
                    dispatch_world_list_op(ctx, st, stage, op as i32, script_args, ret_form)
                } else {
                    false
                }
            });

            Ok(handled)
        }
        StageTarget::ChildItemOp {
            stage,
            child,
            idx,
            op,
            tail,
        } => {
            let stage_elm_object = ctx.ids.stage_elm_object;
            let stage_elm_world = ctx.ids.stage_elm_world;

            let handled = with_stage_state(ctx, form_id, |ctx, st| {
                let stage_object = if stage_elm_object != 0 {
                    stage_elm_object
                } else {
                    crate::runtime::forms::codes::STAGE_ELM_OBJECT
                };
                let stage_world = if stage_elm_world != 0 {
                    stage_elm_world
                } else {
                    crate::runtime::forms::codes::STAGE_ELM_WORLD
                };

                if child == stage_object {
                    let prev_chain = ctx.globals.current_object_chain.replace(vec![
                        form_id as i32,
                        ctx.ids.elm_array,
                        stage as i32,
                        stage_object,
                        ctx.ids.elm_array,
                        idx as i32,
                    ]);
                    let handled = dispatch_object_op(
                        ctx,
                        st,
                        stage,
                        idx,
                        op as i32,
                        &tail,
                        script_args,
                        ret_form,
                        rhs,
                        al_id,
                    );
                    // The chain being replaced is recycled (see `IntVecPool`).
                    if let Some(used) =
                        std::mem::replace(&mut ctx.globals.current_object_chain, prev_chain)
                    {
                        ctx.int_vec_pool.give(used);
                    }
                    handled
                } else if child == crate::runtime::forms::codes::STAGE_ELM_OBJBTNGROUP {
                    dispatch_group_item_op(
                        ctx,
                        st,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        script_args,
                        rhs,
                        al_id,
                        ret_form,
                    )
                } else if child == crate::runtime::forms::codes::STAGE_ELM_BTNSELITEM {
                    dispatch_btnselitem_item_op(
                        ctx,
                        st,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        &tail,
                        script_args,
                        rhs,
                        al_id,
                        ret_form,
                    )
                } else if child == crate::runtime::forms::codes::STAGE_ELM_MWND {
                    dispatch_mwnd_item_op(
                        ctx,
                        st,
                        form_id,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        &tail,
                        script_args,
                        rhs,
                        al_id,
                        ret_form,
                    )
                } else if child == crate::runtime::forms::codes::STAGE_ELM_EFFECT {
                    dispatch_stage_effect_item_op(
                        ctx,
                        st,
                        form_id,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        &tail,
                        script_args,
                        rhs,
                        al_id,
                        ret_form,
                    )
                } else if child == crate::runtime::forms::codes::STAGE_ELM_QUAKE {
                    dispatch_stage_quake_item_op(
                        ctx,
                        st,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        script_args,
                        ret_form,
                    )
                } else if child == stage_world {
                    dispatch_world_item_op(
                        ctx,
                        st,
                        stage,
                        idx.max(0) as usize,
                        op as i32,
                        &tail,
                        script_args,
                        rhs,
                        al_id,
                        ret_form,
                    )
                } else {
                    false
                }
            });

            Ok(handled)
        }
        StageTarget::ChildItemRef { stage, child, idx } => {
            let element_chain = chain.to_vec();
            if child == crate::runtime::forms::codes::STAGE_ELM_OBJECT && idx >= 0 {
                ctx.globals.current_stage_object = Some((stage, idx as usize));
                ctx.globals.current_object_chain = Some(element_chain.clone());
            }
            if al_id == Some(1) {
                ctx.stack.push(Value::Int(0));
            } else {
                ctx.stack.push(Value::Element(element_chain));
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod mwnd_reveal_tests {
    use super::*;

    fn glyph(reveal_index: usize, ruby: bool) -> MwndGlyphState {
        MwndGlyphState {
            reveal_index,
            ruby,
            ..MwndGlyphState::default()
        }
    }

    #[test]
    fn ruby_appears_with_the_body_glyph_it_annotates() {
        // C_elm_mwnd_msg::disp_one_moji() reveals the next body glyph and then
        // the ruby glyphs attached to it, so furigana must not pre-reveal.
        let mut glyphs = vec![glyph(1, false), glyph(1, true), glyph(2, false)];

        refresh_mwnd_glyph_appearance(&mut glyphs, 0);
        assert!(!glyphs[0].appeared);
        assert!(!glyphs[1].appeared, "ruby must not appear before the body");
        assert!(!glyphs[2].appeared);

        refresh_mwnd_glyph_appearance(&mut glyphs, 1);
        assert!(glyphs[0].appeared);
        assert!(glyphs[1].appeared, "ruby follows body #1");
        assert!(!glyphs[2].appeared);

        refresh_mwnd_glyph_appearance(&mut glyphs, 2);
        assert!(glyphs[2].appeared);
    }

    #[test]
    fn ruby_spanning_several_glyphs_appears_with_the_last_body_glyph() {
        // C_elm_mwnd_msg::end_ruby() appends the ruby glyphs after the body
        // run, so a ruby over body #1..#2 appears together with body #2.
        let mut glyphs = vec![glyph(1, false), glyph(2, false), glyph(2, true)];

        refresh_mwnd_glyph_appearance(&mut glyphs, 1);
        assert!(glyphs[0].appeared);
        assert!(!glyphs[1].appeared);
        assert!(!glyphs[2].appeared, "ruby must wait for the full run");

        refresh_mwnd_glyph_appearance(&mut glyphs, 2);
        assert!(glyphs[1].appeared);
        assert!(glyphs[2].appeared);
    }
}

#[cfg(test)]
mod mwnd_waku_button_switch_tests {
    use super::*;
    use crate::runtime::tables::{WakuButtonTemplate, WakuTemplate};

    #[test]
    fn set_waku_clears_buttons_omitted_by_new_template() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut waku_normal = WakuTemplate::default();
        waku_normal.buttons = vec![WakuButtonTemplate::default(); 18];
        waku_normal.buttons[0].file_name = "_mw_save_btn".to_string();
        waku_normal.buttons[0].pos = (625, 64);
        waku_normal.buttons[13].file_name = "_mw_lock_type1_btn".to_string();
        waku_normal.buttons[13].pos = (1424, 63);
        waku_normal.buttons[14].file_name = "_mw_close_btn".to_string();
        waku_normal.buttons[14].pos = (1767, 209);

        // Tablet-mode WAKU omits buttons 0..13 and 17, keeping only 14..16.
        let mut waku_tablet = WakuTemplate::default();
        waku_tablet.buttons = vec![WakuButtonTemplate::default(); 18];
        waku_tablet.buttons[14].file_name = "_mw_tablet_close_btn".to_string();
        waku_tablet.buttons[14].pos = (1820, 130);

        ctx.tables.waku_templates = vec![
            waku_normal,
            WakuTemplate::default(),
            WakuTemplate::default(),
            waku_tablet,
        ];

        let mut st = StageFormState::default();
        ensure_mwnd(&mut ctx, &mut st, 1, 0);

        apply_mwnd_waku_from_gameexe(&mut ctx, &mut st, 1, 0, Some(0));
        {
            let m = &st.mwnd_lists[&1][0];
            assert!(m.button_list[0].used);
            assert!(m.button_list[0].button.enabled);
            assert!(m.button_list[13].used);
            assert!(m.button_list[14].used);
        }

        // Switching to WAKU 3 must clear buttons 0 and 13 instead of leaving
        // stale controls from WAKU 0 stacked at (0, 0).
        apply_mwnd_waku_from_gameexe(&mut ctx, &mut st, 1, 0, Some(3));
        {
            let m = &st.mwnd_lists[&1][0];
            assert!(!m.button_list[0].used);
            assert!(!m.button_list[0].button.enabled);
            assert_eq!(m.button_list[0].object_type, 0);
            assert!(!m.button_list[13].used);
            assert!(!m.button_list[13].button.enabled);
            assert!(m.button_list[14].used);
            assert!(m.button_list[14].button.enabled);
            assert_eq!(m.waku_button_layout[14], (0, 1820, 130));
        }
    }

    #[test]
    fn loaded_waku_preserves_embedded_objects_until_explicit_set_waku() {
        let mut ctx = CommandContext::new(std::env::temp_dir());
        let mut template = crate::runtime::tables::MwndTemplate::default();
        template.waku_no = 0;
        template.moji_color = 7;
        ctx.tables.mwnd_templates = vec![template];
        let mut waku = WakuTemplate::default();
        waku.face_pos = vec![(20, 20)];
        waku.buttons = vec![WakuButtonTemplate {
            file_name: "_mw_save_btn".into(),
            pos: (625, 64),
            ..Default::default()
        }];
        ctx.tables.waku_templates = vec![WakuTemplate::default(), waku];

        let mut m = MwndState::default();
        m.msg_waku_no = Some(1);
        m.waku_file = "custom".into();
        m.key_icon_mode = 2;
        m.moji_color = Some(9);
        m.object_list.resize_with(2, ObjectState::default);
        m.object_list[1].base.layer = 1000;
        m.object_list[1]
            .runtime
            .child_objects
            .push(ObjectState::default());
        m.face_list.push(ObjectState {
            used: true,
            file_name: Some("face_00".into()),
            ..Default::default()
        });
        let mut st = StageFormState::default();
        st.mwnd_lists.insert(1, vec![m]);

        restore_stage_form_backends_after_load(&mut ctx, &mut st);
        assert!(st.mwnd_lists[&1][0].initialized_from_gameexe);
        ensure_mwnd(&mut ctx, &mut st, 1, 0);
        let m = &st.mwnd_lists[&1][0];
        assert_eq!(m.msg_waku_no, Some(1));
        assert_eq!(m.waku_file, "custom");
        assert_eq!(m.key_icon_mode, 2);
        assert_eq!(m.default_moji_color, 7);
        assert_eq!(m.moji_color, Some(9));
        assert_eq!(m.waku_button_layout, [(0, 625, 64)]);
        assert!(m.button_list[0].button.enabled);
        assert_ne!(
            m.button_list[0].nested_runtime_slot,
            m.face_list[0].nested_runtime_slot
        );
        assert_eq!(m.object_list[1].base.layer, 1000);
        assert_eq!(m.object_list[1].runtime.child_objects.len(), 1);
        assert_eq!(m.face_list[0].file_name.as_deref(), Some("face_00"));

        apply_mwnd_waku_from_gameexe(&mut ctx, &mut st, 1, 0, Some(0));
        let m = &st.mwnd_lists[&1][0];
        assert!(m.object_list[1].runtime.child_objects.is_empty());
        assert!(!m.face_list[0].used);
        assert!(!m.button_list[0].used);
    }
}
