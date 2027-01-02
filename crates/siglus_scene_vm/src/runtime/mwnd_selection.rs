use super::{
    CommandContext,
    forms::stage,
    globals,
    input::{VmKey, VmMouseButton},
};

impl CommandContext {
    fn focused_choice_window(&mut self) -> Option<&mut globals::MwndState> {
        let (form, stage, window) = self.globals.focused_stage_mwnd?;
        self.globals
            .stage_forms
            .get_mut(&form)?
            .mwnd_lists
            .get_mut(&stage)?
            .get_mut(window)
    }

    fn decide_mwnd_choice(&mut self, result: i64) {
        let Some((form, stage, window)) = self.globals.focused_stage_mwnd else {
            return;
        };
        let Some(m) = self
            .globals
            .stage_forms
            .get_mut(&form)
            .and_then(|s| s.mwnd_lists.get_mut(&stage))
            .and_then(|l| l.get_mut(window))
        else {
            return;
        };
        let Some(sel) = m.selection.as_ref() else {
            return;
        };
        let message = if result == globals::TNM_GROUP_CANCELED && sel.cancel_enable {
            "（キャンセル）".to_owned()
        } else if let Some(item) = sel
            .choices
            .get(result as usize)
            .filter(|item| item.kind == 1)
        {
            item.text.clone()
        } else {
            return;
        };
        let close = sel.close_mwnd;
        m.selection = None;
        if close {
            let old = m.open;
            m.open = false;
            m.window_appear = false;
            if super::sg_debug_enabled() {
                super::sg_mwnd_state_trace_runtime(
                    self.current_scene_name.as_deref().unwrap_or("<none>"),
                    &self.current_scene_no.unwrap_or(-1).to_string(),
                    self.current_line_no,
                    "MWND_SELECTION_CLOSE",
                    stage,
                    window,
                    old,
                    false,
                    m,
                );
            }
            let (ty, ms) = (m.close_anime_type, m.close_anime_time);
            self.ui.begin_mwnd_close(ty, self.mwnd_animation_time(ms));
        }
        stage::clear_after_selection(self, (form, stage, window));
        self.globals.focused_stage_mwnd = None;
        self.globals.syscom.last_selection_message = message;
        self.wait.finish_mwnd_selection(result);
        self.request_sel_point_with_result(result);
    }

    pub(super) fn handle_mwnd_selection_key(&mut self, key: VmKey) -> bool {
        if !self.has_active_mwnd_selection() {
            return false;
        }
        let Some(sel) = self
            .focused_choice_window()
            .and_then(|m| m.selection.as_mut())
        else {
            return false;
        };
        match key {
            VmKey::ArrowUp | VmKey::ArrowDown | VmKey::ArrowLeft | VmKey::ArrowRight => {
                let n = sel.choices.len();
                let reverse = matches!(key, VmKey::ArrowUp | VmKey::ArrowLeft);
                for offset in 1..=n {
                    let i = (sel.cursor + if reverse { n - offset } else { offset }) % n;
                    if sel.choices[i].kind == 1 {
                        sel.cursor = i;
                        break;
                    }
                }
            }
            VmKey::Enter => {
                let cursor = sel.cursor as i64;
                self.swallow_next_key_up = Some(key);
                self.decide_mwnd_choice(cursor);
            }
            VmKey::Escape => {
                self.swallow_next_key_up = Some(key);
                self.decide_mwnd_choice(globals::TNM_GROUP_CANCELED);
            }
            _ => return false,
        }
        true
    }

    fn mwnd_choice_at_pointer(&mut self) -> Option<usize> {
        let (x, y) = self.ui.message_local_point(
            self.input.mouse_x,
            self.input.mouse_y,
            self.screen_w,
            self.screen_h,
        )?;
        stage::mwnd_selection_hit(
            self.focused_choice_window()?,
            x.floor() as i64,
            y.floor() as i64,
        )
    }

    pub(super) fn hover_mwnd_choice(&mut self) -> bool {
        if !self.has_active_mwnd_selection() {
            return false;
        }
        if let Some(i) = self.mwnd_choice_at_pointer()
            && let Some(sel) = self
                .focused_choice_window()
                .and_then(|m| m.selection.as_mut())
        {
            sel.cursor = i;
        }
        true
    }

    pub(super) fn handle_mwnd_selection_click(&mut self, button: VmMouseButton) -> bool {
        if !self.has_active_mwnd_selection() {
            return false;
        }
        if button == VmMouseButton::Left {
            let hit = self.mwnd_choice_at_pointer();
            if let Some(sel) = self
                .focused_choice_window()
                .and_then(|m| m.selection.as_mut())
            {
                sel.pressed_index = hit;
            }
        }
        true
    }

    pub(super) fn release_mwnd_choice(&mut self, button: VmMouseButton) -> bool {
        if !self.has_active_mwnd_selection() {
            return false;
        }
        match button {
            VmMouseButton::Left => {
                let pressed = self
                    .focused_choice_window()
                    .and_then(|m| m.selection.as_mut())
                    .and_then(|sel| sel.pressed_index.take());
                if let Some(index) = pressed
                    && self.mwnd_choice_at_pointer() == pressed
                {
                    self.decide_mwnd_choice(index as i64);
                }
                self.input.use_vk_down_up_stock(0x01);
            }
            VmMouseButton::Right if self.input.use_vk_down_up_stock(0x02) => {
                self.decide_mwnd_choice(globals::TNM_GROUP_CANCELED);
            }
            _ => {}
        }
        true
    }
}
