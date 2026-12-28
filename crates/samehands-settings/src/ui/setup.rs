//! The setup page: which keyboard, which habits, which computer, on which side the shortcuts work, which
//! layout the keys have and which key belongs to the computer. What it shows follows from the `Mix`.

use crate::app::App;
use crate::host::Host;
use crate::mix::{Keyboard, Mix, Part};
use crate::pictures::{self, Pen, WIDE, paint_print};
use crate::theme::{card, focus_ring, paint_key, palette, soft, strong, title};
use crate::words::Words;
use eframe::egui::{
    self, Align2, CornerRadius, FontId, Rect, Response, Role as Aria, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, pos2, vec2,
};
use samehands_config::edit::{Layout, Op, Sides};
use samehands_config::shortcuts::Library;
use samehands_core::{Convention, Key, Os};
use samehands_host::keyboards::FoundKeyboard;
use samehands_host::switch::Power;

const GAP: f32 = 10.0;
const OWN_MIX: &str = "Your settings file has a mix of its own. Either choice replaces it.";

/// One option of a row: a picture over its name, or beside it if the picture is narrow.
struct Choice<'a> {
    name: &'a str,
    text: &'a str,
    picked: bool,
    /// Nothing to choose: this computer is another one.
    absent: bool,
    /// In units of the picture.
    size: Vec2,
    paint: &'a dyn Fn(&Pen),
}

impl Choice<'_> {
    fn show(&self, ui: &mut Ui, width: f32) -> Response {
        let scale = (width - 28.0) / WIDE;
        let picture = self.size * scale;
        let beside = self.size.x < WIDE;
        let height = picture.y + if beside { 20.0 } else { 69.0 };
        // The one that was just chosen keeps the focus.
        let sense = if self.absent { Sense::hover() } else { Sense::click() };
        let (rect, r) = ui.allocate_exact_size(vec2(width, height), sense);
        r.widget_info(|| WidgetInfo::selected(Aria::RadioButton, !self.absent, self.picked, self.name));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_description(self.text));
        let p = palette(ui);
        let (fill, edge) = match (self.absent, self.picked, r.hovered()) {
            (true, ..) => (p.back, Stroke::new(1.0, p.line)),
            (_, true, _) => (p.accent_back, Stroke::new(1.5, p.accent)),
            (_, _, true) => (p.hover, Stroke::new(1.0, p.accent)),
            _ => (p.card, Stroke::new(1.0, p.line)),
        };
        ui.painter().rect(rect, CornerRadius::same(8), fill, edge, StrokeKind::Inside);
        let at = rect.min + vec2(14.0, if beside { 10.0 } else { 14.0 });
        (self.paint)(&Pen { ui, at, scale, veil: self.absent.then_some(fill) });
        let words = if beside {
            pos2(at.x + picture.x + 16.0, rect.center().y - 9.0)
        } else {
            pos2(at.x, at.y + picture.y + 19.0)
        };
        let color = if self.absent { p.soft } else { p.text };
        ui.painter().text(words, Align2::LEFT_CENTER, self.name, FontId::new(14.5, strong()), color);
        let (below, small) = (words + vec2(0.0, 19.0), FontId::proportional(12.5));
        ui.painter().text(below, Align2::LEFT_CENTER, self.text, small, p.soft);
        focus_ring(ui, &r, 10);
        r
    }
}

/// A heading and its options; the number of the one that was clicked.
fn row(ui: &mut Ui, heading: &str, options: &[Choice]) -> Option<usize> {
    ui.label(title(heading));
    let width = ((ui.available_width() - 2.0 * GAP) / 3.0).floor().min(312.0);
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (i, o) in options.iter().enumerate() {
            if o.show(ui, width).clicked() && !o.picked {
                clicked = Some(i);
            }
        }
    });
    ui.add_space(4.0);
    clicked
}

/// What a key is to the question which one is the Windows key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Offer {
    /// Nobody asks: the row only shows what the keys do.
    None,
    /// Not this one: ⌘ needs it.
    Taken,
    Free,
    Chosen,
}

