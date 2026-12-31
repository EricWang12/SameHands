//! The status bar, one line: one switch, what is really happening, the steps, and a button for the next one.

use crate::app::App;
use crate::host::{Host, Job};
use crate::icons;
use crate::mix::Mix;
use crate::theme::{note, on_accent, paint_icon, palette, primary, soft, switch};
use crate::words::{self, Words};
use eframe::egui::{
    Align, Align2, Color32, Context, FontId, Layout, Rect, Role, Sense, Stroke, TextStyle, Ui, Vec2,
    WidgetInfo, vec2,
};
use samehands_config::shortcuts::Library;
use samehands_host::switch::{Power, translates};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialog {
    Restart,
    TurnOff,
}

/// What Same Hands is for with these settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Purpose {
    /// The shortcuts of another system.
    Shortcuts,
    /// The computer's own shortcuts, with the keys in other places.
    Places,
    Nothing,
}

impl Purpose {
    pub(crate) fn of(lib: &Library) -> Purpose {
        match translates(lib.habits, lib.host) {
            true => Purpose::Shortcuts,
            false if lib.map.is_empty() => Purpose::Nothing,
            false => Purpose::Places,
        }
    }
}

/// Headline and explanation. `on`: it does what the user came for.
fn words(
    power: Option<Power>,
    m: Mix,
    purpose: Purpose,
    opening: bool,
    busy: bool,
    on: bool,
) -> (String, String) {
    let (w, habits) = (Words::on(m.computer), m.habits_name());
    let (head, text) = match (power, purpose) {
        _ if busy => ("Working…", w.busy.to_string()),
        (None, _) => ("Checking…", String::new()),
        (Some(Power::Off | Power::OffAfterRestart), _) if opening => {
            ("Let’s turn it on", "Nothing has changed yet.".into())
        }
        (Some(Power::Off), _) => ("Off", w.off.into()),
        (Some(Power::NotNeeded), _) => ("Nothing to set up", w.by_itself.into()),
        (Some(Power::Steps { install, rival, restart }), _) if !on => {
            let left = match [install, rival, restart].iter().filter(|x| **x).count() {
                1 => "One step left".to_string(),
                n => format!("{n} steps left"),
            };
            let then = match purpose {
                Purpose::Shortcuts => format!("Then {habits} shortcuts work."),
                Purpose::Places => "Then the keys are in their new places.".into(),
                Purpose::Nothing => "Then the keys are back to normal.".into(),
            };
            return (left, then);
        }
        (Some(Power::On | Power::Steps { .. }), Purpose::Shortcuts) => {
            ("On", format!("{habits} shortcuts work in your apps."))
        }
        (Some(Power::On | Power::Steps { .. }), Purpose::Places) => {
            ("On", format!("{habits} shortcuts work, with the keys in their new places."))
        }
        (Some(Power::On | Power::Steps { .. }), Purpose::Nothing) => {
            ("On", "These settings leave nothing to change. You can turn Same Hands off.".into())
        }
        (Some(Power::Paused), _) => ("Paused", w.paused.into()),
        (Some(Power::OffAfterRestart), _) => {
            ("Off after a restart", "Until then, the keys beside the space bar stay changed.".into())
        }
        (Some(Power::NotRunning), _) => ("Not running", "Same Hands was closed or has stopped.".into()),
    };
    (head.into(), text)
}

/// What a button of the status bar does.
#[derive(Clone, Copy)]
enum Act {
    TurnOn,
    TurnOff,
    OpenRival,
    Restart,
}

/// One step to what the settings ask for.
struct Step {
    act: Act,
    name: &'static str,
    button: &'static str,
    /// What is good to know before pressing the button.
    more: String,
    todo: bool,
}

/// The space between the headline and its explanation.
const BETWEEN: f32 = 1.0;
/// The circle with the number of a step, and the space to its name.
const MARK: f32 = 20.0;
const BESIDE: f32 = 6.0;
/// The line from one step to the next, and the space around it.
const LINE: f32 = 16.0;
const GAP: f32 = 12.0;
/// Capital letters sit this much below the middle of their line of text; circles and lines go with them.
const DROP: f32 = 1.0;

