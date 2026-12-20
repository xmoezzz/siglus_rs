//! In-engine replacements for the interpreter's own dialogs: the system
//! command menu, save/load slot lists, name entry and text input boxes.
//!
//! Each dialog is a long operation that updates [`Ui::overlay`] every
//! frame; the renderer draws the overlay on top of the game screen and
//! stores the hit rectangles it used so the dialog can resolve clicks.

pub mod settings_dialog;

use std::collections::BTreeMap;

use anyhow::Result;

use crate::input::{Button, InputEvent, Key};
use crate::machine::{LongOp, Machine};
use crate::modules::menu::SlotMenuKind;

/// Something the engine should open at the next opportunity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    SyscomMenu,
    Command(i32),
    /// A settings dialog for a system command (message speed, volume, ...).
    SettingsDialog(i32),
    /// `shell`: a file of the game (its manual) for the host to open.
    OpenFile(std::path::PathBuf),
}

/// A text box created with `CreateInput`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputBox {
    pub rect: (i32, i32, i32, i32),
    pub font_size: i32,
    pub background: [i32; 3],
    pub foreground: [i32; 3],
    pub text: String,
}

/// One row of a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub enabled: bool,
}

/// What the renderer should draw for the active dialog.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overlay {
    pub title: String,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// First visible row (for scrolling lists).
    pub scroll: usize,
    /// Rows the renderer laid out: `(row index, x, y, w, h)`.
    pub hit_rects: Vec<(usize, i32, i32, i32, i32)>,
    /// Text being edited, with a caret.
    pub editing: Option<String>,
}

#[derive(Debug, Default)]
pub struct Ui {
    pub(crate) area: crate::cursor_area::Area,
    pub(crate) button_slide: crate::ui_render::ButtonSlide,
    pub requests: Vec<Request>,
    pub overlay: Option<Overlay>,
    pub inputs: BTreeMap<i32, InputBox>,
    pub focused_input: Option<i32>,
    // ENTER, ESCAPE, FOCUS_IN, FOCUS_OUT are polled independently.
    edit_events: [Option<i32>; 4],
    caret: usize,
    captured_click: bool,
    captured_right: bool,
    last_hover: Option<(i32, i32)>,
}

impl Ui {
    pub fn request(&mut self, request: Request) {
        if !self.requests.contains(&request) {
            self.requests.push(request);
        }
    }

    /// Dialog presses must not turn into gameplay releases on the next frame.
    pub(crate) fn modal_event(&mut self, event: &InputEvent, modal: bool) -> bool {
        let (button, pressed) = match event {
            InputEvent::Press(b) => (b, true),
            InputEvent::Release(b) => (b, false),
            _ => return false,
        };
        let held = match button {
            Button::Left => &mut self.captured_click,
            Button::Right => &mut self.captured_right,
            _ => return false,
        };
        if pressed {
            *held = modal;
            false
        } else {
            std::mem::take(held)
        }
    }

    pub(crate) fn capture_click(&mut self) {
        self.captured_click = true;
    }

    pub fn focus_input(&mut self, requested: Option<i32>) {
        let next = requested.filter(|i| self.inputs.contains_key(i));
        if self.focused_input == next {
            return;
        }
        if let Some(old) = self.focused_input {
            self.edit_events[3] = Some(old);
        }
        if next.is_some() {
            self.edit_events[2] = next;
        }
        self.focused_input = next;
        self.caret = next.map_or(0, |i| self.inputs[&i].text.len());
    }

    pub(crate) fn input_caret(&self, index: i32) -> Option<usize> {
        (self.focused_input == Some(index)).then_some(self.caret)
    }

    pub(crate) fn set_input(&mut self, index: i32, text: String) {
        if let Some(field) = self.inputs.get_mut(&index) {
            if self.focused_input == Some(index) {
                self.caret = text.len();
            }
            field.text = text;
        }
    }

    pub(crate) fn edit_event(&self, opcode: u16) -> i32 {
        self.edit_events[usize::from(opcode - 1712)].unwrap_or(-1)
    }

    pub(crate) fn clear_edit_events(&mut self) {
        self.edit_events = [None; 4];
    }