/// A key with what it does written below it.
fn keyboard_key(ui: &Ui, rect: Rect, m: Mix, key: Key, does: &str, offer: Offer) -> Response {
    let name = m.name(key);
    let sense = if matches!(offer, Offer::Free | Offer::Chosen) { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, ui.make_persistent_id(&name), sense);
    let (label, chosen) = (format!("{name}: {does}"), offer == Offer::Chosen);
    r.widget_info(|| match offer {
        Offer::None => WidgetInfo::labeled(Aria::Label, true, &label),
        _ => WidgetInfo::selected(Aria::RadioButton, offer != Offer::Taken, chosen, &label),
    });
    let p = palette(ui);
    let (fill, edge) = match offer {
        Offer::Chosen => (p.accent_back, p.accent),
        Offer::Free if r.hovered() => (p.hover, p.accent),
        Offer::Taken => (p.back, p.line),
        _ => (p.cap, p.cap_edge),
    };
    paint_key(ui, rect, fill, edge, 7.0);
    // As it is printed: here the user looks for it on their own keyboard.
    let color = if offer == Offer::Taken { p.soft } else { p.text };
    paint_print(ui, rect.center(), m.keyboard.print(key), 19.0, color);
    let color = if chosen { p.accent } else { p.soft };
    let below = pos2(rect.center().x, rect.bottom() + 15.0);
    ui.painter().text(below, Align2::CENTER_CENTER, does, FontId::proportional(12.5), color);
    focus_ring(ui, &r, 9);
    r
}

fn small(ui: &mut Ui, text: &str) {
    let color = palette(ui).soft;
    ui.label(egui::RichText::new(text).color(color).small());
}

/// The keys of the bottom row, each with what it does. Gives the key that was clicked, if `chosen` says
/// which ones are the Windows key; then Caps Lock is on offer too.
fn keys(ui: &mut Ui, m: Mix, lib: &Library, chosen: Option<&[Key]>) -> Option<Key> {
    let (h, line) = (46.0, 78.0);
    let width = ui.available_width();
    let row = pictures::bottom_row(m.keyboard, width.min(860.0), 8.0);
    let above = if chosen.is_some() { line } else { 0.0 };
    let (area, _) = ui.allocate_exact_size(vec2(width, above + h + 30.0), Sense::hover());
    let caps = chosen.map(|_| (Key::CapsLock, area.min, row[0].2 * 1.52));
    let row = row.map(|(k, x, w)| (k, area.min + vec2(x, above), w));
    let mut clicked = None;
    for (key, at, w) in caps.into_iter().chain(row) {
        let rect = Rect::from_min_size(at, vec2(w, h));
        if key == Key::Space {
            let p = palette(ui);
            paint_key(ui, rect, p.cap, p.cap_edge, 7.0);
        } else {
            let does = m.does(key, Part::of(lib, key));
            let offer = match chosen {
                None => Offer::None,
                Some(_) if !lib.can_be_windows_key(key) => Offer::Taken,
                Some(keys) if keys.contains(&key) => Offer::Chosen,
                Some(_) => Offer::Free,
            };
            let r = keyboard_key(ui, rect, m, key, &does, offer);
            if r.clicked() {
                clicked = Some(key);
            }
            if offer == Offer::Taken {
                r.on_hover_text("Mac shortcuts need this key.");
            }
        }
    }
    clicked
}