impl Step {
    /// The button that does it, quiet when it can wait. Returns whether it was pressed.
    fn pressed(&self, ui: &mut Ui, quiet: bool) -> bool {
        let r = if quiet { ui.button(self.button) } else { primary(ui, true, self.button) };
        if self.more.is_empty() {
            return r.clicked();
        }
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_description(self.more.as_str()));
        r.on_hover_text(&self.more).clicked()
    }

    fn width(&self, ui: &Ui) -> f32 {
        let font = TextStyle::Body.resolve(ui.style());
        MARK + BESIDE + ui.painter().layout_no_wrap(self.name.into(), font, Color32::WHITE).size().x
    }

    /// A check mark when it is done, else its number `n`; and its name, if there is room.
    fn show(&self, ui: &mut Ui, n: usize, next: bool, named: bool) {
        let width = if named { self.width(ui) } else { MARK };
        let (rect, r) = ui.allocate_exact_size(vec2(width, MARK), Sense::hover());
        r.widget_info(|| {
            let spoken =
                if self.todo { format!("{n}. {}", self.name) } else { format!("{}, done", self.name) };
            WidgetInfo::labeled(Role::Label, true, spoken)
        });
        let p = palette(ui);
        let paint = ui.painter();
        let mark = Rect::from_min_size(rect.min + vec2(0.0, DROP), Vec2::splat(MARK));
        if self.todo {
            let color = if next {
                paint.circle_filled(mark.center(), MARK / 2.0, p.accent);
                on_accent(ui)
            } else {
                paint.circle_stroke(mark.center(), MARK / 2.0 - 0.5, faint(ui));
                p.soft
            };
            let digit = paint.layout_no_wrap(n.to_string(), FontId::proportional(12.0), color);
            paint.galley(mark.center() - digit.mesh_bounds.center().to_vec2(), digit, color);
        } else {
            paint_icon(ui, mark.expand(3.0), icons::CHECK, p.on, Color32::TRANSPARENT);
        }
        if named {
            let (font, color) = (TextStyle::Body.resolve(ui.style()), if next { p.text } else { p.soft });
            let at = rect.left_center() + vec2(MARK + BESIDE, 0.0);
            paint.text(at, Align2::LEFT_CENTER, self.name, font, color);
        } else {
            r.on_hover_text(self.name);
        }
    }
}

fn faint(ui: &Ui) -> Stroke {
    Stroke::new(1.0, palette(ui).soft.gamma_multiply(0.4))
}

/// The steps side by side, from the right. Without room for all names, only the next step keeps its own.
fn show_steps(ui: &mut Ui, steps: &[Step]) {
    let next = steps.iter().position(|s| s.todo);
    let lines = steps.len().saturating_sub(1) as f32 * (LINE + 2.0 * GAP);
    let all = steps.iter().map(|s| s.width(ui)).sum::<f32>() + lines + GAP;
    let room = all <= ui.available_width();
    for (i, s) in steps.iter().enumerate().rev() {
        s.show(ui, i + 1, next == Some(i), room || next == Some(i));
        if i > 0 {
            let (r, _) = ui.allocate_exact_size(vec2(LINE, 1.0), Sense::hover());
            ui.painter().hline(r.x_range(), r.center().y + DROP, faint(ui));
        }
    }
}

impl<H: Host> App<H> {
    pub(crate) fn power(&self) -> Option<Power> {
        self.host.snapshot().map(|s| s.power)
    }

    /// The engine does what the settings say, whatever else is still to do.
    pub(crate) fn working(&self) -> bool {
        self.host.snapshot().is_some_and(|s| s.working)
    }

    /// It does what the user came for.
    fn on(&self, power: Option<Power>, purpose: Purpose) -> bool {
        match power {
            Some(Power::On) => true,
            // The shortcuts go on working while a changed key waits for its steps.
            Some(Power::Steps { .. }) => purpose == Purpose::Shortcuts && self.working(),
            _ => false,
        }
    }

    /// The headline within a sentence: "on", "2 steps left".
    pub(crate) fn state(&self) -> String {
        let (power, lib) = (self.power(), self.model.lib());
        let purpose = Purpose::of(lib);
        words(power, Mix::of(lib), purpose, false, false, self.on(power, purpose)).0.to_lowercase()
    }

