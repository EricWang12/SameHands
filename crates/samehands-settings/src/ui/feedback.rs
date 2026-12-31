//! The feedback page: a text for a new issue on GitHub, the way to a pull request, and a star.

use crate::app::App;
use crate::feedback::{CONTRIBUTING, Issue, PROJECT};
use crate::host::Host;
use crate::icons;
use crate::mix::{Keyboard, Mix};
use crate::theme::{card, paint_icon, palette, primary, soft, title};
use eframe::egui::{
    Align, Color32, CornerRadius, Frame, Id, Layout, Margin, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
    vec2,
};

/// The most the box shows of a text, and what it shows of none.
const BOX: f32 = 150.0;

/// A picture with its color and the color behind it.
type Picture = (char, Color32, Color32);

/// Something else the user can do for Same Hands. Returns whether they want to.
fn offer(ui: &mut Ui, (icon, ink, back): Picture, name: &str, text: &str, button: &str) -> bool {
    let frame = card(ui);
    let row = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (tile, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
            paint_icon(ui, tile, icon, ink, back);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(title(name));
                let text = soft(ui, text);
                ui.label(text);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.button(button).clicked()).inner
        })
    });
    row.inner.inner
}

impl<H: Host> App<H> {
    pub(crate) fn feedback_page(&mut self, ui: &mut Ui) {
        // Only now does the clipboard have its text, and Ubuntu takes none from a window behind the browser.
        if let Some(page) = self.issue.take()
            && self.open_page(ui, &page)
        {
            self.say(ui.ctx(), "It is open in your browser. Send it there.");
        }
        ScrollArea::vertical().id_salt("feedback").auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            self.report(ui);
            ui.add_space(6.0);
            let p = palette(ui);
            let text = "Pull requests are very welcome, small ones too. A shortcut is often just one line in a text file.";
            if offer(ui, (icons::CODE, p.accent, p.accent_back), "Even better: fix it yourself", text, "Show me how") {
                self.open_page(ui, CONTRIBUTING);
            }
            ui.add_space(6.0);
            let text = "Then please give it a star on GitHub. It helps others find it.";
            if offer(ui, (icons::STAR, p.warn, p.warn_back), "Do you like Same Hands?", text, "Give it a star") {
                self.open_page(ui, PROJECT);
            }
            ui.add_space(24.0);
        });
    }

    /// What is wrong or missing, in the user's words.
    fn report(&mut self, ui: &mut Ui) {
        let about = self.about();
        let issue = Issue::new(&self.report, &about);
        let mut send = false;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let question = ui.label(title("What is wrong, or what is missing?"));
            ui.add_space(4.0);
            let id = Id::unique("report");
            let edge = if ui.memory(|m| m.has_focus(id)) {
                ui.visuals().selection.stroke
            } else {
                Stroke::new(1.0, palette(ui).line)
            };
            let frame = Frame::new()
                .stroke(edge)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 8));
            frame.show(ui, |ui| {
                ScrollArea::vertical().id_salt("report").max_height(BOX).min_scrolled_height(BOX).show(
                    ui,
                    |ui| {
                        let text = TextEdit::multiline(&mut self.report).id(id).frame(Frame::NONE);
                        let text = text.hint_text("For example: paste does nothing in my notes app.");
                        ui.add(text.desired_width(f32::INFINITY).min_size(vec2(0.0, BOX)))
                            .labelled_by(question.id);
                    },
                );
            });
            let included = soft(ui, format!("Also included: {about}"));
            ui.label(included);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                send = primary(ui, !self.report.trim().is_empty(), "Continue on GitHub").clicked();
                ui.add_space(4.0);
                let next = if issue.paste.is_some() {
                    "This is too long for a link, so it goes to the clipboard: paste it there."
                } else {
                    "Opens in your browser, filled in. You need a free account, and everybody can read it."
                };
                let next = soft(ui, next);
                ui.label(next);
            });
        });
        if send {
            if let Some(text) = issue.paste {
                ui.ctx().copy_text(text);
            }
            self.issue = Some(issue.page);
            ui.ctx().request_repaint();
        }
    }

    /// What everybody would have to be asked for.
    fn about(&self) -> String {
        let m = Mix::of(self.model.lib());
        let computer = self.host.snapshot().map_or(m.computer.title().into(), |s| s.computer.name);
        let keyboard = if m.keyboard == Keyboard::Mac { "Mac" } else { "Windows" };
        let (version, state, habits) = (env!("CARGO_PKG_VERSION"), self.state(), m.habits_name());
        format!("Same Hands {version} ({state}) · {computer} · {keyboard} keyboard · {habits} shortcuts")
    }

    /// Returns whether it opened.
    fn open_page(&mut self, ui: &Ui, page: &str) -> bool {
        let opened = self.host.open_page(page);
        if let Err(e) = &opened {
            let home = PROJECT.trim_start_matches("https://");
            self.complain(ui.ctx(), format!("The browser did not open: {e} Same Hands is at {home}."));
        }
        opened.is_ok()
    }
}
