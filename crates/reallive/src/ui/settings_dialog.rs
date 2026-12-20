//! In-engine settings editor. Preview through the same Settings that
//! playback, text waits and the host read. Only roll back the edited rows.
use super::{Button, InputEvent, Key, LongOp, Machine, Overlay, Result, Row, navigate};
use crate::settings::{Settings, syscom::*};
use crate::system::System;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
enum Control {
    Voice(i32, String),
    Window(Vec<i32>),
    Font(usize),
    OutputFormat,
    Setting {
        label: &'static str,
        max: i32,
        step: i32,
        read: fn(&Settings) -> i32,
        write: fn(&mut Settings, i32),
    },
}

impl Control {
    fn read(&self, sys: &System) -> i32 {
        match self {
            Self::Voice(id, _) => i32::from(sys.settings.use_koe.get(id).copied().unwrap_or(true)),
            Self::Window(_) => sys.settings.waku_all,
            Self::Font(_) => sys.gfx.fonts.primary() as i32,
            Self::OutputFormat => sys.settings.sound_quality,
            Self::Setting { read, .. } => read(&sys.settings),
        }
    }
    fn write(&self, sys: &mut System, value: i32) {
        match self {
            Self::Voice(id, _) => {
                sys.settings.use_koe.insert(*id, value != 0);
            }
            Self::Window(_) => sys.settings.waku_all = value,
            Self::Font(_) => sys.gfx.fonts.select_face(value as usize),
            Self::OutputFormat => {
                sys.settings.sound_quality = value;
                sys.sound.set_output_mode(value);
            }
            Self::Setting { write, .. } => write(&mut sys.settings, value),
        }
        sys.volumes_changed = true;
        sys.gfx.dirty = true;
    }
    fn change(&self, sys: &mut System, direction: i32) {
        let old = self.read(sys);
        let value = match self {
            Self::Voice(..) | Self::Setting { max: 1, .. } => i32::from(old == 0),
            Self::Window(choices) => if direction < 0 {
                choices.iter().rev().find(|&&v| v < old)
            } else {
                choices.iter().find(|&&v| v > old)
            }
            .copied()
            .unwrap_or(old),
            Self::Font(count) => (old + direction).clamp(0, *count as i32 - 1),
            Self::OutputFormat => (old + direction).clamp(0, 7),
            Self::Setting { max, step, .. } => old.saturating_add(step * direction).clamp(0, *max),
        };
        self.write(sys, value);
    }
    fn row(&self, sys: &System) -> Row {
        let value = self.read(sys);
        let label = match self {
            Self::Voice(_, name) => name.as_str(),
            Self::Window(_) => "デザイン",
            Self::Font(_) => "フォント",
            Self::OutputFormat => "サウンド周波数",
            Self::Setting { label, .. } => label,
        };
        let shown = match self {
            Self::Voice(..) | Self::Setting { max: 1, .. } => {
                if value == 0 { "OFF" } else { "ON" }.to_owned()
            }
            Self::Font(count) => format!("{}/{}  あいうえお ABC", value + 1, count),
            Self::OutputFormat => {
                let (rate, bits) = crate::sound::output_format(value);
                format!("{rate} Hz / {bits} bit")
            }
            _ => value.to_string(),
        };
        Row {
            text: format!("{label}   < {shown} >"),
            enabled: true,
        }
    }
}
macro_rules! number {
    ($label:expr, $max:expr, $step:expr, $($field:tt)+) => {
        Control::Setting { label:$label, max:$max, step:$step,
            read:|s|s.$($field)+, write:|s,v|s.$($field)+ = v }
    };
}
macro_rules! toggle {
    ($label:expr, $($field:tt)+) => {
        Control::Setting { label:$label, max:1, step:1,
            read:|s| i32::from(s.$($field)+), write:|s,v|s.$($field)+ = v != 0 }
    };
}

// A separate dialog, outside the game's numbered SYSCOM list.
pub(crate) const MMX_SUPPORT: i32 = -1260;

