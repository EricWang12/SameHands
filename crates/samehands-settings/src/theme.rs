//! Colors, fonts and the few widgets of our own: key caps, the switch, a primary button.

use crate::fonts::{self, icons};
use eframe::egui::{
    self, Button, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Margin, Pos2, Rect, Response,
    RichText, Role, Sense, Stroke, StrokeKind, TextStyle, Theme, Ui, Vec2, WidgetInfo, vec2,
};

pub use crate::fonts::strong;

pub struct Palette {
    pub back: Color32,
    pub card: Color32,
    pub line: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub hover: Color32,
    pub cap: Color32,
    pub cap_edge: Color32,
    pub accent: Color32,
    pub accent_back: Color32,
    pub on: Color32,
    pub warn: Color32,
    pub warn_back: Color32,
    pub bad: Color32,
    pub bad_back: Color32,
}

pub(crate) const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Aluminium and white keys.
const LIGHT: Palette = Palette {
    back: rgb(0xF1F2F4),
    card: rgb(0xFFFFFF),
    line: rgb(0xD5D8DD),
    text: rgb(0x1A1C20),
    soft: rgb(0x5A606A),
    hover: rgb(0xF6F7F9),
    cap: rgb(0xFFFFFF),
    cap_edge: rgb(0xB9BEC6),
    accent: rgb(0x2560D8),
    accent_back: rgb(0xE6EEFD),
    on: rgb(0x1B8A4B),
    warn: rgb(0x8A5300),
    warn_back: rgb(0xFFF3DC),
    bad: rgb(0xB3261E),
    bad_back: rgb(0xFDEAE8),
};

/// Space gray.
const DARK: Palette = Palette {
    back: rgb(0x1B1C1F),
    card: rgb(0x25272B),
    line: rgb(0x3A3D43),
    text: rgb(0xECEEF1),
    soft: rgb(0xA6ACB6),
    hover: rgb(0x2D3035),
    cap: rgb(0x3B3E45),
    cap_edge: rgb(0x111214),
    accent: rgb(0x7FA8FF),
    accent_back: rgb(0x26344F),
    on: rgb(0x4CC27F),
    warn: rgb(0xF2B95A),
    warn_back: rgb(0x3A2F1B),
    bad: rgb(0xFF9A91),
    bad_back: rgb(0x43262A),
};

pub fn palette(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

pub fn install(ctx: &Context) {
    ctx.set_fonts(fonts::all());
    for (theme, p) in [(Theme::Light, &LIGHT), (Theme::Dark, &DARK)] {
        ctx.style_mut_of(theme, |s| {
            let size = |n: f32| FontId::new(n, FontFamily::Proportional);
            s.text_styles = [
                (TextStyle::Small, size(12.5)),
                (TextStyle::Body, size(14.5)),
                (TextStyle::Button, size(14.5)),
                (TextStyle::Monospace, size(14.5)),
                (TextStyle::Heading, FontId::new(20.0, strong())),
            ]
            .into();
            s.spacing.item_spacing = vec2(8.0, 6.0);
            s.spacing.button_padding = vec2(12.0, 6.0);
            s.spacing.interact_size.y = 32.0;
            s.spacing.combo_height = 320.0;
            s.interaction.selectable_labels = false;
            let v = &mut s.visuals;
            (v.panel_fill, v.window_fill, v.extreme_bg_color) = (p.back, p.card, p.card);
            (v.faint_bg_color, v.hyperlink_color) = (p.hover, p.accent);
            v.override_text_color = None;
            v.weak_text_color = Some(p.soft);
            v.window_stroke = Stroke::new(1.0, p.line);
            v.selection.bg_fill = p.accent_back;
            v.selection.stroke = Stroke::new(1.0, p.accent);
            let radius = CornerRadius::same(6);
            v.window_corner_radius = CornerRadius::same(10);
            v.menu_corner_radius = CornerRadius::same(8);
            let w = &mut v.widgets;
            for (x, fill, edge) in [
                (&mut w.noninteractive, p.back, p.line),
                (&mut w.inactive, p.card, p.line),
                (&mut w.hovered, p.hover, p.soft),
                (&mut w.active, p.accent_back, p.accent),
                (&mut w.open, p.hover, p.soft),
            ] {
                (x.bg_fill, x.weak_bg_fill, x.corner_radius, x.expansion) = (fill, fill, radius, 0.0);
                x.bg_stroke = Stroke::new(1.0, edge);
                x.fg_stroke = Stroke::new(1.0, p.text);
            }
        });
    }
}

pub fn card(ui: &Ui) -> Frame {
    let p = palette(ui);
    Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).family(strong()).size(15.5)
}

pub fn soft(ui: &Ui, text: impl Into<String>) -> RichText {
    RichText::new(text).color(palette(ui).soft)
}

/// What is written on the accent color.
pub fn on_accent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { palette(ui).back } else { Color32::WHITE }
}

/// The one button of a place that does what the user came for.
pub fn primary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let p = palette(ui);
    let label = RichText::new(text).family(strong()).color(on_accent(ui));
    ui.add_enabled(enabled, Button::new(label).fill(p.accent).stroke(Stroke::new(1.0, p.accent)))
}

