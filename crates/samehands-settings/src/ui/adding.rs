//! Adding a terminal: the user clicks into it, and this box says what that would add.

use crate::app::App;
use crate::host::Host;
use crate::theme::primary;
use eframe::egui::{Context, Key, Modifiers, ViewportCommand, WindowLevel};
use samehands_config::shortcuts::Library;
use samehands_config::terminals::{Front, Spot, Terminal};
use std::time::Duration;

/// Seconds an app gets to say which of its controls has the keyboard: some start answering only a
/// moment after the first question.
const PATIENCE: f64 = 1.5;

#[derive(Default)]
pub(crate) struct Adding {
    /// What the user clicked into last, and since when its window is in front (egui's clock).
    seen: Option<(Front, f64)>,
    /// This window stays over the others, so that the answer is seen.
    raised: bool,
}

impl Adding {
    fn see(&mut self, f: Front, now: f64) {
        let same = self.seen.take().filter(|(old, _)| (&old.exe, &old.class) == (&f.exe, &f.class));
        self.seen = Some((f, same.map_or(now, |(_, since)| since)));
    }
}

#[derive(Clone)]
enum Do {
    AddPart,
    AddWhole,
    SwitchOn(Terminal),
}

/// What there is to say about a place, and what the user can do about it.
struct Answer {
    heading: String,
    text: String,
    yes: Option<(&'static str, Do)>,
}

const WHERE: &str = "Click into the terminal you want to add";
/// For whole windows.
const PRICE: &str = "is nothing but a terminal: ⌘S, ⌘Z and most other ⌘ keys do nothing in a terminal.";

fn answer(lib: &Library, f: &Front, spot: Spot) -> Answer {
    let app = &f.name;
    let (heading, text, yes) = match spot {
        Spot::Listed(id) => match lib.terminals.iter().find(|t| t.id == id) {
            Some(t) if !t.on => (
                format!("“{}” is on the list, but switched off", t.name),
                "Once it is on, ⌘C copies there and never stops a program.".into(),
                Some(("Switch it on", Do::SwitchOn(t.clone()))),
            ),
            t => (
                format!("“{}” is on the list already", t.map_or(app, |t| &t.name)),
                "For another one, click into it now.".into(),
                None,
            ),
        },
        Spot::Terminal => (
            format!("Add the terminal in “{app}”?"),
            format!("⌘C will copy there and never stop a program. The rest of “{app}” stays as it is."),
            Some(("Add", Do::AddPart)),
        ),
        Spot::Part => (
            format!("Is this the terminal in “{app}”?"),
            format!(
                "If it is, ⌘C will copy here and never stop a program. Other parts of “{app}” that are built the same way count as a terminal too."
            ),
            Some(("Yes, add it", Do::AddPart)),
        ),
        Spot::Whole if f.page => (
            "This is not a terminal Same Hands knows".into(),
            format!(
                "If “{app}” has a terminal, click into it now. Add the whole window only if “{app}” {PRICE}"
            ),
            Some(("Add the whole window", Do::AddWhole)),
        ),
        Spot::Whole => (
            format!("Same Hands cannot find the terminal in “{app}”"),
            format!("It sees only the window as a whole. Add that only if “{app}” {PRICE}"),
            Some(("Add the whole window", Do::AddWhole)),
        ),
        Spot::Page => (
            "Terminals in a web page do not work".into(),
            "Same Hands does not look into web pages, because that could slow the browser down. ⌘C arrives there as Ctrl+C.".into(),
            None,
        ),
        Spot::Remote => (
            format!("“{app}” gets every key unchanged"),
            "It shows another computer, and Same Hands stays out of that. ⌘C arrives there as Ctrl+C.".into(),
            None,
        ),
    };
    Answer { heading, text, yes }
}

impl<H: Host> App<H> {
    pub(crate) fn add_terminal(&mut self) {
        self.host.watch_front(self.model.lib().clear_exes());
        self.adding = Some(Adding::default());
    }

    /// While the window is minimized nothing calls `show`. It comes back when the user has clicked
    /// into a terminal, but not for just any window that is in front now.
    pub fn hidden(&mut self, ctx: &Context) {
        let Some(a) = &mut self.adding else { return };
        let Some(f) = self.host.front() else { return };
        if matches!(self.model.lib().spot(&f), Spot::Listed(_) | Spot::Terminal | Spot::Part) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        a.see(f, ctx.input(|i| i.time));
    }

    /// The box, while a terminal is being added.
    pub(crate) fn adding(&mut self, ctx: &Context) {
        let Some(mut a) = self.adding.take() else { return };
        let now = ctx.input(|i| i.time);
        if let Some(f) = self.host.front() {
            a.see(f, now);
        }
        let ask =
            |heading: &str, text: &str| Answer { heading: heading.into(), text: text.into(), yes: None };
        let mut known = true;
        let says = match &a.seen {
            None => {
                known = false;
                ask(WHERE, "Click where you would type. This window then comes back with the answer.")
            }
            Some((f, since)) => {
                let spot = self.model.lib().spot(f);
                let left = since + PATIENCE - now;
                if matches!(spot, Spot::Part | Spot::Whole) && left > 0.0 {
                    known = false;
                    ctx.request_repaint_after(Duration::from_secs_f64(left));
                    ask(WHERE, &format!("Looking at “{}”…", f.name))
                } else {
                    answer(self.model.lib(), f, spot)
                }
            }
        };
        if known && !a.raised {
            a.raised = true;
            // Over the terminal, without taking the keyboard away from it.
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        }
        let no = if known && says.yes.is_none() { "Close" } else { "Cancel" };
        let done = Self::boxed(ctx, &says.heading, &says.text, |ui| {
            let yes = says.yes.as_ref().is_some_and(|(name, what)| match what {
                // Not the obvious thing to do.
                Do::AddWhole => ui.button(*name).clicked(),
                _ => primary(ui, true, name).clicked(),
            });
            let no = ui.button(no).clicked();
            if yes || no { Some(yes) } else { None }
        });
        // A click beside the box is how the user comes back to this window: it stays.
        let esc = || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)).then_some(false);
        let Some(yes) = done.inner.or_else(esc) else {
            self.adding = Some(a);
            return;
        };
        self.host.stop_watching();
        if a.raised {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        }
        if let (true, Some((_, what)), Some((f, _))) = (yes, says.yes, &a.seen) {
            self.add(ctx, f, &what);
        }
    }

    fn add(&mut self, ctx: &Context, f: &Front, what: &Do) {
        let lib = self.model.lib();
        let ops = match what {
            Do::AddPart | Do::AddWhole => lib.plan_terminal(f),
            Do::SwitchOn(t) => t.plan_switch(true),
        };
        let result = self.model.apply(&ops);
        let new = match self.model.lib().spot(f) {
            Spot::Listed(id) => self.model.lib().terminals.iter().find(|t| t.id == id).cloned(),
            _ => None,
        };
        let name = new.as_ref().map_or(&f.name, |t| &t.name);
        let done = match what {
            Do::SwitchOn(_) => format!("“{name}” is on."),
            _ => {
                format!("“{name}” is on the list. If ⌘C does not copy there, choose Ctrl+Shift+C in its row.")
            }
        };
        if self.saved(ctx, result, &done, true) {
            self.show_terminal = new.map(|t| t.id);
        }
    }
}