    /// Intercept editing keys before the engine maps Enter/Escape to clicks.
    pub(crate) fn edit(&mut self, event: &InputEvent, mouse: (i32, i32), shift: bool) -> bool {
        if self.overlay.is_some() || self.inputs.is_empty() {
            return false;
        }
        if matches!(event, InputEvent::Press(Button::Left)) {
            let hit = self.inputs.iter().rev().find_map(|(&id, field)| {
                let (x, y, w, h) = field.rect;
                (mouse.0 >= x
                    && mouse.1 >= y
                    && mouse.0 < x.saturating_add(w)
                    && mouse.1 < y.saturating_add(h))
                .then_some(id)
            });
            self.focus_input(hit);
            self.captured_click = hit.is_some();
            return self.captured_click;
        }
        let Some(index) = self.focused_input else {
            return false;
        };
        if matches!(event, InputEvent::KeyDown(Key::Tab)) {
            let mut ids = self.inputs.keys().copied();
            let next = if shift {
                ids.rfind(|&i| i < index)
                    .or_else(|| self.inputs.keys().next_back().copied())
            } else {
                ids.find(|&i| i > index)
                    .or_else(|| self.inputs.keys().next().copied())
            };
            self.focus_input(next);
            return true;
        }
        let Some(field) = self.inputs.get_mut(&index) else {
            return false;
        };
        let text = &mut field.text;
        if !text.is_char_boundary(self.caret) {
            self.caret = text.len();
        }
        match event {
            InputEvent::Text(s) => {
                let clean: String = s.chars().filter(|c| !c.is_control()).collect();
                text.insert_str(self.caret, &clean);
                self.caret += clean.len();
            }
            InputEvent::KeyDown(Key::Backspace | Key::Left) => {
                if let Some((at, _)) = text[..self.caret].char_indices().next_back() {
                    if matches!(event, InputEvent::KeyDown(Key::Backspace)) {
                        text.remove(at);
                    }
                    self.caret = at;
                }
            }
            InputEvent::KeyDown(Key::Right) => {
                self.caret += text[self.caret..].chars().next().map_or(0, char::len_utf8);
            }
            InputEvent::KeyDown(Key::Home) => self.caret = 0,
            InputEvent::KeyDown(Key::End) => self.caret = text.len(),
            InputEvent::KeyDown(Key::Enter) => self.edit_events[0] = Some(index),
            InputEvent::KeyDown(Key::Escape) => self.edit_events[1] = Some(index),
            InputEvent::KeyDown(Key::Space | Key::Char(_)) => {}
            _ => return false,
        }
        true
    }

    pub fn create_input(&mut self, index: i32, values: &[i32]) {
        if self.focused_input == Some(index) {
            self.focus_input(None);
        }
        let get = |i: usize| values.get(i).copied().unwrap_or(0);
        self.inputs.insert(
            index,
            InputBox {
                rect: (get(0), get(1), get(2), get(3)),
                font_size: get(4),
                background: [get(5), get(6), get(7)],
                foreground: [get(8), get(9), get(10)],
                text: String::new(),
            },
        );
    }
}

/// Keyboard/mouse navigation shared by the list dialogs. Returns
/// `Some(Some(row))` when a row was chosen, `Some(None)` when cancelled.
fn navigate(machine: &mut Machine, overlay: &mut Overlay) -> Option<Option<usize>> {
    let count = overlay.rows.len();
    if count == 0 {
        return Some(None);
    }
    let (mx, my) = machine.sys.input.mouse;
    if machine.sys.ui.last_hover.replace((mx, my)) != Some((mx, my))
        && let Some(&(row, ..)) = overlay
            .hit_rects
            .iter()
            .find(|(_, x, y, w, h)| mx >= *x && my >= *y && mx < x + w && my < y + h)
    {
        overlay.selected = row;
    }
    let events = std::mem::take(&mut machine.sys.input.events);
    let mut result = None;
    for event in events {
        match event {
            InputEvent::KeyDown(Key::Up) | InputEvent::Press(Button::WheelUp) => {
                overlay.selected = (overlay.selected + count - 1) % count;
            }
            InputEvent::KeyDown(Key::Down) | InputEvent::Press(Button::WheelDown) => {
                overlay.selected = (overlay.selected + 1) % count;
            }
            InputEvent::KeyDown(Key::PageUp) => {
                overlay.selected = overlay.selected.saturating_sub(10)
            }
            InputEvent::KeyDown(Key::PageDown) => {
                overlay.selected = (overlay.selected + 10).min(count - 1);
            }
            InputEvent::KeyDown(Key::Enter | Key::Space) | InputEvent::Press(Button::Left) => {
                let hit = matches!(event, InputEvent::Press(Button::Left))
                    .then(|| {
                        overlay
                            .hit_rects
                            .iter()
                            .find(|(_, x, y, w, h)| {
                                mx >= *x && my >= *y && mx < x + w && my < y + h
                            })
                            .map(|entry| entry.0)
                    })
                    .flatten();
                let chosen = hit.unwrap_or(overlay.selected);
                if matches!(event, InputEvent::Press(Button::Left)) && hit.is_none() {
                    continue;
                }
                if overlay.rows.get(chosen).is_some_and(|row| row.enabled) {
                    overlay.selected = chosen;
                    result = Some(Some(chosen));
                    break;
                }
            }
            InputEvent::KeyDown(Key::Escape) | InputEvent::Press(Button::Right) => {
                result = Some(None);
                break;
            }
            _ => {}
        }
    }
    // Keep the selection visible in a ten-row window.
    if overlay.selected < overlay.scroll {
        overlay.scroll = overlay.selected;
    } else if overlay.selected >= overlay.scroll + 10 {
        overlay.scroll = overlay.selected + 1 - 10;
    }
    result
}

