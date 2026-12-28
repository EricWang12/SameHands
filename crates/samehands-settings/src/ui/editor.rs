//! Changing one shortcut, or adding one: press the keys, choose what they do and where.

use crate::app::{App, part};
use crate::host::Host;
use crate::icons;
use crate::mix::Mix;
use crate::model::Model;
use crate::theme::{caps, focus_ring, note, paint_icon, palette, primary, soft, title};
use crate::ui::shortcuts::line;
use crate::words::Words;
use eframe::egui::{
    self, Button, ComboBox, Frame, Margin, Panel, Response, RichText, Role as Aria, ScrollArea, TextEdit, Ui,
    WidgetInfo, vec2,
};
use samehands_config::edit::{self, Op};
use samehands_config::labels::{self, os_chord, passes_as, user_chord};
use samehands_config::model::Scope;
use samehands_config::shortcuts::{
    Change, Clash, Library, Row, RowOrigin, RowState, What, check, library, plan,
};
use samehands_config::terminals::Front;
use samehands_core::{Convention, Role, RoleSet, Trigger};
use samehands_host::record::Recorded;

/// Where the shortcut will work.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Where {
    Known(Scope),
    /// An open app Same Hands has no rules for yet.
    New(Front),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Recording {
    /// The keys of the shortcut.
    Keys,
    /// The shortcut of the computer it should press.
    Sends,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Draft {
    ops: Vec<Op>,
    clashes: Vec<Clash>,
    /// Already as asked for.
    same: bool,
}

impl Draft {
    fn can_save(&self) -> bool {
        !self.ops.is_empty() && !self.clashes.iter().any(|c| matches!(c, Clash::Refuse(_)))
    }
}

type DraftKey = (u64, Option<Trigger>, Option<What>, Where);

pub struct Editor {
    /// The shortcut being changed; `None` = a new one.
    row: Option<Row>,
    trigger: Option<Trigger>,
    what: Option<What>,
    place: Where,
    recording: Option<Recording>,
    holding: RoleSet,
    /// The list of things a shortcut can do is open.
    picking: bool,
    query: String,
    open_apps: Vec<Front>,
    problem: Option<String>,
    draft: Option<(DraftKey, Draft)>,
}

impl Editor {
    pub fn for_row(row: Row) -> Editor {
        Editor {
            trigger: Some(row.trigger),
            what: Some(row.what.clone()),
            place: Where::Known(row.scope.clone()),
            row: Some(row),
            ..Editor::new_shortcut(None)
        }
    }

    pub fn new_shortcut(place: Option<Scope>) -> Editor {
        Editor {
            row: None,
            trigger: None,
            what: None,
            place: Where::Known(place.unwrap_or(Scope::Global)),
            recording: None,
            holding: RoleSet::EMPTY,
            picking: false,
            query: String::new(),
            open_apps: Vec::new(),
            problem: None,
            draft: None,
        }
    }

    pub fn edits(&self, r: &Row) -> bool {
        let same = |e: &Row| e.scope == r.scope && e.trigger == r.trigger && e.what == r.what;
        self.row.as_ref().is_some_and(same)
    }

    fn key(&self, model: &Model) -> DraftKey {
        (model.revision(), self.trigger, self.what.clone(), self.place.clone())
    }

    /// The edits behind the current state of the form, and what they clash with.
    fn draft(&mut self, model: &Model) -> Draft {
        let key = self.key(model);
        if let Some((k, d)) = &self.draft
            && *k == key
        {
            return d.clone();
        }
        let d = self.work_out(model);
        self.draft = Some((key, d.clone()));
        d
    }

    fn work_out(&self, model: &Model) -> Draft {
        let (Some(to), Some(what)) = (self.trigger, &self.what) else { return Draft::default() };
        let refuse = |m: String| Draft { clashes: vec![Clash::Refuse(m)], ..Draft::default() };
        let (mut ops, with_app): (Vec<Op>, Library);
        let (lib, scope) = match &self.place {
            Where::Known(s) => {
                ops = Vec::new();
                (model.lib(), s.clone())
            }
            Where::New(app) => {
                let (id, add) = model.lib().plan_app(app);
                ops = vec![add];
                match edit::apply(model.text(), &ops, model.lib().host) {
                    Ok(t) => with_app = library(&t, model.lib().host),
                    Err(e) => return refuse(format!("Your settings file cannot be changed: {e}.")),
                }
                (&with_app, Scope::App(id))
            }
        };
        let change = match &self.row {
            // Switching an unchanged one on has a button of its own.
            Some(r) if (r.trigger, &r.what, &r.scope) == (to, what, &scope) => Vec::new(),
            Some(r) => plan(lib, r, &Change::Save { to, place: scope.clone(), what: what.clone() }),
            None => {
                let there = |r: &&Row| r.scope == scope && r.trigger == to && r.state == RowState::On;
                if lib.rows.iter().find(there).is_some_and(|r| r.what == *what) {
                    return Draft { same: true, ..Draft::default() };
                }
                lib.plan_add(&scope, to, what)
            }
        };
        if change.is_empty() {
            return Draft { same: true, ..Draft::default() };
        }
        ops.extend(change);
        match edit::apply(model.text(), &ops, lib.host) {
            Ok(text) => {
                Draft { clashes: check(lib, &text, &scope, &to, self.row.as_ref()), ops, same: false }
            }
            Err(e) => refuse(format!("Your settings file cannot be changed: {e}.")),
        }
    }

    fn heading(&self, lib: &Library) -> String {
        match (&self.row, &self.what) {
            (Some(r), _) => r.title.clone(),
            (None, Some(w)) => describe(lib, w).0,
            (None, None) => "New shortcut".into(),
        }
    }

    /// What was recorded goes where it was asked for.
    fn take(&mut self, r: Recorded, lib: &Library) {
        let os = lib.host;
        self.holding = match &r {
            Recorded::Holding(h) => *h,
            _ => RoleSet::EMPTY,
        };
        match (r, self.recording) {
            (Recorded::Chord(t), Some(Recording::Keys)) => {
                self.trigger = Some(Trigger { convention: lib.habits, ..t });
                self.recording = None;
            }
            (Recorded::Chord(t), Some(Recording::Sends)) => {
                self.recording = None;
                let t = Trigger { convention: lib.habits, ..t };
                match passes_as(&t, os) {
                    Some(c) => (self.what, self.picking) = (Some(What::Send(c)), false),
                    None => self.problem = Some(format!("{} has no key for {}.", os.title(), user_chord(&t))),
                }
            }
            (Recorded::Cancelled, _) => self.recording = None,
            _ => {}
        }
    }
}

/// What a shortcut does and what the computer gets, in words.
fn describe(lib: &Library, w: &What) -> (String, String) {
    match w {
        What::Action(id) => match lib.actions.iter().find(|a| a.id == *id) {
            Some(a) => (a.title.clone(), a.result.clone()),
            None => (id.clone(), String::new()),
        },
        What::Send(c) => (format!("Press {}", os_chord(c)), os_chord(c)),
        What::Nothing => ("Nothing".into(), "The keys do nothing".into()),
        What::PassThrough => ("Leave the keys to the app".into(), String::new()),
        What::Other(s) => (s.to_string(), "Set in the settings file".into()),
    }
}

fn role_caps(held: RoleSet, lib: &Library) -> Vec<String> {
    let name = |r: Role| match r {
        // For Mac shortcuts this is the computer's own key.
        Role::Win if lib.habits == Convention::Mac => Words::on(lib.host).sign,
        _ => labels::role_name(r, lib.habits),
    };
    labels::in_order(held).map(|r| name(r).to_string()).collect()
}

impl<H: Host> App<H> {
    pub(crate) fn edit(&mut self, mut e: Editor) {
        self.close_editor();
        let lib = self.model.lib();
        e.open_apps = self.host.open_apps();
        // Listed by name already, or an app Same Hands never translates in (a remote desktop).
        e.open_apps.retain(|a| !lib.knows(a));
        self.editor = Some(e);
    }

    pub(crate) fn close_editor(&mut self) {
        self.host.stop_recording();
        self.editor = None;
    }

    pub(crate) fn add_shortcut(&mut self) {
        self.edit(Editor::new_shortcut(self.list.place.clone()));
        self.record(Recording::Keys);
    }

    fn record(&mut self, what: Recording) {
        let result = self.host.record(&self.model.lib().keyboard);
        let Some(e) = &mut self.editor else { return self.host.stop_recording() };
        e.holding = RoleSet::EMPTY;
        e.problem = result.as_ref().err().cloned();
        e.recording = result.is_ok().then_some(what);
    }

    /// The panel on the right, and the keys that arrive for it.
    pub(crate) fn editor_panel(&mut self, ui: &mut Ui) {
        while let Some(r) = self.host.recorded() {
            if let Some(e) = &mut self.editor {
                e.take(r, self.model.lib());
            }
        }
        let focused = ui.input(|i| i.focused);
        let Some(e) = &mut self.editor else { return };
        if e.recording.is_some() && !focused {
            // Another window needs its keys.
            e.recording = None;
            self.host.stop_recording();
        }
        let p = palette(ui);
        let frame = Frame::new().fill(p.card).inner_margin(Margin::symmetric(20, 16));
        let panel = Panel::right("editor").frame(frame).resizable(false).exact_size(352.0);
        panel.show(ui, |ui| part(ui, "editor", |ui| self.details(ui)));
    }

    fn details(&mut self, ui: &mut Ui) {
        let mut end = ui.input(|i| i.key_pressed(egui::Key::Escape)) && self.recording().is_none();
        // What happens next stays in view, however long the form gets.
        let foot = Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO });
        Panel::bottom("editor-foot").frame(foot).resizable(false).show(ui, |ui| end |= self.foot(ui));
        end |= self.header(ui);
        let mut record = None;
        let form = ScrollArea::vertical().auto_shrink(false);
        form.show(ui, |ui| self.form(ui, &mut record));
        if end {
            self.close_editor();
        } else if let Some(what) = record {
            self.record(what);
        }
    }

    fn recording(&self) -> Option<Recording> {
        self.editor.as_ref().and_then(|e| e.recording)
    }

    /// Picture, name and the way out. The line from the list ends at the picture.
    fn header(&mut self, ui: &mut Ui) -> bool {
        let Some(e) = &self.editor else { return true };
        let p = palette(ui);
        let ink = if ui.visuals().dark_mode { p.back } else { egui::Color32::WHITE };
        let icon = e.row.as_ref().map(|r| &r.what).or(e.what.as_ref()).map_or(icons::NEW, icons::of);
        let name = RichText::new(e.heading(self.model.lib())).heading();
        let mut close = false;
        let tile = ui
            .horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
                paint_icon(ui, tile, icon, ink, p.accent);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let x = RichText::new(icons::CANCEL).family(crate::fonts::icons());
                    let x = ui.add(Button::new(x).frame(false));
                    x.widget_info(|| WidgetInfo::labeled(Aria::Button, true, "Close"));
                    close = x.clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(name).wrap());
                    });
                });
                tile
            })
            .inner;
        ui.add_space(6.0);
        self.link.details = Some(tile);
        close
    }

    /// The form itself.
    fn form(&mut self, ui: &mut Ui, record: &mut Option<Recording>) {
        let p = palette(ui);
        let Some(e) = &mut self.editor else { return };
        if let Some(n) = e.row.as_ref().and_then(|r| r.note.as_ref()) {
            let n = soft(ui, format!("Off now: {n}."));
            ui.label(n);
        }
        if let Some(r) = e.row.as_ref().filter(|r| !r.editable()) {
            ui.add_space(8.0);
            ui.label(format!("{} in {}", user_chord(&r.trigger), r.place));
            note(ui, "This one is fixed, because it keeps the app safe to use.", p.warn, p.warn_back);
            return;
        }

        ui.add_space(4.0);
        ui.label(title("Keys"));
        if e.recording == Some(Recording::Keys) {
            listening(ui, e.holding, "Press the keys you want.", self.model.lib());
        } else {
            if let Some(t) = &e.trigger {
                caps(ui, &labels::caps(t), 34.0);
            }
            let again = if e.trigger.is_some() { "Press new keys" } else { "Press the keys" };
            if ui.button(again).clicked() {
                *record = Some(Recording::Keys);
            }
        }

        ui.add_space(12.0);
        ui.label(title("What it does"));
        self.what(ui, record);

        ui.add_space(12.0);
        ui.label(title("Where it works"));
        self.place(ui);
        ui.add_space(14.0);
    }

    /// What stands in the way, Save, and the one-click changes. Returns whether the editor is done.
    fn foot(&mut self, ui: &mut Ui) -> bool {
        let p = palette(ui);
        let Some(e) = &mut self.editor else { return true };
        if e.row.as_ref().is_some_and(|r| !r.editable()) {
            return ui.button("Close this").clicked();
        }
        if let Some(t) = &e.problem {
            note(ui, t, p.bad, p.bad_back);
        }
        let draft = e.draft(&self.model);
        for c in &draft.clashes {
            match c {
                Clash::Refuse(t) => note(ui, t, p.bad, p.bad_back),
                Clash::Warn(t) => note(ui, t, p.warn, p.warn_back),
            }
        }
        if draft.same && e.row.is_none() {
            let t = soft(ui, "That is how it works already.");
            ui.label(t);
        }
        let (row, keys) = (e.row.clone(), e.trigger.map(|t| user_chord(&t)).unwrap_or_default());
        let ready = draft.can_save() && e.recording.is_none();
        let mut done = false;
        ui.horizontal(|ui| {
            if primary(ui, ready, "Save").clicked() {
                done = self.save(ui.ctx(), &draft.ops, &format!("Saved {keys}."));
            }
            done |= ui.button("Cancel").clicked();
        });
        if let Some(r) = row {
            done |= self.other_changes(ui, &r);
        }
        done
    }

    /// Off, on, back to the original, delete: one click each.
    fn other_changes(&mut self, ui: &mut Ui, r: &Row) -> bool {
        let keys = user_chord(&r.trigger);
        let mut offers: Vec<(String, Change, String)> = Vec::new();
        if r.state == RowState::On {
            offers.push(("Turn off".into(), Change::TurnOff, format!("{keys} is off.")));
        } else {
            offers.push(("Turn on".into(), Change::TurnOn, format!("{keys} is on.")));
        }
        match &r.origin {
            RowOrigin::Yours => offers.push(("Delete".into(), Change::Delete, format!("{keys} is deleted."))),
            RowOrigin::Changed { was: Some(t), .. } => {
                let t = user_chord(t);
                offers.push((format!("Back to {t}"), Change::Reset, format!("{} is on {t} again.", r.title)));
            }
            RowOrigin::Changed { .. } => {
                offers.push((
                    "Undo my change".into(),
                    Change::Reset,
                    format!("{keys} is back to the original."),
                ));
            }
            RowOrigin::Default => {}
        }
        Self::rule(ui);
        let mut done = false;
        let mut shown: Vec<Vec<Op>> = Vec::new();
        ui.horizontal_wrapped(|ui| {
            for (name, change, said) in offers {
                let ops = plan(self.model.lib(), r, &change);
                if shown.contains(&ops) {
                    continue; // "Turn on" and "Undo my change" are often the same edit
                }
                shown.push(ops.clone());
                if ui.add_enabled(!ops.is_empty(), Button::new(name)).clicked() {
                    done |= self.save(ui.ctx(), &ops, &said);
                }
            }
        });
        done
    }

    fn what(&mut self, ui: &mut Ui, record: &mut Option<Recording>) {
        let Some(e) = &mut self.editor else { return };
        let lib = self.model.lib();
        if e.recording == Some(Recording::Sends) {
            let keys = match lib.habits {
                Convention::Mac => format!(
                    "⌘ or ⌃ is Ctrl, ⌥ is Alt, your {} is {}",
                    Mix::of(lib).system_key(),
                    Words::on(lib.host).sign
                ),
                Convention::Win => "Ctrl is ⌘, Alt is ⌥, your Windows key is ⌃".into(),
            };
            let text = format!("Press the {} shortcut. {keys}.", lib.host.title());
            listening(ui, e.holding, &text, lib);
            return;
        }
        if let (false, Some(w)) = (e.picking, &e.what) {
            let (name, mut result) = describe(lib, w);
            if let Some(r) = e.row.as_ref().filter(|r| r.what == *w && r.state == RowState::On) {
                result.clone_from(&r.result);
            }
            ui.label(&name);
            if !result.is_empty() && !name.ends_with(&result) {
                let t = soft(ui, format!("On {}: {result}", lib.host.title()));
                ui.label(t);
            }
            if ui.button("Choose something else").clicked() {
                (e.picking, e.query) = (true, String::new());
            }
            return;
        }
        if let Some(w) = pick(ui, lib, &mut e.query, &e.place, record) {
            (e.what, e.picking) = (Some(w), false);
        }
        if e.what.is_some() && ui.button("Keep it as it is").clicked() {
            e.picking = false;
        }
    }

    fn place(&mut self, ui: &mut Ui) {
        let Some(e) = &mut self.editor else { return };
        let lib = self.model.lib();
        let now = match &e.place {
            Where::Known(s) => lib.place(s),
            Where::New(a) => a.name.clone(),
        };
        let r = ComboBox::from_id_salt("where").selected_text(&now).width(ui.available_width()).show_ui(
            ui,
            |ui| {
                for p in &lib.places {
                    ui.selectable_value(&mut e.place, Where::Known(p.scope.clone()), &p.name);
                }
                if !e.open_apps.is_empty() {
                    ui.separator();
                    let t = soft(ui, "Open right now");
                    ui.label(t);
                }
                for a in &e.open_apps {
                    ui.selectable_value(&mut e.place, Where::New(a.clone()), &a.name);
                }
            },
        );
        r.response
            .widget_info(|| WidgetInfo::labeled(Aria::ComboBox, true, format!("Where it works: {now}")));
    }
}

