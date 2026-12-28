//! The terminals page: where ⌘C copies and never stops a program, and where that cannot work.

use crate::app::App;
use crate::host::Host;
use crate::icons;
use crate::mix::Mix;
use crate::theme::{caps_width, paint_caps, paint_icon, palette, strong, switch, title};
use crate::ui::shortcuts::{ROW, arrow, line, message};
use crate::words::Words;
use eframe::egui::{
    Align, Button, ComboBox, CornerRadius, FontId, Frame, Layout, Margin, Rect, RichText, Role, ScrollArea,
    Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use samehands_config::edit::Op;
use samehands_config::model::Scope;
use samehands_config::shortcuts::RowOrigin;
use samehands_config::terminals::Terminal;
use samehands_core::Os;

/// The keys terminals copy with outside the Mac; Ctrl+Insert first, because it never stops anything.
const COPIES: [&str; 2] = ["Ctrl+Insert", "Ctrl+Shift+C"];

enum Ask {
    Switch,
    CopyWith(&'static str),
    Remove,
}

/// What no entry in the list can change.
fn limits(ui: &mut Ui, places: &[&str]) {
    let p = palette(ui);
    let frame = Frame::new().fill(p.warn_back).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = "Where this does not work: ⌘C arrives as Ctrl+C and can stop the program";
        ui.label(RichText::new(head).family(strong()).color(p.warn));
        for text in places {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("•").color(p.warn));
                ui.vertical(|ui| ui.label(RichText::new(*text).color(p.text)));
            });
        }
    });
}

fn row(ui: &mut Ui, t: &Terminal, enabled: bool) -> Option<Ask> {
    let mut ask = None;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let does = match t.copies_with.as_str() {
        "Nothing" => "⌘C does nothing".to_string(),
        keys => format!("⌘C presses {keys}"),
    };
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{}, {does}", t.name)));
    let p = palette(ui);
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.card);
    let (y, text) = (rect.center().y, if t.on { p.text } else { p.soft });
    let tile = Rect::from_center_size(pos2(rect.left() + 30.0, y), vec2(28.0, 28.0));
    let (ink, back) = if t.on { (p.accent, p.accent_back) } else { (p.soft.gamma_multiply(0.6), p.back) };
    paint_icon(ui, tile, icons::TERMINAL, ink, back);

    let (x, caps_left) = (tile.right() + 12.0, rect.left() + rect.width() * 0.5);
    let (width, body) = (caps_left - x - 10.0, FontId::proportional(14.5));
    let files = if t.exes.is_empty() { "any program".to_string() } else { t.exes.join(", ") };
    let mut cut = line(ui, &t.name, body.clone(), text, pos2(x, y - 8.5), width);
    cut |= line(ui, &files, FontId::proportional(12.0), p.soft, pos2(x, y + 9.5), width);
    if cut {
        resp.on_hover_text(format!("{}\n{files}", t.name));
    }

    let caps = ["⌘".to_string(), "C".to_string()];
    paint_caps(ui, pos2(caps_left, y), &caps, 25.0, !t.on);
    let from = caps_left + caps_width(ui, &caps, 25.0) + 8.0;
    arrow(ui, pos2(from, y), from + 20.0, Stroke::new(1.5, p.soft.gamma_multiply(0.55)));
    let left = from + 28.0;
    if t.yours && t.on && enabled {
        let at = Rect::from_min_max(pos2(left, rect.top()), pos2(left + 150.0, rect.bottom()));
        let layout = Layout::left_to_right(Align::Center);
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(layout), |ui| {
            let keys = ComboBox::from_id_salt(("copies", &t.id)).selected_text(&t.copies_with).width(140.0);
            let r = keys.show_ui(ui, |ui| {
                for keys in COPIES {
                    if ui.selectable_label(t.copies_with == keys, keys).clicked() && t.copies_with != keys {
                        ask = Some(Ask::CopyWith(keys));
                    }
                }
            });
            let label = format!("{} copies with {}", t.name, t.copies_with);
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, &label));
        });
    } else {
        line(ui, &t.copies_with, body, text, pos2(left, y), 150.0);
    }
    let right = UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 0.0)));
    ui.scope_builder(right.layout(Layout::right_to_left(Align::Center)), |ui| {
        if switch(ui, t.on, enabled, p.on, &t.name).clicked() {
            ask = Some(Ask::Switch);
        }
        if t.yours {
            let r = ui.add_enabled(enabled, Button::new("Remove"));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("Remove {}", t.name)));
            if r.clicked() {
                ask = Some(Ask::Remove);
            }
        }
    });
    ask
}