fn controls(m: &Machine, index: i32) -> Vec<Control> {
    match index {
        FONT_SELECTION if !m.sys.gfx.fonts.is_empty() => {
            vec![Control::Font(m.sys.gfx.fonts.face_count())]
        }
        WINDOW_DECORATION_STYLE => {
            let set = m
                .sys
                .text
                .windows
                .get(m.sys.text.active)
                .map_or(0, |w| w.waku_setno);
            let ids: BTreeSet<_> = m
                .gameexe
                .filter(&format!("WAKU.{set:03}."))
                .filter_map(|entry| entry.key_number(2))
                .collect();
            if ids.is_empty() {
                vec![]
            } else {
                vec![Control::Window(ids.into_iter().collect())]
            }
        }
        USE_KOE => {
            let labels: BTreeMap<_, _> = m
                .gameexe
                .filter("KOEONOFF.")
                .filter_map(|entry| Some((entry.key_number(1)?, entry.str(0)?.to_owned())))
                .collect();
            m.sys
                .sound
                .voice_groups()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|id| {
                    Control::Voice(
                        id,
                        labels
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| format!("音声 {id}")),
                    )
                })
                .collect()
        }
        MESSAGE_SPEED => vec![
            number!("文字速度", 255, 5, message_speed),
            toggle!("一括表示", message_no_wait),
        ],
        WINDOW_ATTRIBUTES => vec![
            number!("赤", 255, 5, window_attr.r),
            number!("緑", 255, 5, window_attr.g),
            number!("青", 255, 5, window_attr.b),
            number!("不透明度", 255, 5, window_attr.alpha),
        ],
        VOLUME_SETTINGS => vec![
            number!("BGM", 255, 5, volume[0]),
            number!("音声", 255, 5, volume[1]),
            number!("PCM", 255, 5, volume[2]),
            number!("SE", 255, 5, volume[3]),
            toggle!("BGM", enabled[0]),
            toggle!("音声", enabled[1]),
            toggle!("PCM", enabled[2]),
            toggle!("SE", enabled[3]),
        ],
        DISPLAY_MODE => vec![number!("ウィンドウ表示", 1, 1, screen_mode)],
        MISCELLANEOUS_SETTINGS => {
            let mut rows = vec![
                toggle!("天候", show_weather),
                toggle!("オブジェクト 1", show_object[0]),
                toggle!("オブジェクト 2", show_object[1]),
                toggle!("セーブ・ロード確認", confirm_save_load),
                toggle!("画面暗転時、アニメーションしない", skip_animations),
                toggle!("画面暗転効果をマウスクリックで飛ばす", click_skips_wipe),
            ];
            rows.extend([
                toggle!("マウスカーソルをモノクロにする", cursor_mono),
                toggle!("プログラムの動作を遅くする", low_priority),
                toggle!("音声再生時の雑音を防ぐ", reduce_distortion),
                Control::OutputFormat,
            ]);
            if m.profile == crate::engine::Profile::Max {
                rows.push(toggle!("ホイール下回しで文章を進める", wheel_advances_text));
                if m.gameexe.int("SYSCOM.004.KOE") != Some(0) {
                    rows.push(toggle!(
                        "次の文章でも声の再生を続ける",
                        keep_voice_on_advance
                    ));
                }
            }
            if m.gameexe.int("READJUMP_SYSTEM_USE") == Some(2) {
                rows.push(toggle!("未読の文章も早送りできるようにする", skip_unread));
            }
            if m.sys.system_button_hide_mode() == 1 {
                rows.push(toggle!("システムボタンを自動的に隠す", hide_system_buttons));
            }
            rows
        }
        VOICE_SETTINGS => vec![
            number!("音声モード", 2, 1, koe_mode),
            toggle!("音声", enabled[1]),
            number!("音量", 255, 5, volume[1]),
        ],
        BGM_FADE => vec![
            toggle!("音声再生中の減音", bgm_koe_fade),
            number!("減音時の音量", 255, 5, bgm_koe_fade_vol),
        ],
        BGM_SETTINGS => vec![
            toggle!("BGM", enabled[0]),
            number!("音量", 255, 5, volume[0]),
            toggle!("音声再生中の減音", bgm_koe_fade),
        ],
        AUTO_MODE_SETTINGS => vec![
            number!("基本時間 (ms)", 30000, 100, auto_base_time),
            number!("文字毎 (ms)", 1000, 5, auto_char_time),
        ],
        MMX_SUPPORT => vec![toggle!("ＭＭＸ", mmx)],
        SHOW_WEATHER => vec![toggle!("天候", show_weather)],
        SHOW_OBJECT_1 => vec![toggle!("オブジェクト 1", show_object[0])],
        SHOW_OBJECT_2 => vec![toggle!("オブジェクト 2", show_object[1])],
        CLASSIFY_TEXT => vec![toggle!("文字色", classify_text)],
        GENERIC_1 => vec![number!("1", 255, 1, generic[0])],
        GENERIC_2 => vec![number!("2", 255, 1, generic[1])],
        _ => Vec::new(),
    }
}

