//! The icon in the top bar (StatusNotifierItem; Ubuntu shows them without an extension of the user's).

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};
use samehands_host::icon::{Badge, IconState, draw};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Open,
    TogglePause,
    PauseFor15Minutes,
    Reset,
    Reload,
    Quit,
}

/// What the icon shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Look {
    pub state: IconState,
    pub badge: Badge,
    pub tooltip: String,
    pub mode: String,
    pub context: String,
    pub paused: bool,
}

struct Tray {
    look: Look,
    tell: Box<dyn Fn(Cmd) + Send>,
}

pub struct Icon(Handle<Tray>);

impl Icon {
    pub fn show(look: Look, tell: impl Fn(Cmd) + Send + 'static) -> Option<Icon> {
        // The top bar may come later than we do.
        let tray = Tray { look, tell: Box::new(tell) }.assume_sni_available(true);
        tray.spawn().map(Icon).inspect_err(|e| crate::log_warn!("no icon in the top bar: {e}")).ok()
    }

    pub fn set(&self, look: Look) {
        self.0.update(|t| t.look = look);
    }
}

fn item(label: &str, cmd: Cmd, enabled: bool) -> MenuItem<Tray> {
    let activate = Box::new(move |t: &mut Tray| (t.tell)(cmd));
    StandardItem { label: label.into(), enabled, activate, ..Default::default() }.into()
}

fn line(label: String) -> MenuItem<Tray> {
    StandardItem { label, enabled: false, ..Default::default() }.into()
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "samehands".into()
    }

    fn title(&self) -> String {
        "Same Hands".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let icon = |size: usize| ksni::Icon {
            width: size as i32,
            height: size as i32,
            // Alpha, red, green, blue.
            data: draw(self.look.state, self.look.badge, size)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[b, g, r, a]| [a, r, g, b])
                .collect(),
        };
        [32, 64].map(icon).into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: self.look.tooltip.clone(), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        (self.tell)(Cmd::Open);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let Look { mode, context, paused, .. } = &self.look;
        vec![
            line(format!("Same Hands — {mode}")),
            line(format!("Context: {context}")),
            MenuItem::Separator,
            item("Open Same Hands", Cmd::Open, true),
            MenuItem::Separator,
            item(if *paused { "Resume" } else { "Pause" }, Cmd::TogglePause, true),
            item("Pause for 15 minutes", Cmd::PauseFor15Minutes, !paused),
            item("Reset keyboard", Cmd::Reset, true),
            item("Reload configuration", Cmd::Reload, true),
            MenuItem::Separator,
            item("Quit Same Hands", Cmd::Quit, true),
        ]
    }
}
