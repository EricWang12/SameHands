//! The window: a status bar on top, four pages, and what floats over them.

use crate::host::Host;
use crate::mix::Mix;
use crate::model::{Model, SaveError};
use crate::theme::{self, palette, primary, title, wire};
use crate::ui::adding::Adding;
use crate::ui::editor::Editor;
use crate::ui::shortcuts::List;
use crate::ui::status::{Dialog, Purpose};
use eframe::egui::{
    self, Align, CentralPanel, Context, Frame, LayerId, Layout, Margin, ModalResponse, Order, Panel, Pos2,
    Rect, Shape, Stroke, Ui, UiBuilder,
};
use samehands_config::edit::Op;
use samehands_host::switch::{Power, Wanted, translates};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Setup,
    Shortcuts,
    Terminals,
    Feedback,
}

pub(crate) struct Toast {
    text: String,
    /// Seconds on egui's clock.
    until: f64,
    undo: bool,
    bad: bool,
    /// It is about settings that were saved.
    saved: bool,
}

/// Where the selected shortcut and its details are on the screen, for the line between them.
#[derive(Default)]
pub(crate) struct Link {
    pub row: Option<Rect>,
    /// The visible part of the list.
    pub list: Option<Rect>,
    /// The picture at the top of the details.
    pub details: Option<Rect>,
}

pub struct App<H: Host> {
    pub model: Model,
    pub host: H,
    pub page: Page,
    /// The user asked to turn Same Hands on and has not taken the first step yet.
    pub(crate) opening: bool,
    /// Another program was in the way since the app started, so its step stays in view when done.
    pub(crate) rival_seen: bool,
    /// The same for the step that starts the computer or the session again.
    pub(crate) restart_seen: bool,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) toast: Option<Toast>,
    pub(crate) list: List,
    pub(crate) editor: Option<Editor>,
    pub(crate) link: Link,
    pub(crate) adding: Option<Adding>,
    /// Scroll to this one in the next frame: it is new.
    pub(crate) show_terminal: Option<String>,
    /// What the user writes on the feedback page.
    pub(crate) report: String,
    /// The page with it, to open in the next frame.
    pub(crate) issue: Option<String>,
    next_look: f64,
}

impl<H: Host> App<H> {
    pub fn new(ctx: &Context, model: Model, mut host: H) -> App<H> {
        theme::install(ctx);
        host.set_wanted(&wanted(&model));
        App {
            model,
            host,
            page: Page::Setup,
            opening: false,
            rival_seen: false,
            restart_seen: false,
            dialog: None,
            toast: None,
            list: List::default(),
            editor: None,
            link: Link::default(),
            adding: None,
            show_terminal: None,
            report: String::new(),
            issue: None,
            next_look: 0.0,
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.look(ui.ctx());
        let p = palette(ui);
        let bar = Frame::new().fill(p.card).inner_margin(Margin::symmetric(24, 16));
        Panel::top("status").frame(bar).resizable(false).show(ui, |ui| self.status_bar(ui));
        self.banners(ui);
        let tabs =
            Frame::new().fill(p.back).inner_margin(Margin { left: 24, right: 24, top: 14, bottom: 10 });
        Panel::top("tabs")
            .frame(tabs)
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| part(ui, "tabs", |ui| self.tabs(ui)));
        self.show_toast(ui);
        let body = Frame::new().fill(p.back).inner_margin(Margin { left: 24, right: 12, top: 2, bottom: 0 });
        match self.page {
            Page::Setup => {
                CentralPanel::default()
                    .frame(body)
                    .show(ui, |ui| part(ui, "setup", |ui| self.setup_page(ui)));
            }
            Page::Shortcuts => {
                self.link = Link::default();
                self.editor_panel(ui);
                CentralPanel::default()
                    .frame(body)
                    .show(ui, |ui| part(ui, "shortcuts", |ui| self.shortcuts_page(ui)));
                self.connect(ui);
            }
            Page::Terminals => {
                CentralPanel::default()
                    .frame(body)
                    .show(ui, |ui| part(ui, "terminals", |ui| self.terminals_page(ui)));
            }
            Page::Feedback => {
                CentralPanel::default()
                    .frame(body)
                    .show(ui, |ui| part(ui, "feedback", |ui| self.feedback_page(ui)));
            }
        }
        self.dialogs(ui.ctx());
        self.adding(ui.ctx());
    }