#[derive(Debug)]
struct SettingsDialog {
    controls: Vec<Control>,
    original: Vec<i32>,
    overlay: Overlay,
    was_in_menu: bool,
}

pub fn open(machine: &mut Machine, index: i32) -> Result<()> {
    let controls = controls(machine, index);
    if controls.is_empty() {
        return machine.unsupported(format!("settings dialog {index}"));
    }
    let original = controls.iter().map(|c| c.read(&machine.sys)).collect();
    let title = if index == MMX_SUPPORT {
        "ＭＭＸサポート".to_owned()
    } else {
        machine
            .gameexe
            .str(&format!("SYSCOM.{index:03}"))
            .filter(|s| !s.is_empty())
            .unwrap_or(default_label(index))
            .to_owned()
    };
    let was_in_menu = machine.sys.in_menu;
    machine.sys.in_menu = true;
    machine.push_long_op(Box::new(SettingsDialog {
        controls,
        original,
        was_in_menu,
        overlay: Overlay {
            title,
            ..Default::default()
        },
    }));
    Ok(())
}

impl SettingsDialog {
    fn rows(&mut self, sys: &System) {
        self.overlay.rows.clear();
        self.overlay
            .rows
            .extend(self.controls.iter().map(|c| c.row(sys)));
        for label in ["決定", "キャンセル"] {
            self.overlay.rows.push(Row {
                text: label.into(),
                enabled: true,
            });
        }
    }
}

impl LongOp for SettingsDialog {
    fn modal(&self) -> bool {
        true
    }
    fn name(&self) -> &'static str {
        "settings"
    }
    fn step(&mut self, m: &mut Machine) -> Result<bool> {
        m.sys.gfx.refresh_requested = true;
        if let Some(prev) = &m.sys.ui.overlay {
            self.overlay.hit_rects.clone_from(&prev.hit_rects);
        }
        self.rows(&m.sys);
        let events = std::mem::take(&mut m.sys.input.events);
        navigate(m, &mut self.overlay);
        for event in events {
            let direction = match event {
                InputEvent::KeyDown(Key::Left) => -1,
                InputEvent::KeyDown(Key::Right) => 1,
                _ => {
                    let mouse = matches!(event, InputEvent::Press(Button::Left));
                    m.sys.input.events.push(event);
                    let Some(choice) = navigate(m, &mut self.overlay) else {
                        continue;
                    };
                    if choice.is_none_or(|i| i >= self.controls.len()) {
                        if choice != Some(self.controls.len()) {
                            for (c, &old) in self.controls.iter().zip(&self.original) {
                                c.write(&mut m.sys, old);
                            }
                            m.sys.volumes_changed = true;
                        }
                        m.sys.ui.overlay = None;
                        m.sys.in_menu = self.was_in_menu;
                        return Ok(true);
                    }
                    if mouse
                        && self.overlay.hit_rects.iter().any(|&(i, x, _, w, _)| {
                            Some(i) == choice && m.sys.input.mouse.0 < x + w / 2
                        })
                    {
                        -1
                    } else {
                        1
                    }
                }
            };
            if let Some(c) = self.controls.get(self.overlay.selected) {
                c.change(&mut m.sys, direction);
            }
        }
        self.rows(&m.sys);
        m.sys.ui.overlay = Some(self.overlay.clone());
        Ok(false)
    }
}
