//! The shortcuts page: a list to search, in plain words.

use crate::app::App;
use crate::host::Host;
use crate::icons;
use crate::mix::Mix;
use crate::theme::{caps_width, focus_ring, paint_caps, paint_icon, palette, soft, strong};
use crate::ui::editor::Editor;
use eframe::egui::accesskit::Action;
use eframe::egui::{
    self, Align2, Color32, ComboBox, CornerRadius, FontId, Rect, Response, Role, ScrollArea, Sense, Stroke,
    TextEdit, TextWrapMode, Ui, WidgetInfo, WidgetText, pos2, vec2,
};
use samehands_config::labels::user_chord;
use samehands_config::model::Scope;
use samehands_config::shortcuts::{Row, RowOrigin, RowState, row_caps};
use std::collections::HashSet;

#[derive(Default)]
pub struct List {
    pub query: String,
    pub changed_only: bool,
    /// Only what applies in this place.
    pub place: Option<Scope>,
    /// The categories the user folded.
    folded: HashSet<&'static str>,
}

impl List {
    fn shows(&self, r: &Row) -> bool {
        (!self.changed_only || r.origin != RowOrigin::Default) && r.matches(&self.query)
    }

    /// Whether categories fold now: what the user looks for must not hide in one.
    fn folds(&self) -> bool {
        !self.changed_only && self.query.trim().is_empty()
    }
}

pub(crate) const ROW: f32 = 46.0;

/// What the user set or changed, above everything Same Hands ships.
const YOURS: &str = "Your changes";

fn heading(r: &Row) -> &'static str {
    if r.origin == RowOrigin::Default { r.group } else { YOURS }
}

/// A category's name over its rows. With `open` it can fold; true when the user asks for that.
fn head(ui: &mut Ui, group: &str, count: usize, open: Option<bool>) -> bool {
    let sense = if open.is_some() { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), sense);
    resp.widget_info(|| WidgetInfo::labeled(Role::Heading, true, group));
    let p = palette(ui);
    let mut x = rect.left();
    let mut toggle = false;
    if let Some(open) = open {
        // A screen reader asks to expand or collapse; it does not click.
        let other = if open { Action::Collapse } else { Action::Expand };
        ui.ctx().accesskit_node_builder(resp.id, |n| {
            n.set_expanded(open);
            n.add_action(other);
        });
        toggle = resp.clicked() || ui.input(|i| i.has_accesskit_action_request(resp.id, other));
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), p.hover);
        }
        // Points down when open, to the right when folded.
        let c = pos2(x + 11.0, rect.center().y);
        let tip = if open { vec2(0.0, 2.5) } else { vec2(2.5, 0.0) };
        let stroke = Stroke::new(1.8, p.soft);
        for side in [tip.rot90(), -tip.rot90()] {
            ui.painter().line_segment([c + tip, c - tip + 2.0 * side], stroke);
        }
        x += 24.0;
    }
    let font = FontId::new(15.5, strong());
    let name = ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, group, font, p.text);
    if open == Some(false) {
        let at = name.right_center() + vec2(8.0, 0.5);
        ui.painter().text(at, Align2::LEFT_CENTER, count, FontId::proportional(13.0), p.soft);
    }
    focus_ring(ui, &resp, 6);
    toggle
}

