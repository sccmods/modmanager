//! PRESET: the row at the top of a mod's page with the mod's `;@preset` sets of values (see
//! `crate::schema`). The one the settings match now is marked; picking one writes all its values.

use std::rc::Rc;

use gpui::{div, prelude::*, px, relative, AnyElement, Context, MouseButton, SharedString, Window};

use super::view::*;
use super::ModManager;
use crate::i18n::tr;
use crate::schema::{self, Ctl, Preset};

impl ModManager {
    /// Why preset `p` of the selected mod can't be used now: one of its settings is locked.
    fn preset_lock(&self, p: &Preset) -> Option<&'static str> {
        p.values.iter().find_map(|(i, _)| self.lock_reason(*i))
    }

    /// Writes preset `p`'s values into the selected mod's INI (one save).
    fn apply_preset(&mut self, p: usize) {
        if self.operation_busy() { return; }
        self.commit_edit();
        self.open_choice = None;
        self.capture = None;
        self.reload_if_changed();
        let Some(ini) = self.ini.as_ref() else { return };
        let presets = schema::presets(ini);
        let Some(pr) = presets.get(p) else { return };
        if self.preset_lock(pr).is_some() {
            self.set_error(tr("LOCKED RIGHT NOW: HOVER THE LOCK TO SEE WHY"));
            return;
        }
        let was = schema::active_preset(ini, &presets);
        let changed: Vec<(usize, String)> = pr.values.iter().filter(|(i, v)| !schema::same_value(&ini.entries[*i].value, v)).cloned().collect();
        if changed.is_empty() {
            return;
        }
        let later = self.running && changed.iter().any(|(i, _)| !self.applies_live(*i));
        let stem = self.stem();
        let Some(ini) = self.ini.as_mut() else { return };
        for (i, v) in &changed {
            ini.set(*i, v);
        }
        if ini.save().is_err() {
            self.load_selected();
            self.set_error(tr("SAVE FAILED"));
            return;
        }
        let ini = self.ini.as_ref().unwrap();
        self.rows = schema::rows(&stem, ini);
        let marks: Vec<String> = changed
            .iter()
            .filter_map(|(i, _)| match schema::rule(&stem, ini, &ini.entries[*i]).ctl {
                Ctl::Switch => Some(format!("tog{i}")),
                Ctl::Choice(_) => Some(format!("radio{i}")),
                _ => None,
            })
            .collect();
        for k in marks {
            self.kick(k);
        }
        self.kick(format!("preset{p}"));
        if let Some(w) = was {
            self.kick(format!("preset{w}"));
        }
        if later {
            self.set_status(tr("APPLIES NEXT START"));
        }
        self.refresh_fingerprint();
    }

    fn preset_chip(&self, i: usize, p: &Preset, on: bool, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let id = SharedString::from(format!("preset-{i}"));
        let key = format!("p:{i}");
        let lit = self.kb_is(&key);
        let chip = div()
            .id(id.clone())
            .group(id.clone())
            .pr(px(18.))
            .h(px(32.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(10.))
            .text_size(px(17.))
            .cursor_pointer()
            .when(!on && !lit, |d| d.text_color(c(MUTED)).hover(|s| s.text_color(c(TEXT))))
            .on_mouse_down(MouseButton::Left, Self::press(cx, move |this, _, _| this.apply_preset(i)))
            .child(self.mark(&id, &format!("preset{i}"), on, true, lit))
            .child(p.name);
        let adjust: super::nav::Adjust = Rc::new(move |this: &mut Self, dir: i32, window: &mut Window, cx: &mut Context<Self>| {
            let to = (i as i32 + dir).clamp(0, count as i32 - 1) as usize;
            if to != i {
                this.apply_preset(to);
                this.focus_key(&format!("p:{to}"), window, cx);
            }
        });
        let press: super::nav::Act = Rc::new(move |this: &mut Self, _: &mut Window, _: &mut Context<Self>| this.apply_preset(i));
        let chip = self.nav_keys(key, chip, cx, super::nav::Acts { press: Some(press), adjust: Some(adjust), ..Default::default() });
        Self::tipped(id, p.tip, chip, cx)
    }

    /// The PRESET row, if the selected mod has presets (not during a search).
    pub(super) fn preset_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ini = self.ini.as_ref().filter(|_| !self.searching())?;
        let presets = schema::presets(ini);
        if presets.len() < 2 {
            return None;
        }
        let active = schema::active_preset(ini, &presets);
        let value = match presets.iter().find_map(|p| self.preset_lock(p)) {
            Some(why) => {
                let name = active.map(|a| presets[a].name).unwrap_or("");
                let lock = div()
                    .id("preset-lock")
                    .px(px(8.))
                    .h(px(26.))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .border_1()
                    .border_color(c(RED))
                    .text_size(px(14.))
                    .child(tr("LOCKED"));
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(18.)).text_color(c(MUTED)).child(name))
                    .child(Self::tipped("preset-lock", why, lock, cx))
                    .into_any_element()
            }
            None => {
                let mut chips = div().flex_1().flex().flex_wrap();
                for (i, p) in presets.iter().enumerate() {
                    chips = chips.child(self.preset_chip(i, p, active == Some(i), presets.len(), cx));
                }
                chips.into_any_element()
            }
        };
        let label = div().w(relative(0.42)).flex_shrink_0().min_w_0().truncate().text_size(px(19.)).child(tr("PRESET"));
        Some(
            div()
                .relative()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(px(14.))
                .px(px(10.))
                .py(px(6.))
                .mb(px(14.))
                .child(self.wide_bg())
                .child(label)
                .child(div().flex_1().min_w(px(0.)).flex().child(value))
                .into_any_element(),
        )
    }
}