/// A colored box with a message.
pub fn note(ui: &mut Ui, text: &str, color: Color32, back: Color32) {
    Frame::new().fill(back).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 9)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(color));
        },
    );
}

/// An on/off switch, as a screen reader knows it; `color` when on.
pub fn switch(ui: &mut Ui, on: bool, enabled: bool, color: Color32, label: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(52.0, 30.0), sense);
    r.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, label));
    let p = palette(ui);
    let t = ui.ctx().animate_bool(r.id, on);
    let off = if r.hovered() { p.soft } else { p.soft.gamma_multiply(0.75) };
    let fill = if on { color } else { off };
    let paint = ui.painter();
    paint.rect_filled(rect, CornerRadius::same(15), if enabled { fill } else { fill.gamma_multiply(0.5) });
    let x = egui::lerp(rect.left() + 15.0..=rect.right() - 15.0, t);
    paint.circle_filled(egui::pos2(x, rect.center().y), 11.0, Color32::WHITE);
    focus_ring(ui, &r, 16);
    r
}

pub fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    if r.has_focus() {
        let ring = Stroke::new(2.0, palette(ui).accent);
        ui.painter().rect_stroke(r.rect.expand(2.0), CornerRadius::same(radius), ring, StrokeKind::Outside);
    }
}

fn cap_width(ui: &Ui, cap: &str, h: f32) -> f32 {
    let g = ui.painter().layout_no_wrap(cap.into(), cap_font(h), Color32::WHITE);
    (g.size().x + h * 0.55).max(h)
}

fn cap_font(h: f32) -> FontId {
    FontId::proportional(h * 0.54)
}

pub fn caps_width(ui: &Ui, caps: &[String], h: f32) -> f32 {
    let gaps = caps.len().saturating_sub(1) as f32 * h * 0.16;
    caps.iter().map(|c| cap_width(ui, c, h)).sum::<f32>() + gaps
}

/// Draw keys side by side, `left` being the middle of the left edge.
pub fn paint_caps(ui: &Ui, left: Pos2, caps: &[String], h: f32, dim: bool) {
    let p = palette(ui);
    let fade = |c: Color32| if dim { c.gamma_multiply(0.5) } else { c };
    let mut x = left.x;
    for c in caps {
        let w = cap_width(ui, c, h);
        let face = Rect::from_min_size(egui::pos2(x, left.y - h / 2.0), Vec2::new(w, h));
        paint_key(ui, face, fade(p.cap), fade(p.cap_edge), h * 0.2);
        paint_symbol(ui, face.center(), c, h * 0.54, fade(p.text));
        x += w + h * 0.16;
    }
}

/// The print on a key. ⌃ sits at the top of its line in every font; on a key it is in the middle.
pub fn paint_symbol(ui: &Ui, center: Pos2, text: &str, size: f32, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(size), color);
    let mut at = center - g.size() / 2.0;
    if text == "⌃" {
        at.y += g.size().y / 2.0 - g.mesh_bounds.center().y;
    }
    ui.painter().galley(at, g, color);
}

/// A picture on a rounded tile.
pub fn paint_icon(ui: &Ui, tile: Rect, icon: char, color: Color32, back: Color32) {
    ui.painter().rect_filled(tile, CornerRadius::same(7), back);
    let font = FontId::new(tile.height() * 0.54, icons());
    ui.painter().text(tile.center(), egui::Align2::CENTER_CENTER, icon, font, color);
}

/// The line from a shortcut in the list to its details: out of `from`, along `gutter`, into `to`.
pub fn wire(from: Pos2, to: Pos2, gutter: f32) -> Vec<Pos2> {
    let down = (to.y - from.y).signum();
    let r = ((to.y - from.y).abs() / 2.0).min(8.0);
    let mut line = vec![from];
    let corners = [
        [egui::pos2(gutter - r, from.y), egui::pos2(gutter, from.y), egui::pos2(gutter, from.y + r * down)],
        [egui::pos2(gutter, to.y - r * down), egui::pos2(gutter, to.y), egui::pos2(gutter + r, to.y)],
    ];
    for [a, b, c] in corners {
        line.extend((0..=6).map(|i| {
            let t = i as f32 / 6.0;
            a.lerp(b, t).lerp(b.lerp(c, t), t)
        }));
    }
    line.push(to);
    line
}

/// The body of one key: a face standing on a darker edge.
pub fn paint_key(ui: &Ui, face: Rect, fill: Color32, edge: Color32, radius: f32) {
    let r = CornerRadius::same(radius as u8);
    ui.painter().rect_filled(face.translate(vec2(0.0, 1.5)), r, edge);
    ui.painter().rect(face, r, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
}

/// Keys as a widget of their own.
pub fn caps(ui: &mut Ui, caps: &[String], h: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(caps_width(ui, caps, h), h + 3.0), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, caps.concat()));
    paint_caps(ui, rect.left_center() - vec2(0.0, 1.0), caps, h, false);
    r
}