    /// The line from the selected shortcut to its details, while the shortcut is in view.
    pub fn connection(&self) -> Option<Vec<Pos2>> {
        let (row, list, details) = (self.link.row?, self.link.list?, self.link.details?);
        let from = row.right_center();
        // The gutter is right of the scroll bar.
        list.y_range().contains(from.y).then(|| wire(from, details.left_center(), list.right() + 6.0))
    }

    fn connect(&self, ui: &Ui) {
        let Some(line) = self.connection() else { return };
        let accent = palette(ui).accent;
        // Over both panels, under menus and questions.
        let layer = LayerId::new(Order::Middle, egui::Id::unique("connection"));
        let paint = ui.ctx().layer_painter(layer);
        paint.circle_filled(line[0], 4.0, accent);
        paint.add(Shape::line(line, Stroke::new(2.0, accent)));
    }

    /// Changes from outside: the file, the PC.
    fn look(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if now >= self.next_look {
            self.next_look = now + 1.0;
            if self.model.refresh() {
                self.close_editor();
                self.say(ctx, "Your settings file was changed by another program. This is the new state.");
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.host.set_wanted(&wanted(&self.model));
        let power = self.power();
        self.rival_seen |= self.host.snapshot().is_some_and(|s| s.rival);
        self.restart_seen |= matches!(power, Some(Power::Steps { restart: true, .. }));
        let off = matches!(power, None | Some(Power::Off | Power::OffAfterRestart));
        self.opening &= off && Purpose::of(self.model.lib()) != Purpose::Nothing;
    }

    fn tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let pages = [
                (Page::Setup, "Setup"),
                (Page::Shortcuts, "Shortcuts"),
                (Page::Terminals, "Terminals"),
                (Page::Feedback, "Feedback"),
            ];
            for (page, name) in pages {
                if ui.selectable_label(self.page == page, title(name)).clicked() && self.page != page {
                    self.close_editor();
                    self.page = page;
                }
            }
            let m = Mix::of(self.model.lib());
            let (name, add): (_, fn(&mut Self)) = match self.page {
                Page::Shortcuts if m.translates() => ("Add a shortcut", Self::add_shortcut),
                Page::Terminals if m.has_terminals() => ("Add a terminal", Self::add_terminal),
                _ => return,
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(ui, self.model.broken().is_none(), name).clicked() {
                    add(self);
                }
            });
        });
    }

    fn banners(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let (broken, overlay) = (self.model.broken().map(str::to_string), self.model.overlay());
        if let Some(why) = broken {
            let f = Frame::new().fill(p.bad_back).inner_margin(Margin::symmetric(24, 10));
            Panel::top("broken").frame(f).resizable(false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Open the file").clicked() {
                        self.host.open_in_editor(&self.model.path());
                    }
                    let text =
                        format!("Your settings file has an error, so nothing can be changed here ({why}).");
                    ui.add(egui::Label::new(egui::RichText::new(text).color(p.bad)).wrap());
                });
            });
        }
        if let Some(file) = overlay {
            let f = Frame::new().fill(p.warn_back).inner_margin(Margin::symmetric(24, 10));
            Panel::top("overlay").frame(f).resizable(false).show(ui, |ui| {
                let text = format!(
                    "This computer also has rules of its own in {}. They win over what you set here.",
                    file.display()
                );
                ui.label(egui::RichText::new(text).color(p.warn));
            });
        }
    }

    pub(crate) fn say(&mut self, ctx: &Context, text: impl Into<String>) {
        self.tell(ctx, text.into(), false);
    }

    pub(crate) fn complain(&mut self, ctx: &Context, text: impl Into<String>) {
        self.tell(ctx, text.into(), true);
    }

    fn tell(&mut self, ctx: &Context, text: String, bad: bool) -> &mut Toast {
        let until = ctx.input(|i| i.time) + if bad { 15.0 } else { 8.0 };
        self.toast.insert(Toast { text, until, undo: false, bad, saved: false })
    }

    /// Save an edit and say so. Returns whether it was saved.
    pub(crate) fn save(&mut self, ctx: &Context, ops: &[Op], done: &str) -> bool {
        let result = self.model.apply(ops);
        self.saved(ctx, result, done, true)
    }

    /// Say what came of an edit. Returns whether it was saved.
    pub(crate) fn saved(
        &mut self,
        ctx: &Context,
        result: Result<(), SaveError>,
        done: &str,
        undo: bool,
    ) -> bool {
        match result {
            Ok(()) => {
                let undo = undo && self.model.can_undo();
                let t = self.tell(ctx, done.to_string(), false);
                (t.undo, t.saved) = (undo, true);
                true
            }
            Err(e) => {
                if e == SaveError::ChangedOutside {
                    // What the editor shows is not what the file says any more.
                    self.close_editor();
                }
                self.complain(ctx, e.to_string());
                false
            }
        }
    }

    fn show_toast(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        self.toast.take_if(|t| t.until < now);
        let Some(t) = &self.toast else { return };
        let p = palette(ui);
        let (mut text, undo) = (t.text.clone(), t.undo);
        if t.saved && !self.working() && self.power() != Some(Power::NotNeeded) {
            text.push_str(" Same Hands itself is not on yet.");
        }
        let (color, back) = if t.bad { (p.bad, p.bad_back) } else { (p.text, p.card) };
        let frame = Frame::new().fill(back).inner_margin(Margin::symmetric(24, 10));
        Panel::bottom("toast").frame(frame).resizable(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(text).color(color));
                if undo && ui.button("Undo").clicked() {
                    self.close_editor();
                    let result = self.model.undo();
                    self.saved(ui.ctx(), result, "Undone.", false);
                }
                if ui.add(egui::Button::new("Dismiss").frame(false)).clicked() {
                    self.toast = None;
                }
            });
        });
    }

    /// A question over the window. Returns the answer once there is one.
    pub(crate) fn ask(ctx: &Context, heading: &str, text: &str, yes: &str, no: &str) -> Option<bool> {
        let m = Self::boxed(ctx, heading, text, |ui| {
            let yes = primary(ui, true, yes).clicked();
            let no = ui.button(no).clicked();
            if yes || no { Some(yes) } else { None }
        });
        m.inner.or_else(|| m.should_close().then_some(false))
    }

    /// A box over the window, with a row of `buttons`.
    pub(crate) fn boxed<R>(
        ctx: &Context,
        heading: &str,
        text: &str,
        buttons: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        let frame = Frame::popup(&ctx.global_style()).inner_margin(Margin::same(24));
        egui::Modal::new(egui::Id::unique("question")).frame(frame).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(heading);
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(14.0);
            ui.horizontal(buttons).inner
        })
    }

    pub(crate) fn rule(ui: &mut Ui) {
        ui.add_space(6.0);
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, palette(ui).line));
        ui.add_space(10.0);
    }
}

/// A part of the window. Others come and go beside it, such as a message or the editor. egui counts them, and what
/// is in here would be something new to it each time: the focus, the text cursor and a click would be lost.
pub(crate) fn part(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().scope_id(egui::Id::unique(("part", name))), add);
}

fn wanted(model: &Model) -> Wanted {
    let lib = model.lib();
    Wanted::new(&lib.map, translates(lib.habits, lib.host))
}

impl<H: Host> eframe::App for App<H> {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            self.hidden(ctx);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