/// Number of save slots offered by the built-in menus.
pub fn slot_count(machine: &Machine) -> i32 {
    machine
        .gameexe
        .int("SAVE_CNT")
        .or_else(|| machine.gameexe.int("SAVEFILE_CNT"))
        .unwrap_or(100)
        .clamp(1, 1000)
}

/// Save/load slot list.
/// The quick-save slot: the one after the numbered slots.
pub fn quick_slot(machine: &Machine) -> i32 {
    slot_count(machine)
}

#[derive(Debug)]
pub struct SlotMenu {
    kind: SlotMenuKind,
    overlay: Overlay,
}

impl SlotMenu {
    pub fn new(machine: &Machine, kind: SlotMenuKind) -> Self {
        let saving = matches!(kind, SlotMenuKind::Save | SlotMenuKind::ChooseSave);
        let rows = (0..slot_count(machine))
            .map(|slot| {
                let (header, disabled) = crate::save::slot_listing(machine, slot);
                match header {
                    Some(header) => Row {
                        text: format!(
                            "{:03}  {:04}/{:02}/{:02} {:02}:{:02}  {}",
                            slot + 1,
                            header.date[0],
                            header.date[1],
                            header.date[2],
                            header.date[4],
                            header.date[5],
                            header.title
                        ),
                        enabled: !disabled,
                    },
                    None => Row {
                        text: format!("{:03}  ----", slot + 1),
                        enabled: saving && !disabled,
                    },
                }
            })
            .collect();
        let latest = machine.latest_save.max(0) as usize;
        Self {
            kind,
            overlay: Overlay {
                title: if saving {
                    "セーブ".into()
                } else {
                    "ロード".into()
                },
                rows,
                selected: latest,
                ..Overlay::default()
            },
        }
    }
}

impl LongOp for SlotMenu {
    fn step(&mut self, machine: &mut Machine) -> Result<bool> {
        if let Some(overlay) = &machine.sys.ui.overlay {
            self.overlay.hit_rects.clone_from(&overlay.hit_rects);
        }
        let choice = navigate(machine, &mut self.overlay);
        let Some(choice) = choice else {
            machine.sys.ui.overlay = Some(self.overlay.clone());
            return Ok(false);
        };
        machine.sys.ui.overlay = None;
        let slot = choice.map_or(-1, |row| row as i32);
        machine.store = slot;
        if slot >= 0 {
            match self.kind {
                SlotMenuKind::Save => crate::save::save_slot(machine, slot)?,
                SlotMenuKind::Load => crate::save::load_slot(machine, slot)?,
                _ => {}
            }
        }
        Ok(true)
    }

    fn modal(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "slot menu"
    }
}

/// `nwSingle`/`nwMulti`: edits one or more name variables.
#[derive(Debug)]
pub struct NameEntry {
    local: bool,
    fields: Vec<(i32, String)>,
    values: Vec<String>,
    current: usize,
}

impl NameEntry {
    pub fn new(machine: &Machine, local: bool, fields: Vec<(i32, String)>) -> Self {
        let values = fields
            .iter()
            .map(|(index, _)| {
                machine
                    .memory
                    .name(local, (*index).max(0) as usize)
                    .to_owned()
            })
            .collect();
        Self {
            local,
            fields,
            values,
            current: 0,
        }
    }

    fn max_len(machine: &Machine) -> usize {
        machine.gameexe.int("NAME_MAXLEN").unwrap_or(6).clamp(6, 10) as usize
    }
}