impl<H: Host> App<H> {
    pub(crate) fn setup_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("setup").auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 12.0);
            self.choices(ui);
            ui.add_space(12.0);
            self.single_keys(ui);
            ui.add_space(24.0);
        });
    }

    fn choices(&mut self, ui: &mut Ui) {
        let pc = self.host.snapshot();
        let lib = self.model.lib();
        let m = Mix::of(lib);
        let mut op = None;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());

            let found = || match pc.as_ref().map(|s| s.apple_keyboard) {
                Some(Some("USB")) => "Connected by cable",
                Some(Some("Bluetooth")) => "Connected over Bluetooth",
                Some(Some(_)) => "Connected",
                Some(None) => "Not connected right now",
                None => "",
            };
            let mac = Words::on(m.computer).apple_keyboard.unwrap_or_else(found);
            let command = lib.command().filter(|_| m.keyboard == Keyboard::Windows);
            let windows = command.map(|k| format!("{} works as ⌘", m.name(k)));
            let windows = windows.as_deref().unwrap_or("Any keyboard with a Windows key");
            let options =
                [(Keyboard::Mac, "Mac keyboard", mac), (Keyboard::Windows, "Windows keyboard", windows)];
            let paint = options.map(|(k, ..)| {
                move |pen: &Pen| match k == m.keyboard {
                    true => pen.keyboard(k, &|key| m.face(key, Part::of(lib, key))),
                    false => pen.keyboard(k, &|key| k.plain(key)),
                }
            });
            let choices: [Choice; 2] = std::array::from_fn(|i| {
                let (k, name, text) = options[i];
                let size = vec2(WIDE, pictures::KEYBOARD);
                Choice { name, text, picked: k == m.keyboard, absent: false, size, paint: &paint[i] }
            });
            if let Some(i) = row(ui, "Your keyboard", &choices) {
                op = Some(Op::Keyboard(options[i].0.id().into()));
            }
            // Where there is nothing to do, it does nothing on every keyboard.
            if let Some(s) = pc.as_ref().filter(|s| s.power != Power::NotNeeded) {
                op = which_keyboards(ui, &s.keyboards, &lib.left_out).or(op.take());
            }

            let options = [(Convention::Mac, "Mac shortcuts"), (Convention::Win, "Windows shortcuts")];
            let paint = options.map(|(h, _)| move |pen: &Pen| pen.shortcuts(h));
            let choices: [Choice; 2] = std::array::from_fn(|i| {
                let (h, name) = options[i];
                let text = "Copy, switch apps, screenshot …";
                let size = vec2(WIDE, pictures::SHORTCUTS);
                Choice { name, text, picked: h == m.habits, absent: false, size, paint: &paint[i] }
            });
            if let Some(i) = row(ui, "Shortcuts you are used to", &choices) {
                op = Some(Op::Shortcuts(options[i].0));
            }

            let here = pc.map(|s| s.computer);
            let paint = Os::ALL.map(|os| move |pen: &Pen| pen.computer(os));
            let choices: [Choice; 3] = std::array::from_fn(|i| {
                let os = Os::ALL[i];
                let picked = os == m.computer;
                let (name, text) = match &here {
                    Some(c) if picked => (c.name.as_str(), c.note),
                    _ if picked => (os.title(), "Detected"),
                    _ => (os.title(), "Not detected"),
                };
                Choice { name, text, picked, absent: !picked, size: pictures::COMPUTER, paint: &paint[i] }
            });
            row(ui, "This computer", &choices);

            // On a Windows keyboard the right side stays what it is.
            if m.has_system_key() && m.keyboard == Keyboard::Mac {
                op = sides(ui, m, lib).map(Op::Sides).or(op.take());
            }
        });
        if let Some(op) = op {
            self.save(ui.ctx(), &[op], "Saved.");
        }
    }

    /// The block below the choices: what single keys are.
    fn single_keys(&mut self, ui: &mut Ui) {
        let lib = self.model.lib();
        let m = Mix::of(lib);
        // Every key is what it says.
        if !m.has_system_key() && !m.has_layouts() {
            return;
        }
        let mut op = None;
        card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if m.has_layouts() {
                op = layouts(ui, m, lib).map(Op::Layout);
                ui.add_space(6.0);
            }
            if m.has_system_key() {
                op = system_key(ui, m, lib).map(Op::WindowsKey).or(op.take());
            } else {
                ui.label(title("What the keys do"));
                ui.add_space(4.0);
                keys(ui, m, lib, None);
                if !lib.map.is_empty() && Words::on(m.computer).keys_wait {
                    small(ui, "This needs your permission and a restart, once.");
                }
            }
        });
        if let Some(op) = op {
            self.save(ui.ctx(), &[op], "Saved.");
        }
    }
}

/// The keyboards to work on. Only a detail of the choice above it, so it is small, and it is there only if
/// there is something to choose: with several keyboards, or if the only one is left out.
fn which_keyboards(ui: &mut Ui, found: &[FoundKeyboard], left_out: &[String]) -> Option<Op> {
    let is_on = |k: &FoundKeyboard| !left_out.iter().any(|id| id.eq_ignore_ascii_case(&k.id));
    let on = found.iter().filter(|k| is_on(k)).count();
    if found.len() < 2 && on == found.len() {
        return None;
    }
    let mut op = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 2.0);
        small(ui, "Use Same Hands on");
        for k in found {
            let mut yes = is_on(k);
            let name = if k.count > 1 { format!("{} ({})", k.name, k.count) } else { k.name.clone() };
            let name = egui::RichText::new(name).small();
            let r = ui.add_enabled(!yes || on > 1, egui::Checkbox::new(&mut yes, name));
            if r.on_disabled_hover_text("To use it on none, turn Same Hands off.").changed() {
                op = Some(Op::Device { id: k.id.clone(), name: k.name.clone(), on: yes });
            }
        }
    });
    if found.iter().any(|k| k.count > 1) {
        small(ui, "Two of the same model are on or off together.");
    }
    ui.add_space(4.0);
    op
}

