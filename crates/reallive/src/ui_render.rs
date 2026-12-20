//! Draws the engine's own dialogs and the backlog over the game screen.

use crate::nls::cell_width;
use crate::surface::{Rect, Surface};
use crate::system::System;

const TEXT: [u8; 3] = [240, 240, 240];
const DIM: [u8; 3] = [120, 120, 120];
const HIGHLIGHT: [u8; 3] = [255, 220, 120];

fn darken(frame: &mut Surface, rect: Rect, amount: u32) {
    let rect = rect.intersect(&frame.rect());
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            let at = ((y * frame.width + x) * 4) as usize;
            for c in 0..3 {
                frame.rgba[at + c] = (u32::from(frame.rgba[at + c]) * (255 - amount) / 255) as u8;
            }
        }
    }
}

fn text(
    sys: &mut System,
    frame: &mut Surface,
    s: &str,
    x: i32,
    y: i32,
    size: i32,
    colour: [u8; 3],
) -> i32 {
    label_text(sys, frame, s, (x, y), size, colour, 255)
}

fn label_text(
    sys: &mut System,
    frame: &mut Surface,
    s: &str,
    (x, y): (i32, i32),
    size: i32,
    colour: [u8; 3],
    opacity: u32,
) -> i32 {
    let ascent = sys.gfx.fonts.ascent(size as u32).round() as i32;
    let mut pen = x;
    for c in s.chars() {
        if let Some(glyph) = sys.gfx.fonts.glyph(c, size as u32, false) {
            for gy in 0..glyph.height {
                for gx in 0..glyph.width {
                    let a = u32::from(glyph.coverage[gy * glyph.width + gx]) * opacity / 255;
                    let tx = pen + glyph.left + gx as i32;
                    let ty = y + ascent + glyph.top + gy as i32;
                    if a == 0 || tx < 0 || ty < 0 || tx >= frame.width || ty >= frame.height {
                        continue;
                    }
                    let at = ((ty * frame.width + tx) * 4) as usize;
                    for ch in 0..3 {
                        let d = u32::from(frame.rgba[at + ch]);
                        frame.rgba[at + ch] =
                            ((d * (255 - a) + u32::from(colour[ch]) * a) / 255) as u8;
                    }
                }
            }
        }
        pen += cell_width(c) as i32 * size / 2;
    }
    pen - x
}

fn draw_backlog(sys: &mut System, frame: &mut Surface, page: usize) {
    let (w, h) = (frame.width, frame.height);
    darken(frame, frame.rect(), 170);
    let size = (h / 24).clamp(14, 32);
    let Some(entry) = sys.text.backlog.get(page).cloned() else {
        return;
    };
    let mut y = size * 2;
    let margin = w / 12;
    if !entry.name.is_empty() {
        text(
            sys,
            frame,
            &format!("【{}】", entry.name),
            margin,
            y,
            size,
            HIGHLIGHT,
        );
        y += size * 3 / 2;
    }
    for line in &entry.lines {
        text(sys, frame, line, margin, y, size, TEXT);
        y += size * 3 / 2;
    }
    let footer = format!("{} / {}", page + 1, sys.text.backlog.len());
    text(
        sys,
        frame,
        &footer,
        w - margin - size * 4,
        h - size * 2,
        size * 3 / 4,
        DIM,
    );
}