impl LongOp for NameEntry {
    fn step(&mut self, machine: &mut Machine) -> Result<bool> {
        if self.fields.is_empty() {
            return Ok(true);
        }
        let max = Self::max_len(machine);
        let events = std::mem::take(&mut machine.sys.input.events);
        let mut done = false;
        for event in events {
            let value = &mut self.values[self.current];
            match event {
                InputEvent::Text(text) => {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        if value.chars().count() < max {
                            value.push(c);
                        }
                    }
                }
                InputEvent::KeyDown(Key::Backspace) => {
                    value.pop();
                }
                InputEvent::KeyDown(Key::Up) => {
                    self.current = self.current.saturating_sub(1);
                }
                InputEvent::KeyDown(Key::Down | Key::Tab) => {
                    self.current = (self.current + 1).min(self.fields.len() - 1);
                }
                InputEvent::KeyDown(Key::Enter) => {
                    if self.current + 1 < self.fields.len() {
                        self.current += 1;
                    } else if self.values.iter().all(|value| !value.trim().is_empty()) {
                        done = true;
                    }
                }
                _ => {}
            }
        }
        if done {
            for ((index, _), value) in self.fields.iter().zip(&self.values) {
                machine.memory.set_name(
                    self.local,
                    (*index).max(0) as usize,
                    value.trim().to_owned(),
                );
            }
            machine.sys.ui.overlay = None;
            return Ok(true);
        }
        machine.sys.ui.overlay = Some(Overlay {
            title: "名前の入力".into(),
            rows: self
                .fields
                .iter()
                .zip(&self.values)
                .map(|((_, label), value)| Row {
                    text: format!("{label}  {value}"),
                    enabled: true,
                })
                .collect(),
            selected: self.current,
            editing: Some(self.values[self.current].clone()),
            ..Overlay::default()
        });
        Ok(false)
    }

    fn modal(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "name entry"
    }
}

/// The built-in system command menu (right click without `#CANCELCALL`).
#[derive(Debug)]
pub struct SyscomMenu {
    commands: Vec<i32>,
    overlay: Overlay,
}

impl SyscomMenu {
    pub fn new(machine: &Machine) -> Self {
        use crate::settings::syscom;
        let order = [
            syscom::SAVE,
            syscom::LOAD,
            syscom::RETURN_TO_PREVIOUS_SELECTION,
            syscom::SET_SKIP_MODE,
            syscom::AUTO_MODE,
            syscom::READ_JUMP_CONTINUE,
            syscom::SHOW_BACKGROUND,
            syscom::MESSAGE_SPEED,
            syscom::VOLUME_SETTINGS,
            syscom::DISPLAY_MODE,
            syscom::AUTO_MODE_SETTINGS,
            syscom::VOICE_SETTINGS,
            syscom::WINDOW_ATTRIBUTES,
            syscom::MISCELLANEOUS_SETTINGS,
            syscom::USE_KOE,
            syscom::FONT_SELECTION,
            syscom::WINDOW_DECORATION_STYLE,
            syscom::BGM_SETTINGS,
            syscom::BGM_FADE,
            syscom::SHOW_OBJECT_1,
            syscom::SHOW_OBJECT_2,
            syscom::SHOW_WEATHER,
            syscom::CLASSIFY_TEXT,
            syscom::GENERIC_1,
            syscom::GENERIC_2,
            syscom::OPEN_MANUAL_PATH,
            syscom::DISPLAY_VERSION,
            syscom::MENU_RETURN,
            syscom::EXIT_GAME,
        ];
        let mut commands = Vec::new();
        let mut rows = Vec::new();
        for index in order {
            match index {
                syscom::READ_JUMP_CONTINUE if machine.profile != crate::engine::Profile::Max => {
                    continue;
                }
                syscom::OPEN_MANUAL_PATH if !machine.gameexe.exists("MANUAL_PATH") => continue,
                syscom::USE_KOE if machine.sys.sound.koe_characters.is_empty() => continue,
                syscom::FONT_SELECTION if machine.sys.gfx.fonts.is_empty() => continue,
                syscom::WINDOW_DECORATION_STYLE
                    if !machine
                        .gameexe
                        .filter("WAKU.")
                        .any(|e| e.key_number(2).is_some()) =>
                {
                    continue;
                }
                syscom::GENERIC_1 | syscom::GENERIC_2
                    if !machine.gameexe.exists(&format!("SYSCOM.{index:03}")) =>
                {
                    continue;
                }
                _ => {}
            }
            let section = match index {
                syscom::SAVE | syscom::LOAD | syscom::MENU_RETURN | syscom::EXIT_GAME => 1250,
                _ => 1252,
            };
            if machine.sys.remembered.get(&section) == Some(&0) {
                continue;
            }
            // State 0 hides, 1 shows, 2 shows disabled.
            let state = crate::modules::special::menu_state(machine, index);
            if state == 0 {
                continue;
            }
            let unread_label = (index == syscom::SET_SKIP_MODE
                && machine.gameexe.int("READJUMP_SYSTEM_USE") == Some(2)
                && machine.sys.settings.skip_unread)
                .then(|| machine.gameexe.str("UNREADJUMP_STR"))
                .flatten();
            let label = unread_label
                .or_else(|| machine.gameexe.str(&format!("SYSCOM.{index:03}")))
                .filter(|label| !label.is_empty())
                .map_or_else(
                    || crate::settings::syscom::default_label(index).to_owned(),
                    str::to_owned,
                );
            let enabled = state == 1
                && match index {
                    syscom::SHOW_OBJECT_1 => machine.sys.remembered.get(&2400) != Some(&0),
                    syscom::SHOW_OBJECT_2 => machine.sys.remembered.get(&2401) != Some(&0),
                    _ => true,
                }
                && (index != syscom::RETURN_TO_PREVIOUS_SELECTION
                    || machine.previous_selection.is_some());
            commands.push(index);
            rows.push(Row {
                text: label,
                enabled,
            });
        }
        Self {
            commands,
            overlay: Overlay {
                title: "システム".into(),
                rows,
                ..Overlay::default()
            },
        }
    }
}