/// Where ⌘ is on a Windows keyboard, or the Windows key on a Mac keyboard.
fn layouts(ui: &mut Ui, m: Mix, lib: &Library) -> Option<Layout> {
    let options = [Layout::Copied, Layout::AsPrinted];
    let words = options.map(|l| (m.layout_name(l), m.layout_text(l)));
    let paint = options.map(|l| {
        move |pen: &Pen| {
            pen.left_side(m.keyboard, &|key| {
                let is = m.stands_for(key, l);
                (Keyboard::of(m.habits).print(is), is == Key::MetaLeft)
            })
        }
    });
    let choices: [Choice; 2] = std::array::from_fn(|i| {
        let (name, text) = (words[i].0.as_str(), words[i].1.as_str());
        let size = vec2(WIDE, pictures::LEFT_SIDE);
        Choice { name, text, picked: lib.layout == Some(options[i]), absent: false, size, paint: &paint[i] }
    });
    let clicked = row(ui, &format!("The {}", m.layout_key()), &choices);
    if lib.layout.is_none() {
        small(ui, OWN_MIX);
    }
    clicked.map(|i| options[i])
}

/// Which keys are the computer's own. Gives the new choice.
fn system_key(ui: &mut Ui, m: Mix, lib: &Library) -> Option<Vec<Key>> {
    let name = m.system_key();
    ui.label(title(format!("The {name}")));
    let words = Words::on(m.computer);
    let about = words.system_key;
    let click = match m.keyboard {
        Keyboard::Mac => "Click the key you want for it.",
        Keyboard::Windows => "If your keyboard has none on the right, click another key for it.",
    };
    let text = soft(ui, format!("{about} {click}"));
    ui.label(text);
    ui.add_space(8.0);
    let mut chosen = keys(ui, m, lib, Some(&lib.windows_keys)).map(|k| vec![k]);
    // With the left side only, the other key of the pair stays the computer's own.
    if lib.sides == Some(Sides::Both) && m.keyboard == Keyboard::Mac {
        let mut none = lib.windows_keys.is_empty();
        let (sign, habits) = (m.sign(Key::MetaLeft), m.habits_name());
        let text = format!("No {name}: both {sign} keys do {habits} shortcuts");
        if ui.checkbox(&mut none, text).changed() {
            chosen = Some(if none { Vec::new() } else { vec![Key::MetaRight] });
        }
        ui.add_space(2.0);
    }
    if words.keys_wait {
        small(ui, "Once Same Hands is installed, a change here needs your permission and a restart.");
    }
    chosen.filter(|k| *k != lib.windows_keys)
}

/// On which side of the space bar the shortcuts work.
fn sides(ui: &mut Ui, m: Mix, lib: &Library) -> Option<Sides> {
    let both = format!("The keys on the right do {} shortcuts too", m.habits_name());
    let left = format!("The right side stays as {} has it", m.system_name());
    let options =
        [(Sides::Both, "Both sides", both.as_str()), (Sides::LeftOnly, "Left side only", left.as_str())];
    let windows_keys = &lib.windows_keys;
    let paint = options.map(|(s, ..)| {
        move |pen: &Pen| pen.bottom_row(m.keyboard, &|k| m.face(k, Part::with(k, s, windows_keys)))
    });
    let choices: [Choice; 2] = std::array::from_fn(|i| {
        let (s, name, text) = options[i];
        let size = vec2(WIDE, pictures::BOTTOM_ROW);
        Choice { name, text, picked: lib.sides == Some(s), absent: false, size, paint: &paint[i] }
    });
    let clicked = row(ui, &format!("Where {} shortcuts work", m.habits_name()), &choices);
    if lib.sides.is_none() {
        small(ui, OWN_MIX);
    } else if Words::on(m.computer).keys_wait {
        small(
            ui,
            "Left side only: right Control needs your permission and a restart, and it works only while Same \
             Hands runs. The other keys change right away.",
        );
    }
    clicked.map(|i| options[i].0)
}