/// Draws the active dialog (if any) and records its hit rectangles.
pub fn draw_overlay(sys: &mut System, frame: &mut Surface) {
    draw_indicators(sys, frame);
    // Clip each edit control independently, including glyph bearings.
    let fields = std::mem::take(&mut sys.ui.inputs);
    for (&id, field) in &fields {
        let (x, y, w, h) = field.rect;
        let bounds = Rect::new(x, y, w, h).intersect(&frame.rect());
        if bounds.is_empty() {
            continue;
        }
        let colour = field.foreground.map(|v| v.clamp(0, 255) as u8);
        let [r, g, b] = field.background.map(|v| v.clamp(0, 255) as u8);
        let mut box_image = Surface::new(bounds.w, bounds.h);
        box_image.fill(box_image.rect(), [r, g, b, 255], 255);
        let size = field.font_size.clamp(1, 256);
        let caret = sys.ui.input_caret(id).and_then(|at| field.text.get(..at));
        let width = |s: &str| {
            s.chars()
                .map(|c| cell_width(c) as i32 * size / 2)
                .sum::<i32>()
        };
        let advance = caret.map_or(0, width);
        let left = x - bounds.x + 2 - (advance - bounds.w + 5).max(0);
        let top = y - bounds.y + (h - size) / 2;
        text(sys, &mut box_image, &field.text, left, top, size, colour);
        if caret.is_some() {
            box_image.outline(box_image.rect(), [255, 220, 120, 255], 255);
            box_image.fill(
                Rect::new(left + advance, top, 1, size),
                [colour[0], colour[1], colour[2], 255],
                255,
            );
        }
        frame.blit(
            &box_image,
            box_image.rect(),
            bounds.x,
            bounds.y,
            255,
            crate::surface::Blend::Copy,
            None,
        );
    }
    sys.ui.inputs = fields;
    if let Some(page) = sys.text.backlog_view {
        draw_backlog(sys, frame, page);
    }
    let Some(mut overlay) = sys.ui.overlay.take() else {
        return;
    };
    let (w, h) = (frame.width, frame.height);
    let size = (h / 26).clamp(12, 28);
    let row_h = size * 3 / 2;
    let visible = overlay.rows.len().min(10);
    let box_w = (w * 3 / 4).max(200).min(w);
    let box_h = row_h * (visible as i32 + 2) + size;
    let bx = (w - box_w) / 2;
    let by = ((h - box_h) / 2).max(0);
    darken(frame, Rect::new(bx, by, box_w, box_h), 190);
    let title = overlay.title.clone();
    text(
        sys,
        frame,
        &title,
        bx + size,
        by + size / 2,
        size,
        HIGHLIGHT,
    );
    overlay.hit_rects.clear();
    let first = overlay
        .scroll
        .min(overlay.rows.len().saturating_sub(visible));
    for (slot, index) in (first..first + visible).enumerate() {
        let row = overlay.rows[index].clone();
        let y = by + row_h * (slot as i32 + 1) + size / 2;
        let rect = Rect::new(bx + size / 2, y - size / 4, box_w - size, row_h);
        if index == overlay.selected {
            darken(frame, rect, 120);
        }
        let colour = if !row.enabled {
            DIM
        } else if index == overlay.selected {
            HIGHLIGHT
        } else {
            TEXT
        };
        let mut label = row.text;
        if index == overlay.selected {
            if let Some(editing) = &overlay.editing {
                if !label.ends_with(editing.as_str()) {
                    label.push_str(editing);
                }
                label.push('_');
            }
        }
        text(sys, frame, &label, bx + size, y, size, colour);
        overlay
            .hit_rects
            .push((index, rect.x, rect.y, rect.w, rect.h));
    }
    sys.ui.overlay = Some(overlay);
}

// 48BF30 tests the stationary activation band, then moves the visible
// and clickable bar together. Keep progress normalized across pattern changes.
#[derive(Debug, Default)]
pub(crate) struct ButtonSlide {
    hidden: f64,
    offset: (i32, i32),
    fade: u8,
}

pub(crate) fn advance_buttons(sys: &mut System, elapsed_ms: u64) {
    use crate::modules::msg::SYSBTN;
    if sys.remembered.get(&SYSBTN) != Some(&1) {
        sys.ui.button_slide = ButtonSlide::default();
        return;
    }
    let enabled = sys.settings.hide_system_buttons
        && matches!(sys.system_button_hide_mode(), 1 | 2)
        && sys.remembered.get(&2404) != Some(&0);
    let previous = &sys.ui.button_slide;
    if !enabled && previous.hidden == 0.0 {
        return;
    }
    let owner = sys.remembered.get(&(SYSBTN + 3)) == Some(&1);
    let id = sys
        .remembered
        .get(&(SYSBTN + 1 + u16::from(owner)))
        .copied()
        .unwrap_or(0);
    let params = sys.gameexe.ints(&format!("SYSBTN.{id:03}.HIDE_PARAM"));
    let (time, x, y, alpha) = match params.as_slice() {
        [time, x, y, alpha, ..] => (*time, *x, *y, (*alpha).clamp(0, 255)),
        _ => (0, 0, 0, 0),
    };
    let (mx, my) = sys.input.mouse;
    let hide = enabled
        && !button_layout(sys)
            .iter()
            .any(|(_, r, _)| r.contains(mx, my));
    let hidden = if time <= 0 || sys.should_fast_forward() {
        f64::from(u8::from(hide))
    } else {
        let step = elapsed_ms as f64 / f64::from(time);
        (previous.hidden + if hide { step } else { -step }).clamp(0.0, 1.0)
    };
    let scale = |n: i32| (f64::from(n) * hidden).round() as i32;
    let offset = (
        scale(x).clamp(-sys.gfx.width, sys.gfx.width),
        scale(y).clamp(-sys.gfx.height, sys.gfx.height),
    );
    let fade = scale(255 - alpha) as u8;
    if previous.offset != offset || previous.fade != fade {
        sys.gfx.refresh_requested = true;
    }
    sys.ui.button_slide = ButtonSlide {
        hidden,
        offset,
        fade,
    };
}