impl LongOp for SyscomMenu {
    fn step(&mut self, machine: &mut Machine) -> Result<bool> {
        if let Some(overlay) = &machine.sys.ui.overlay {
            self.overlay.hit_rects.clone_from(&overlay.hit_rects);
        }
        machine.sys.gfx.refresh_requested = true;
        let Some(choice) = navigate(machine, &mut self.overlay) else {
            machine.sys.ui.overlay = Some(self.overlay.clone());
            return Ok(false);
        };
        machine.sys.ui.overlay = None;
        machine.sys.in_menu = false;
        if let Some(row) = choice {
            crate::modules::menu::invoke_syscom(machine, self.commands[row], None)?;
        }
        Ok(true)
    }

    fn modal(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "system menu"
    }
}

/// `MsgBox`: a message with OK (and Cancel) buttons; `store` receives 1
/// for OK and 0 for Cancel.
#[derive(Debug)]
pub struct MessageBox {
    overlay: Overlay,
    results: Vec<i32>,
}

impl MessageBox {
    /// Informational system dialogs must leave the VM result register alone.
    pub(crate) fn inform(m: &mut Machine, title: &str, detail: &str) {
        let mut dialog = Self::with_buttons(title.into(), String::new(), &[("OK", m.store)]);
        dialog.overlay.title = title.to_owned();
        dialog.overlay.rows.insert(
            0,
            Row {
                text: detail.to_owned(),
                enabled: false,
            },
        );
        dialog.overlay.selected = 1;
        dialog.results.push(m.store);
        m.push_long_op(Box::new(dialog));
    }

    pub fn new(title: String, message: String, cancel: bool) -> Self {
        if cancel {
            Self::with_buttons(title, message, &[("OK", 1), ("キャンセル", 0)])
        } else {
            Self::with_buttons(title, message, &[("OK", 1)])
        }
    }

    /// A box with the given buttons and what each stores.
    pub fn with_buttons(title: String, message: String, buttons: &[(&str, i32)]) -> Self {
        let rows = buttons
            .iter()
            .map(|(text, _)| Row {
                text: (*text).into(),
                enabled: true,
            })
            .collect();
        let title = if title.is_empty() {
            message
        } else {
            format!("{title}\n{message}")
        };
        Self {
            overlay: Overlay {
                title,
                rows,
                ..Overlay::default()
            },
            results: buttons.iter().map(|b| b.1).collect(),
        }
    }
}

impl LongOp for MessageBox {
    fn step(&mut self, machine: &mut Machine) -> Result<bool> {
        if let Some(overlay) = &machine.sys.ui.overlay {
            self.overlay.hit_rects.clone_from(&overlay.hit_rects);
        }
        machine.sys.gfx.refresh_requested = true;
        let Some(choice) = navigate(machine, &mut self.overlay) else {
            machine.sys.ui.overlay = Some(self.overlay.clone());
            return Ok(false);
        };
        machine.sys.ui.overlay = None;
        // Cancelling picks the last button.
        let index = choice.unwrap_or(self.results.len() - 1);
        machine.store = self.results.get(index).copied().unwrap_or(0);
        Ok(true)
    }

    fn modal(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "message box"
    }
}