/// The box shown while keys are being recorded.
fn listening(ui: &mut Ui, holding: RoleSet, text: &str, lib: &Library) -> Response {
    let p = palette(ui);
    Frame::new()
        .fill(p.accent_back)
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(p.text));
            let held = role_caps(holding, lib);
            if held.is_empty() {
                let t = soft(ui, "Esc cancels.");
                ui.label(t);
            } else {
                caps(ui, &held, 28.0);
            }
        })
        .response
}

/// One line of the list of actions; long names are cut, so the panel keeps its width.
fn choice(ui: &mut Ui, icon: char, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Aria::Button, true, name));
    if ui.is_rect_visible(rect) {
        let p = palette(ui);
        if r.hovered() {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(6), p.accent_back);
        }
        let tile = egui::Rect::from_min_size(rect.min + vec2(4.0, 2.0), vec2(26.0, 26.0));
        paint_icon(ui, tile, icon, p.accent, egui::Color32::TRANSPARENT);
        let left = egui::pos2(tile.right() + 6.0, rect.center().y);
        line(ui, name, egui::FontId::proportional(14.5), p.text, left, rect.right() - 8.0 - left.x);
        focus_ring(ui, &r, 6);
    }
    r
}

/// The searchable list of things a shortcut can do.
fn pick(
    ui: &mut Ui,
    lib: &Library,
    query: &mut String,
    place: &Where,
    record: &mut Option<Recording>,
) -> Option<What> {
    let p = palette(ui);
    let here = lib.host.title();
    let mut picked = None;
    let search = TextEdit::singleline(query).hint_text("Search: copy, volume, desktop …");
    let r = ui.add(search.desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)));
    r.widget_info(|| WidgetInfo::labeled(Aria::SearchInput, true, "Search what it does"));
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let list = Frame::new().stroke(egui::Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(8));
    list.inner_margin(Margin::same(6)).show(ui, |ui| {
        ScrollArea::vertical().id_salt("actions").max_height(210.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut any = false;
            for a in &lib.actions {
                let here = |app: &String| *place == Where::Known(Scope::App(app.clone()));
                let hay = format!("{} {} {}", a.title, a.group, a.result).to_lowercase();
                if !a.app.as_ref().is_none_or(here) || !words.iter().all(|w| hay.contains(w)) {
                    continue;
                }
                any = true;
                let what = What::Action(a.id.clone());
                if choice(ui, icons::of(&what), &a.title).on_hover_text(&a.result).clicked() {
                    picked = Some(what);
                }
            }
            if !any {
                let t = soft(ui, format!("Nothing with that name. You can press a {here} shortcut instead."));
                ui.label(t);
            }
        });
    });
    if ui.button(format!("Press a {here} shortcut instead")).clicked() {
        *record = Some(Recording::Sends);
    }
    if ui.button("Nothing: switch these keys off").clicked() {
        picked = Some(What::Nothing);
    }
    picked
}