/// The small print under a title.
fn details(r: &Row) -> String {
    let place = if r.scope == Scope::Global { "" } else { r.place.as_str() };
    let instead = match &r.origin {
        RowOrigin::Changed { was: Some(t), .. } => format!("was {}", user_chord(t)),
        RowOrigin::Changed { instead_of: Some(s), .. } => format!("instead of “{s}”"),
        _ => String::new(),
    };
    let parts = [place, r.note.as_deref().unwrap_or(""), &instead];
    parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// One line of text, cut off with "…" where it does not fit. Returns whether it was cut.
pub(crate) fn line(ui: &Ui, text: &str, font: FontId, color: Color32, left: egui::Pos2, width: f32) -> bool {
    let t: WidgetText = egui::RichText::new(text).font(font.clone()).color(color).into();
    let g = t.into_galley(ui, Some(TextWrapMode::Truncate), width, font);
    let cut = g.elided;
    ui.painter().galley(left - vec2(0.0, g.size().y / 2.0), g, color);
    cut
}

/// From what the user presses to what the computer gets.
pub(crate) fn arrow(ui: &Ui, from: egui::Pos2, to: f32, stroke: Stroke) {
    let tip = pos2(to, from.y);
    ui.painter().line_segment([from, tip], stroke);
    for side in [-3.5, 3.5] {
        ui.painter().line_segment([tip + vec2(-4.0, side), tip], stroke);
    }
}

fn row(ui: &mut Ui, r: &Row, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let off = r.state != RowState::On;
    let result = if off { "Off" } else { r.result.as_str() };
    let details = details(r);
    let label = format!("{}, {}, {result}, {}", r.title, user_chord(&r.trigger), r.place);
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let p = palette(ui);
    let fill = match (selected, resp.hovered()) {
        (true, _) => p.accent_back,
        (_, true) => p.hover,
        _ => p.card,
    };
    ui.painter().rect_filled(rect, CornerRadius::same(if selected || resp.hovered() { 6 } else { 0 }), fill);
    let text = if off { p.soft } else { p.text };
    let (y, w) = (rect.center().y, rect.width());
    let tile = Rect::from_center_size(pos2(rect.left() + 30.0, y), vec2(28.0, 28.0));
    let (ink, back) = match (selected, off) {
        (true, _) => (if ui.visuals().dark_mode { p.back } else { Color32::WHITE }, p.accent),
        (_, true) => (p.soft.gamma_multiply(0.6), p.back),
        _ => (p.accent, p.accent_back),
    };
    paint_icon(ui, tile, icons::of(&r.what), ink, back);
    let x = tile.right() + 12.0;
    let caps_left = rect.left() + w * 0.48;
    let title_width = caps_left - x - 10.0;
    let body = FontId::proportional(14.5);
    let mut cut = false;
    if details.is_empty() {
        cut |= line(ui, &r.title, body.clone(), text, pos2(x, y), title_width);
    } else {
        cut |= line(ui, &r.title, body.clone(), text, pos2(x, y - 8.5), title_width);
        cut |= line(ui, &details, FontId::proportional(12.0), p.soft, pos2(x, y + 9.5), title_width);
    }
    if r.origin != RowOrigin::Default {
        ui.painter().circle_filled(pos2(rect.left() + 7.0, y), 3.0, p.accent);
    }
    let caps = row_caps(r);
    paint_caps(ui, pos2(caps_left, y), &caps, 25.0, off);
    let caps_right = caps_left + caps_width(ui, &caps, 25.0);
    let result_left = (rect.left() + w * 0.74).max(caps_right + 36.0);
    if !off {
        let color = if selected { p.accent } else { p.soft.gamma_multiply(0.55) };
        arrow(ui, pos2(caps_right + 8.0, y), result_left - 8.0, Stroke::new(1.5, color));
    }
    let color = if off { p.soft } else { p.text };
    cut |= line(ui, result, body, color, pos2(result_left, y), rect.right() - 10.0 - result_left);
    focus_ring(ui, &resp, 6);
    if cut {
        resp.on_hover_text(format!("{}\n{details}\n{result}", r.title).replace("\n\n", "\n"))
    } else {
        resp
    }
}

impl<H: Host> App<H> {
    pub(crate) fn shortcuts_page(&mut self, ui: &mut Ui) {
        let m = Mix::of(self.model.lib());
        if !m.translates() {
            let (habits, system, other) = (m.habits_name(), m.system_name(), m.other_habits());
            let text = format!(
                "{habits} shortcuts work as {system} has them, so there is nothing to set here.\n\
                 Your own {other} shortcuts are kept. They are back when you choose {other} shortcuts on the \
                 Setup page."
            );
            return message(ui, &text);
        }
        ui.horizontal_wrapped(|ui| self.filters(ui));
        ui.add_space(8.0);
        let mut open: Option<Row> = None;
        let mut fold = None;
        let mut any = false;
        let mut here = None;
        let lib = self.model.lib();
        let selected = |r: &Row| self.editor.as_ref().is_some_and(|e| e.edits(r));
        let list = ScrollArea::vertical().id_salt("shortcuts").auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let p = palette(ui);
            let rows: Box<dyn Iterator<Item = &Row>> =
                match &self.list.place {
                    Some(s) => Box::new(lib.rows_in(s).chain(
                        lib.rows.iter().filter(move |r| *s != Scope::Global && r.scope == Scope::Global),
                    )),
                    None => Box::new(lib.rows.iter()),
                };
            let mut rows: Vec<&Row> = rows.filter(|r| self.list.shows(r)).collect();
            // The user's own come first; the rules of one app come first within each subject.
            let subject = |r: &Row| lib.rows.iter().position(|x| x.group == r.group);
            rows.sort_by_key(|r| (heading(r) != YOURS, subject(r)));
            let folds = self.list.folds();
            let mut above_folded = false;
            for rows in rows.chunk_by(|a, b| heading(a) == heading(b)) {
                let group = heading(rows[0]);
                let folded = folds && self.list.folded.contains(group);
                ui.add_space(if !any {
                    2.0
                } else if above_folded {
                    6.0
                } else {
                    18.0
                });
                if head(ui, group, rows.len(), folds.then_some(!folded)) {
                    fold = Some(group);
                }
                (any, above_folded) = (true, folded);
                for (i, r) in rows.iter().enumerate().filter(|_| !folded) {
                    if i > 0 {
                        let y = ui.cursor().top();
                        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, p.back));
                    }
                    let chosen = selected(r);
                    let resp = row(ui, r, chosen);
                    if chosen {
                        here = Some(resp.rect);
                    }
                    if resp.clicked() {
                        open = Some((*r).clone());
                    }
                }
            }
            if !any {
                empty(ui, &self.list);
            }
            ui.add_space(24.0);
        });
        (self.link.row, self.link.list) = (here, Some(list.inner_rect));
        if !any && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.list.query.clear();
        }
        if let Some(group) = fold
            && !self.list.folded.remove(group)
        {
            self.list.folded.insert(group);
        }
        if let Some(r) = open {
            self.edit(Editor::for_row(r));
        }
    }

    fn filters(&mut self, ui: &mut Ui) {
        let search = TextEdit::singleline(&mut self.list.query)
            .hint_text(Mix::of(self.model.lib()).search_hint())
            .desired_width(270.0)
            .margin(vec2(10.0, 7.0));
        let r = ui.add(search);
        r.widget_info(|| WidgetInfo::labeled(Role::SearchInput, true, "Search shortcuts"));
        for (changed, name) in [(false, "All"), (true, "Changed by me")] {
            if ui.selectable_label(self.list.changed_only == changed, name).clicked() {
                self.list.changed_only = changed;
            }
        }
        let lib = self.model.lib();
        let now = self.list.place.as_ref().map_or_else(|| "Any app".to_string(), |s| lib.place(s));
        let r = ComboBox::from_id_salt("app").selected_text(&now).width(170.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.list.place, None, "Any app");
            for place in &lib.places {
                ui.selectable_value(&mut self.list.place, Some(place.scope.clone()), &place.name);
            }
        });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("App: {now}")));
    }
}

fn empty(ui: &mut Ui, list: &List) {
    let text = if list.query.trim().is_empty() {
        "You have not changed anything yet. Click a shortcut in the full list to change it.".to_string()
    } else {
        format!(
            "No shortcut matches “{}”. Try another word, or add a shortcut of your own.",
            list.query.trim()
        )
    };
    message(ui, text);
}

/// Where a list would be.
pub(crate) fn message(ui: &mut Ui, text: impl Into<String>) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        let text = soft(ui, text);
        ui.label(text);
    });
}