impl<H: Host> App<H> {
    pub(crate) fn terminals_page(&mut self, ui: &mut Ui) {
        let m = Mix::of(self.model.lib());
        if !m.has_terminals() {
            let (habits, other) = (m.habits_name(), m.other_habits());
            let text = match m.computer {
                // There, Ctrl is ⌘ everywhere else.
                Os::Macos if m.translates() => {
                    let known: Vec<&str> =
                        self.model.lib().terminals.iter().map(|t| t.name.as_str()).collect();
                    format!(
                        "In a terminal, Ctrl+C stops a program, and Ctrl+Shift+C copies. There is nothing to set \
                         here.\nSame Hands knows these: {}.",
                        known.join(", ")
                    )
                }
                Os::Macos => format!("With {habits} shortcuts, there is nothing to set here."),
                Os::Windows | Os::Linux => format!(
                    "With {habits} shortcuts, terminals work as they always do, so there is nothing to set \
                     here.\nThe list is kept. It is back when you choose {other} shortcuts on the Setup page."
                ),
            };
            return message(ui, &text);
        }
        let enabled = self.model.broken().is_none();
        let mut asked = None;
        ScrollArea::vertical().id_salt("terminals").auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.label("Where the switch is on, ⌘C copies and never stops a program, and ⌃ keys arrive as you press them.");
            ui.add_space(6.0);
            limits(ui, Words::on(m.computer).no_terminals);
            let all = self.model.lib().terminals.iter();
            let (yours, shipped): (Vec<_>, Vec<_>) = all.partition(|t| t.yours);
            let (inside, apps): (Vec<_>, Vec<_>) = shipped.into_iter().partition(|t| t.inside);
            for (name, rows) in
                [("Added by you", yours), ("Terminal apps", apps), ("Terminals inside other apps", inside)]
            {
                if rows.is_empty() {
                    continue;
                }
                ui.add_space(12.0);
                ui.label(title(name));
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for t in rows {
                        if self.show_terminal.take_if(|id| *id == t.id).is_some() {
                            let row = ui.available_rect_before_wrap().with_max_y(ui.cursor().top() + ROW);
                            ui.scroll_to_rect(row, Some(Align::Center));
                        }
                        if let Some(ask) = row(ui, t, enabled) {
                            asked = Some((t.clone(), ask));
                        }
                    }
                });
            }
            ui.add_space(24.0);
        });
        if let Some((t, ask)) = asked {
            self.change_terminal(ui, &t, &ask);
        }
    }

    fn change_terminal(&mut self, ui: &Ui, t: &Terminal, ask: &Ask) {
        let ops: Vec<Op> = match ask {
            Ask::Switch => t.plan_switch(!t.on),
            Ask::CopyWith(keys) => t.plan_copy(*keys == COPIES[1]),
            Ask::Remove => t.plan_remove(),
        };
        let mine = Scope::App(t.id.clone());
        let own = self.model.lib().rows.iter().any(|r| r.scope == mine && r.origin != RowOrigin::Default);
        let result = self.model.apply(&ops);
        let now = self.model.lib().terminals.iter().find(|x| x.id == t.id);
        let done = match (ask, now) {
            (Ask::Switch, Some(now)) if !now.on => {
                let wait = if own { " Your own shortcuts for it wait until it is on again." } else { "" };
                format!("“{}” is off: ⌘C arrives there as {}.{wait}", t.name, now.copies_with)
            }
            (Ask::Switch, _) => format!("“{}” is on.", t.name),
            (Ask::CopyWith(keys), _) => format!("⌘C presses {keys} in “{}”.", t.name),
            (Ask::Remove, _) => format!("“{}” is off the list.", t.name),
        };
        self.saved(ui.ctx(), result, &done, true);
    }
}