pub(crate) fn system_buttons(sys: &System) -> Vec<(i32, Rect, &'static str)> {
    let slide = &sys.ui.button_slide;
    if slide.fade == 255 {
        return vec![];
    }
    let mut buttons = button_layout(sys);
    for (_, rect, _) in &mut buttons {
        rect.x += slide.offset.0;
        rect.y += slide.offset.1;
    }
    buttons
}

fn button_layout(sys: &System) -> Vec<(i32, Rect, &'static str)> {
    use crate::modules::{msg::SYSBTN, sys_max::CCOM_SWITCHES};
    use crate::settings::syscom::*;
    if sys.remembered.get(&SYSBTN) != Some(&1)
        || !sys.syscom.menu_enabled
        || sys.remembered.get(&(CCOM_SWITCHES + 1)) == Some(&0)
        || sys.gfx.interface_hidden
    {
        return vec![];
    }
    let h = (sys.gfx.height / 16).clamp(20, 42);
    let mut x = sys.gfx.width;
    let mut buttons = Vec::new();
    for (index, label) in [
        (VOLUME_SETTINGS, "VOL"),
        (AUTO_MODE, "AUTO"),
        (SET_SKIP_MODE, "SKIP"),
        (LOAD, "LOAD"),
        (SAVE, "SAVE"),
    ] {
        if sys.syscom.state(index) == 0 {
            continue;
        }
        let w = (sys.gfx.width / 5).min(h * 2);
        x -= w;
        buttons.push((index, Rect::new(x, sys.gfx.height - h, w, h), label));
    }
    buttons
}

fn draw_indicators(sys: &mut System, frame: &mut Surface) {
    use crate::modules::sys_max::CCOM_SWITCHES;
    if sys.gfx.interface_hidden {
        return;
    }
    for (index, r, label) in system_buttons(sys) {
        let hover = r.contains(sys.input.mouse.0, sys.input.mouse.1);
        let opacity = 255 - u32::from(sys.ui.button_slide.fade);
        darken(frame, r, (if hover { 210 } else { 155 }) * opacity / 255);
        let colour = if sys.syscom.state(index) != 1
            || (index == crate::settings::syscom::SET_SKIP_MODE && !sys.can_read_jump())
        {
            DIM
        } else if hover {
            HIGHLIGHT
        } else {
            TEXT
        };
        label_text(
            sys,
            frame,
            label,
            (r.x + r.w / 6, r.y + r.h / 4),
            r.h / 2,
            colour,
            opacity,
        );
    }
    if sys.remembered.get(&(CCOM_SWITCHES + 2)) == Some(&0) {
        return;
    }
    for (key, display, active, label) in [
        (372, 377, sys.syscom.skip_mode, "SKIP"),
        (370, 375, sys.settings.auto_mode, "AUTO"),
    ] {
        if active
            && sys.remembered.get(&key) != Some(&0)
            && sys.remembered.get(&display) != Some(&0)
            && (sys.remembered.contains_key(&key)
                || sys.remembered.contains_key(&display)
                || sys.remembered.get(&(CCOM_SWITCHES + 2)) == Some(&1))
        {
            let h = (frame.height / 16).clamp(20, 42);
            darken(frame, Rect::new(frame.width - 2 * h, 0, 2 * h, h), 180);
            text(
                sys,
                frame,
                label,
                frame.width - 2 * h + h / 4,
                h / 4,
                h / 2,
                HIGHLIGHT,
            );
            break;
        }
    }
}