    pub(crate) fn status_bar(&mut self, ui: &mut Ui) {
        let power = self.power();
        let purpose = Purpose::of(self.model.lib());
        let job = self.host.job();
        let busy = job == Job::Running;
        let off = matches!(power, None | Some(Power::Off | Power::NotNeeded | Power::OffAfterRestart));
        let on = self.on(power, purpose);
        let m = Mix::of(self.model.lib());
        let w = Words::on(m.computer);
        let (headline, text) = words(power, m, purpose, self.opening, busy, on);
        let steps = self.steps(power, purpose);
        let mut act = None;
        // As high as its two lines of text, so all of it is in the middle and the page below never moves.
        let lines = [TextStyle::Heading, TextStyle::Body].map(|t| ui.text_style_height(&t));
        let size = vec2(ui.available_width(), lines[0] + BETWEEN + lines[1]);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            // Without a purpose it can only be turned off.
            if !off || purpose != Purpose::Nothing {
                let ready = power.is_some() && !busy;
                let p = palette(ui);
                let color = if on { p.on } else { p.accent };
                if switch(ui, !off || self.opening, ready, color, "Same Hands").clicked() {
                    if off && w.keys_wait {
                        self.opening = !self.opening;
                    } else if off {
                        act = Some(Act::TurnOn);
                    } else {
                        self.dialog = Some(Dialog::TurnOff);
                    }
                }
                ui.add_space(6.0);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = BETWEEN;
                ui.heading(headline);
                let text = soft(ui, text);
                ui.label(text);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let pressed = if busy {
                    ui.spinner();
                    None
                } else if let Some(next) = steps.iter().find(|s| s.todo) {
                    next.pressed(ui, on).then_some(next.act)
                } else {
                    match power {
                        Some(Power::OffAfterRestart) => {
                            ui.button(w.restart.step.button).clicked().then_some(Act::Restart)
                        }
                        Some(Power::NotRunning) => {
                            primary(ui, true, "Start it again…").clicked().then_some(Act::TurnOn)
                        }
                        _ => None,
                    }
                };
                act = act.or(pressed);
                show_steps(ui, &steps);
            });
        });
        if let Job::Failed(why) = job {
            ui.add_space(8.0);
            let p = palette(ui);
            note(ui, &format!("That did not work. {why}"), p.bad, p.bad_back);
            if ui.button("Close this message").clicked() {
                self.host.clear_job();
            }
        }
        match act {
            Some(Act::TurnOn) => self.host.turn_on(),
            Some(Act::TurnOff) => self.host.turn_off(),
            Some(Act::Restart) => self.dialog = Some(Dialog::Restart),
            Some(Act::OpenRival) => {
                if let Err(e) = self.host.open_rival() {
                    self.complain(ui.ctx(), e);
                }
            }
            None => {}
        }
    }

    /// All steps to what the settings ask for, in their order; the done ones too, as long as one is left.
    fn steps(&self, power: Option<Power>, purpose: Purpose) -> Vec<Step> {
        let in_the_way = self.host.snapshot().is_some_and(|s| s.rival);
        let (install, rival, restart) = match power {
            Some(Power::Steps { install, rival, restart }) => (install, rival, restart),
            Some(_) if self.opening => (true, in_the_way, true),
            _ => return Vec::new(),
        };
        let m = Mix::of(self.model.lib());
        let w = Words::on(m.computer);
        let (act, name, button) = if purpose == Purpose::Nothing {
            (Act::TurnOff, "Turn Same Hands off", "Turn off…")
        } else if self.working() {
            (Act::TurnOn, w.change.name, w.change.button)
        } else {
            (Act::TurnOn, w.install.name, w.install.button)
        };
        let more = match (purpose, self.model.lib().command()) {
            _ if !w.keys_wait => String::new(),
            (Purpose::Shortcuts, Some(command)) if !self.working() => format!(
                " This also makes {} a Control key, which most Mac shortcuts turn into.",
                m.mention(command)
            ),
            (Purpose::Places, _) => " This also gives the keys their new places.".into(),
            _ => String::new(),
        };
        let more = format!("{}{more}", w.permission);
        let mut steps = vec![Step { act, name, button, more, todo: install }];
        if rival || (self.rival_seen && purpose == Purpose::Shortcuts) {
            let words::Step { name, button } = w.rival;
            steps.push(Step { act: Act::OpenRival, name, button, more: w.rival_more.into(), todo: rival });
        }
        if w.keys_wait || restart || self.restart_seen {
            let words::Step { name, button } = w.restart.step;
            steps.push(Step { act: Act::Restart, name, button, more: String::new(), todo: restart });
        }
        steps
    }

    pub(crate) fn dialogs(&mut self, ctx: &Context) {
        let Some(d) = self.dialog else { return };
        let m = Mix::of(self.model.lib());
        let w = Words::on(m.computer);
        let answer = match d {
            Dialog::Restart => {
                Self::ask(ctx, w.restart.heading, &w.restart.about(), w.restart.yes, "Not now")
            }
            Dialog::TurnOff => {
                let habits = m.habits_name();
                let then = match Purpose::of(self.model.lib()) {
                    Purpose::Nothing if self.power() == Some(Power::On) => {
                        "With these settings, nothing changes for your keys.".into()
                    }
                    Purpose::Shortcuts if w.keys_wait => format!(
                        "{habits} shortcuts stop at once. The keys themselves are back to normal after a restart."
                    ),
                    Purpose::Shortcuts => format!("{habits} shortcuts stop at once."),
                    _ if w.keys_wait => "The keys are back to normal after a restart.".into(),
                    _ => "The keys are back to normal at once.".to_string(),
                };
                let text = format!(
                    "{then}\n\n{}Your settings are kept, so you can turn Same Hands on again at any time.",
                    w.permission_off
                );
                Self::ask(ctx, "Turn Same Hands off?", &text, "Turn off…", "Cancel")
            }
        };
        let Some(yes) = answer else { return };
        self.dialog = None;
        match (yes, d) {
            (true, Dialog::Restart) => {
                if let Err(e) = self.host.restart() {
                    self.complain(ctx, format!("{}: {e}", w.restart.failed));
                }
            }
            (true, Dialog::TurnOff) => self.host.turn_off(),
            _ => {}
        }
    }
}
