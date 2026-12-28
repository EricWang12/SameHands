//! The pictures of the setup page: keyboards, shortcuts and computers, painted from tables so that a
//! key can take any look. In the drawings, 2 units are 1 point.

use crate::mix::{Face, Keyboard, Look, Print};
use crate::theme::{paint_symbol, palette, rgb};
use eframe::egui::{Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use samehands_core::{Convention, Key, Os};

/// Width of every wide picture, in units.
pub const WIDE: f32 = 568.0;
pub const KEYBOARD: f32 = 174.0;
pub const BOTTOM_ROW: f32 = 46.0;
pub const LEFT_SIDE: f32 = 92.0;
pub const SHORTCUTS: f32 = 68.0;
pub const COMPUTER: Vec2 = vec2(202.0, 150.0);

/// A Mac keyboard stays light and a PC keyboard dark in both themes.
struct Shades {
    alu: Color32,
    alu_edge: Color32,
    key: Color32,
    key_edge: Color32,
    key_text: Color32,
    mark_edge: Color32,
    pc: Color32,
    pc_edge: Color32,
    well: Color32,
    pc_key: Color32,
    pc_face: Color32,
    frame: Color32,
    stand: Color32,
    stand_edge: Color32,
    bar: Color32,
    bar_icon: Color32,
    window: Color32,
    window_bar: Color32,
    window_line: Color32,
    shell: Color32,
}

const LIGHT: Shades = Shades {
    alu: rgb(0xC6CBD3),
    alu_edge: rgb(0x989EA9),
    key: rgb(0xFFFFFF),
    key_edge: rgb(0x9EA4AF),
    key_text: rgb(0x5A606A),
    mark_edge: rgb(0x17429B),
    pc: rgb(0x3B3E45),
    pc_edge: rgb(0x1B1C1F),
    well: rgb(0x1F2125),
    pc_key: rgb(0x4A4E57),
    pc_face: rgb(0x666C78),
    frame: rgb(0x3B3E45),
    stand: rgb(0x989EA9),
    stand_edge: rgb(0x7D838E),
    bar: rgb(0xE6EEFD),
    bar_icon: rgb(0x7D9BD6),
    window: rgb(0xFFFFFF),
    window_bar: rgb(0xD5D8DD),
    window_line: rgb(0xB9BEC6),
    shell: rgb(0x1F2125),
};
const DARK: Shades = Shades {
    alu: rgb(0x8D939D),
    alu_edge: rgb(0x5D626B),
    key: rgb(0xECEEF1),
    key_edge: rgb(0x5D626B),
    key_text: rgb(0x4A4E57),
    mark_edge: rgb(0x143A88),
    pc: rgb(0x4A4E57),
    pc_edge: rgb(0x2D3035),
    well: rgb(0x17181A),
    pc_key: rgb(0x565B65),
    pc_face: rgb(0x737985),
    frame: rgb(0x5D626B),
    stand: rgb(0x8D939D),
    stand_edge: rgb(0x6A707A),
    bar: rgb(0x26344F),
    bar_icon: rgb(0x7FA8FF),
    window: rgb(0xECEEF1),
    window_bar: rgb(0xC6CBD3),
    window_line: rgb(0xA6ACB6),
    shell: rgb(0x17181A),
};
/// Highlighted keys and screens.
const BLUE: Color32 = rgb(0x2560D8);
const HILL: Color32 = rgb(0x5C8AEA);
const INK: Color32 = rgb(0x1A1C20);
const SHELL_BAR: Color32 = rgb(0x4A4E57);
const PALE: Color32 = rgb(0xECEEF1);
const RED: Color32 = rgb(0xFF9A91);
const YELLOW: Color32 = rgb(0xF2B95A);
const GREEN: Color32 = rgb(0x4CC27F);

/// Key pitch, gap between keys, gap between blocks; left edges of the three blocks.
const U: f32 = 24.0;
const GAP: f32 = 4.0;
const BLOCK: f32 = 13.0;
const MAIN: f32 = 13.0;
const NAV: f32 = MAIN + 15.0 * U - GAP + BLOCK;
const NUM: f32 = NAV + 3.0 * U - GAP + BLOCK;
/// First key, number of letter keys, last key.
const ROWS: [(f32, usize, f32); 4] = [(1.0, 12, 2.0), (1.5, 12, 1.5), (1.75, 11, 2.25), (2.25, 10, 2.75)];
/// First place and number of keys above the arrows, by row.
const NAV_ROWS: [(f32, usize); 4] = [(0.0, 3), (0.0, 3), (0.0, 0), (1.0, 1)];

/// Left edge and width of `n` letter keys from place `skip` on.
fn keys(x: f32, skip: f32, n: usize) -> impl Iterator<Item = (f32, f32)> {
    (0..n).map(move |i| (x + (skip + i as f32) * U, U - GAP))
}

fn letters((first, n, last): (f32, usize, f32)) -> impl Iterator<Item = (f32, f32)> {
    let ends = [(MAIN, first), (MAIN + (first + n as f32) * U, last)];
    let [a, b] = ends.map(|(x, w)| (x, w * U - GAP));
    [a].into_iter().chain(keys(MAIN, first, n)).chain([b])
}

/// Left edge and width of the keys in `keyboard`'s bottom row, filling `width`.
pub fn bottom_row(keyboard: Keyboard, width: f32, gap: f32) -> [(Key, f32, f32); 7] {
    let row = keyboard.bottom_row();
    let unit = (width - 6.0 * gap) / row.iter().map(|k| k.large).sum::<f32>();
    let mut x = 0.0;
    std::array::from_fn(|i| {
        let w = row[i].large * unit;
        x += w + gap;
        (row[i].key, x - w - gap, w)
    })
}

/// The print in the middle of a key.
pub fn paint_print(ui: &Ui, center: Pos2, print: Print, size: f32, color: Color32) {
    match print {
        Print::Text(t) => paint_symbol(ui, center, t, size, color),
        Print::Panes => {
            let pixel = 1.0 / ui.ctx().pixels_per_point();
            let whole = |v: f32| (v / pixel).round().max(1.0) * pixel;
            let (gap, pane) = (whole(size * 0.07), whole(size * 0.31));
            let from = center - Vec2::splat(pane + gap / 2.0);
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let at = from + vec2(x, y) * (pane + gap);
                ui.painter().rect_filled(Rect::from_min_size(at, Vec2::splat(pane)), 0.0, color);
            }
        }
    }
}

/// One stroke of a sign.
struct Line {
    closed: bool,
    points: Vec<(f32, f32)>,
}

/// The Mac signs, about 20 units wide around 0, 0. Fonts draw them too thin for keys this small.
fn sign(text: &str) -> Option<Vec<Line>> {
    const R: f32 = 3.4;
    const O: f32 = 3.2 + R;
    let open = |points: &[(f32, f32)]| Line { closed: false, points: points.to_vec() };
    let ring = |x: f32, y: f32, from: f32| {
        (0..=18).map(move |i| {
            let a = (from - i as f32 * 15.0).to_radians();
            (x + R * a.cos(), y + R * a.sin())
        })
    };
    Some(match text {
        "⌘" => {
            let rings = [(O, -O, 90.0), (O, O, 180.0), (-O, O, 270.0), (-O, -O, 360.0)];
            vec![Line {
                closed: true,
                points: rings.into_iter().flat_map(|(x, y, from)| ring(x, y, from)).collect(),
            }]
        }
        "⌥" => vec![
            open(&[(-10.0, -7.0), (-4.5, -7.0), (4.0, 7.0), (10.0, 7.0)]),
            open(&[(2.5, -7.0), (10.0, -7.0)]),
        ],
        "⌃" => vec![open(&[(-6.5, 4.0), (0.0, -4.0), (6.5, 4.0)])],
        "⇧" => {
            let half = [(0.0, -9.5), (9.5, 0.5), (4.5, 0.5), (4.5, 9.0)];
            let other = half[1..].iter().rev().map(|(x, y)| (-x, *y));
            vec![Line { closed: true, points: half.into_iter().chain(other).collect() }]
        }
        _ => return None,
    })
}

/// Paints one picture. `veil` is the color behind it if the picture is to step back.
pub struct Pen<'a> {
    pub ui: &'a Ui,
    pub at: Pos2,
    /// Points per unit.
    pub scale: f32,
    pub veil: Option<Color32>,
}

impl Pen<'_> {
    fn shades(&self) -> &'static Shades {
        if self.ui.visuals().dark_mode { &DARK } else { &LIGHT }
    }

    fn color(&self, c: Color32) -> Color32 {
        self.veil.map_or(c, |back| c.lerp_to_gamma(back, 0.25))
    }

    fn point(&self, (x, y): (f32, f32)) -> Pos2 {
        self.at + vec2(x, y) * self.scale
    }

    /// `r`: the corners from the top left on, clockwise.
    fn shape(&self, [x, y, w, h]: [f32; 4], r: [f32; 4], fill: Color32) {
        let [nw, ne, se, sw] = r.map(|r| (r * self.scale).round() as u8);
        let rect = Rect::from_min_size(self.point((x, y)), vec2(w, h) * self.scale);
        self.ui.painter().rect_filled(rect, CornerRadius { nw, ne, sw, se }, self.color(fill));
    }

    fn rect(&self, rect: [f32; 4], r: f32, fill: Color32) {
        self.shape(rect, [r; 4], fill);
    }

    fn circle(&self, at: (f32, f32), r: f32, fill: Color32) {
        self.ui.painter().circle_filled(self.point(at), r * self.scale, self.color(fill));
    }

    fn area(&self, points: &[(f32, f32)], fill: Color32) {
        let points = points.iter().map(|p| self.point(*p)).collect();
        self.ui.painter().add(Shape::convex_polygon(points, self.color(fill), Stroke::NONE));
    }

    fn line(&self, points: &[(f32, f32)], width: f32, color: Color32) {
        points.iter().for_each(|p| self.circle(*p, width / 2.0, color));
        let points = points.iter().map(|p| self.point(*p)).collect();
        self.ui.painter().add(Shape::line(points, Stroke::new(width * self.scale, self.color(color))));
    }

    fn print(&self, center: (f32, f32), print: Print, size: f32, color: Color32) {
        let (at, size, color) = (self.point(center), size * self.scale, self.color(color));
        let Some(lines) = (if let Print::Text(t) = print { sign(t) } else { None }) else {
            return paint_print(self.ui, at, print, size, color);
        };
        let (unit, stroke) = (size / 25.0, Stroke::new(size * 0.105, color));
        for Line { closed, points } in lines {
            let points = points.into_iter().map(|(x, y)| at + vec2(x, y) * unit).collect();
            let line = if closed { Shape::closed_line(points, stroke) } else { Shape::line(points, stroke) };
            self.ui.painter().add(line);
        }
    }

    /// The width of a word in this size.
    fn width(&self, word: &str, size: f32) -> f32 {
        let font = FontId::proportional(size * self.scale);
        self.ui.painter().layout_no_wrap(word.into(), font, Color32::WHITE).size().x / self.scale
    }

    /// `size`, or less for a word that would not fit into the `room` on its key.
    fn fitting(&self, print: Print, size: f32, room: f32) -> f32 {
        let Print::Text(word) = print else { return size };
        size * (room / self.width(word, size)).min(1.0)
    }

    /// One key; gives the color for its print. `r`: corners, `depth`: how far it stands out.
    fn key(&self, k: Keyboard, look: Look, rect: [f32; 4], r: f32, depth: f32) -> Color32 {
        let c = self.shades();
        let (face, side, ink) = match (look, k) {
            (Look::Shortcuts, _) => (BLUE, c.mark_edge, Color32::WHITE),
            // A guest among the other keys: dark on the light keyboard, light on the dark one.
            (Look::System, Keyboard::Mac) => (c.pc, c.pc_edge, Color32::WHITE),
            (Look::System, Keyboard::Windows) => (c.key, c.key_edge, c.key_text),
            (Look::Own, Keyboard::Mac) => (c.key, c.key_edge, c.key_text),
            (Look::Own, Keyboard::Windows) => (c.pc_face, c.pc_key, Color32::WHITE),
        };
        let [x, y, w, h] = rect;
        match k {
            Keyboard::Mac => {
                self.rect([x, y + depth, w, h], r, side);
                self.rect(rect, r, face);
            }
            Keyboard::Windows => {
                self.rect(rect, r, side);
                self.rect([x + 2.0, y + 1.0, w - 4.0, h - depth - 1.0], (r - 1.0).max(1.0), face);
            }
        }
        ink
    }

    /// The bottom row and Caps Lock have a face of their own.
    fn printed(&self, k: Keyboard, face: Face, rect: [f32; 4], print: bool) {
        let mac = k == Keyboard::Mac;
        let ink = self.key(k, face.look, rect, if mac { 4.0 } else { 3.0 }, if mac { 2.0 } else { 5.0 });
        if print {
            let [x, y, w, h] = rect;
            let center = (x + w / 2.0, y + h / 2.0 - if mac { 0.0 } else { 2.0 });
            let size = self.fitting(face.print, if mac { 25.0 } else { 19.0 }, w - 4.0);
            self.print(center, face.print, size, ink);
        }
    }

    /// A whole keyboard. `face`: what the keys of the bottom row and Caps Lock look like.
    pub fn keyboard(&self, k: Keyboard, face: &dyn Fn(Key) -> Face) {
        let c = self.shades();
        let mac = k == Keyboard::Mac;
        let (r, depth) = if mac { (4.0, 2.0) } else { (3.0, 5.0) };
        let plain = |x: f32, y: f32, w: f32, h: f32| {
            self.key(k, Look::Own, [x, y, w, h], r, depth);
        };
        let (top, h, last) = if mac { (13.0, 19.0, 32.0) } else { (15.0, 19.0, 31.0) };
        let tall = h + GAP + last;
        let (edge, body, corner) = if mac { (c.alu_edge, c.alu, 15.0) } else { (c.pc_edge, c.pc, 8.0) };
        self.rect([1.0, 5.0, WIDE - 2.0, 168.0], corner, edge);
        self.rect([1.0, 1.0, WIDE - 2.0, 168.0], corner, body);

        // The row of F keys.
        let y = if mac { 13.0 } else { 11.0 };
        let mut under = y + top + GAP;
        if mac {
            for (x, w) in letters((1.5, 12, 1.5)).chain(keys(NAV, 0.0, 3)).chain(keys(NUM, 0.0, 4)) {
                self.key(k, Look::Own, [x, y, w, top], 3.0, depth);
            }
        } else {
            under = y + top + 13.0;
            let well = |x: f32, y: f32, units: f32, h: f32| {
                self.rect([x - 3.0, y - 3.0, units * U - GAP + 6.0, h + 6.0], 4.0, c.well);
            };
            let groups = [(0.0, 1), (2.0, 4), (6.5, 4), (11.0, 4)];
            groups.iter().for_each(|(skip, n)| well(MAIN + skip * U, y, *n as f32, top));
            well(NAV, y, 3.0, top);
            let up = under + 3.0 * (h + GAP);
            well(MAIN, under, 15.0, 4.0 * (h + GAP) + last);
            well(NAV, under, 3.0, 2.0 * h + GAP);
            well(NAV + U, up, 1.0, h + GAP);
            well(NAV, up + h + GAP, 3.0, last);
            well(NUM, under, 4.0, 4.0 * (h + GAP) + last);
            for (x, w) in groups.iter().flat_map(|(skip, n)| keys(MAIN, *skip, *n)).chain(keys(NAV, 0.0, 3)) {
                self.key(k, Look::Own, [x, y, w, top], r, 3.0);
            }
            for i in 0..3 {
                let lamp = if i == 0 { GREEN } else { c.pc_face };
                self.circle((NUM + 26.0 + i as f32 * 20.0, y + top / 2.0), 2.5, lamp);
            }
        }

        // Numbers and letters, the keys above the arrows, the number pad.
        for (i, row) in ROWS.into_iter().enumerate() {
            let y = under + i as f32 * (h + GAP);
            let caps = face(Key::CapsLock);
            for (n, (x, w)) in letters(row).enumerate() {
                match (i, n) {
                    (2, 0) => self.printed(k, caps, [x, y, w, h], caps.look != Look::Own),
                    _ => plain(x, y, w, h),
                }
            }
            // Two keys of the number pad are two rows high: Enter, and + on a PC.
            let pad = if i == 0 || (mac && i < 3) { 4 } else { 3 };
            for (x, w) in keys(NAV, NAV_ROWS[i].0, NAV_ROWS[i].1).chain(keys(NUM, 0.0, pad)) {
                plain(x, y, w, h);
            }
            let right = NUM + 3.0 * U;
            match i {
                1 if !mac => plain(right, y, U - GAP, 2.0 * h + GAP),
                3 => plain(right, y, U - GAP, tall),
                _ => {}
            }
        }

        // The row with the space bar.
        let y = under + 4.0 * (h + GAP);
        let mut x = MAIN;
        for b in k.bottom_row() {
            let w = b.small * U - GAP;
            match b.key {
                Key::Space => plain(x, y, w, last),
                key => self.printed(k, face(key), [x, y, w, last], true),
            }
            x += b.small * U;
        }
        keys(NAV, 0.0, 3).for_each(|(x, w)| plain(x, y, w, last));
        plain(NUM, y, 2.0 * U - GAP, last);
        plain(NUM + 2.0 * U, y, U - GAP, last);
    }

    /// A key that lies on the card, `h` high with its edge.
    fn cap(&self, k: Keyboard, look: Look, x: f32, w: f32, h: f32) -> Color32 {
        if k == Keyboard::Windows {
            return self.key(k, look, [x, 1.0, w, h - 2.0], 7.0, 7.0);
        }
        if look == Look::Own {
            // White keys need an outline on a light card.
            self.rect([x - 1.0, 0.0, w + 2.0, h - 1.0], 9.0, self.shades().key_edge);
        }
        self.key(k, look, [x, 1.0, w, h - 6.0], 8.0, 4.0)
    }

    /// The keys up to the space bar: what is printed on each and, larger, what it stands for. The one
    /// with `true` stands out.
    pub fn left_side(&self, k: Keyboard, stands_for: &dyn Fn(Key) -> (Print, bool)) {
        let mut x = 1.0;
        for b in k.bottom_row() {
            if b.key == Key::Space {
                self.cap(k, Look::Own, x, WIDE - 1.0 - x, LEFT_SIDE);
                break;
            }
            let w = b.large * 100.0;
            let (print, marked) = stands_for(b.key);
            let ink = self.cap(k, if marked { Look::Shortcuts } else { Look::Own }, x, w, LEFT_SIDE);
            self.print((x + w / 2.0, 23.0), k.print(b.key), 21.0, ink);
            self.print((x + w / 2.0, 58.0), print, 36.0, ink);
            x += w + 8.0;
        }
    }

    /// Only the row with the space bar.
    pub fn bottom_row(&self, k: Keyboard, face: &dyn Fn(Key) -> Face) {
        let mac = k == Keyboard::Mac;
        for (key, x, w) in bottom_row(k, WIDE - 2.0, 8.0) {
            let (x, face) = (x + 1.0, if key == Key::Space { k.plain(key) } else { face(key) });
            let ink = self.cap(k, face.look, x, w, BOTTOM_ROW);
            if key != Key::Space {
                let size = self.fitting(face.print, if mac { 27.0 } else { 23.0 }, w - 8.0);
                self.print((x + w / 2.0, 21.0 - if mac { 0.0 } else { 1.0 }), face.print, size, ink);
            }
        }
    }

    /// Three shortcuts everyone with these habits knows.
    pub fn shortcuts(&self, habits: Convention) {
        use Print::{Panes, Text};
        let groups: [&[(Print, f32)]; 3] = match habits {
            Convention::Mac => [
                &[(Text("⌘"), 62.0), (Text("C"), 60.0)],
                &[(Text("⌘"), 62.0), (Text("tab"), 82.0)],
                &[(Text("⇧"), 62.0), (Text("⌘"), 62.0), (Text("4"), 60.0)],
            ],
            Convention::Win => [
                &[(Text("Ctrl"), 78.0), (Text("C"), 54.0)],
                &[(Text("Alt"), 66.0), (Text("Tab"), 78.0)],
                &[(Panes, 54.0), (Text("Shift"), 88.0), (Text("S"), 54.0)],
            ],
        };
        let c = self.shades();
        let caps: f32 = groups.iter().copied().flatten().map(|k| k.1 + 8.0).sum();
        let between = (WIDE - 2.0 - caps + 3.0 * 8.0) / 2.0 - 8.0;
        let mut x = 1.0;
        for g in groups {
            for (print, w) in g {
                let center = x + w / 2.0;
                if habits == Convention::Mac {
                    self.rect([x - 1.0, 0.0, w + 2.0, 67.0], 12.0, c.key_edge);
                    self.key(Keyboard::Mac, Look::Own, [x, 1.0, *w, 60.0], 11.0, 5.0);
                    self.print((center, 31.0), *print, 34.0, INK);
                } else {
                    self.rect([x, 1.0, *w, 66.0], 9.0, c.pc_key);
                    self.rect([x + 5.0, 3.0, w - 10.0, 52.0], 6.0, c.pc_face);
                    self.print((center, 29.0), *print, 28.0, Color32::WHITE);
                }
                x += w + 8.0;
            }
            x += between;
        }
    }

    pub fn computer(&self, os: Os) {
        // The drawings start at 3, 3.
        let at = self.at - Vec2::splat(3.0 * self.scale);
        let pen = Pen { at, ..*self };
        match os {
            Os::Windows => pen.windows_computer(),
            Os::Macos => pen.mac_computer(),
            Os::Linux => pen.linux_computer(),
        }
    }

    fn monitor(&self, screen: Color32) {
        let c = self.shades();
        self.area(&[(88.0, 118.0), (120.0, 118.0), (124.0, 146.0), (84.0, 146.0)], c.stand_edge);
        self.rect([62.0, 144.0, 84.0, 8.0], 4.0, c.stand);
        self.rect([4.0, 4.0, 200.0, 124.0], 9.0, c.frame);
        self.rect([10.0, 10.0, 188.0, 112.0], 4.0, screen);
    }

    fn windows_computer(&self) {
        let c = self.shades();
        self.monitor(BLUE);
        self.print((104.0, 58.0), Print::Panes, 76.0, Color32::WHITE);
        self.shape([10.0, 104.0, 188.0, 18.0], [0.0, 0.0, 4.0, 4.0], c.bar);
        self.print((77.0, 113.0), Print::Panes, 14.0, palette(self.ui).accent);
        for i in 0..3 {
            self.rect([90.0 + i as f32 * 16.0, 108.0, 10.0, 10.0], 2.5, c.bar_icon);
        }
    }

    fn mac_computer(&self) {
        let c = self.shades();
        self.area(&[(84.0, 124.0), (124.0, 124.0), (129.0, 147.0), (79.0, 147.0)], c.stand_edge);
        self.rect([68.0, 145.0, 72.0, 7.0], 3.5, c.stand);
        self.rect([4.0, 4.0, 200.0, 126.0], 10.0, c.alu_edge);
        self.rect([5.0, 5.0, 198.0, 124.0], 9.0, c.alu);
        self.rect([11.0, 11.0, 186.0, 96.0], 3.0, BLUE);
        self.hill();
        self.shape([11.0, 11.0, 186.0, 7.0], [3.0, 3.0, 0.0, 0.0], c.bar);
        self.rect([52.0, 26.0, 104.0, 58.0], 6.0, c.window);
        self.shape([52.0, 26.0, 104.0, 15.0], [6.0, 6.0, 0.0, 0.0], c.window_bar);
        for (i, color) in [RED, YELLOW, GREEN].into_iter().enumerate() {
            self.circle((62.0 + i as f32 * 12.0, 33.5), 4.0, color);
        }
        for (y, w) in [(51.0, 76.0), (61.0, 60.0), (71.0, 68.0)] {
            self.rect([62.0, y, w, 4.0], 2.0, c.window_line);
        }
        self.rect([56.0, 90.0, 96.0, 14.0], 5.0, c.bar);
        let p = palette(self.ui);
        for (i, color) in [p.accent, YELLOW, GREEN, c.bar_icon, RED, p.soft].into_iter().enumerate() {
            self.rect([62.0 + i as f32 * 14.4, 92.5, 9.0, 9.0], 2.5, color);
        }
    }

    /// The landscape on the Mac's screen: strips from its outline down to the edge of the screen.
    fn hill(&self) {
        let curves = [
            [(11.0, 86.0), (50.0, 58.0), (92.0, 62.0), (122.0, 78.0)],
            [(122.0, 78.0), (148.0, 92.0), (176.0, 88.0), (197.0, 70.0)],
        ];
        let at = |c: &[(f32, f32); 4], t: f32| {
            let s = 1.0 - t;
            let b = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
            let sum = |f: fn(&(f32, f32)) -> f32| c.iter().zip(b).map(|(p, b)| f(p) * b).sum::<f32>();
            (sum(|p| p.0), sum(|p| p.1))
        };
        let top: Vec<Pos2> =
            curves.iter().flat_map(|c| (0..=12).map(move |i| self.point(at(c, i as f32 / 12.0)))).collect();
        let (color, bottom) = (self.color(HILL), self.point((0.0, 104.0)).y);
        let mut mesh = Mesh::default();
        for (i, p) in top.iter().enumerate() {
            mesh.colored_vertex(*p, color);
            mesh.colored_vertex(pos2(p.x, bottom), color);
            if i > 0 {
                let v = 2 * i as u32;
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v, v + 1);
            }
        }
        self.ui.painter().add(Shape::mesh(mesh));
        // Its edge, smooth.
        self.ui.painter().add(Shape::line(top, Stroke::new(1.0, color)));
        self.shape([11.0, 103.0, 186.0, 4.0], [0.0, 0.0, 3.0, 3.0], HILL);
    }

    fn linux_computer(&self) {
        self.monitor(self.shades().shell);
        self.shape([10.0, 10.0, 188.0, 14.0], [4.0, 4.0, 0.0, 0.0], SHELL_BAR);
        self.line(&[(32.0, 44.0), (54.0, 62.0), (32.0, 80.0)], 7.0, GREEN);
        self.line(&[(66.0, 82.0), (98.0, 82.0)], 7.0, PALE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    /// "Super" is longer than its key on a Mac keyboard. What fits stays as large as the signs beside it.
    #[test]
    fn a_word_never_leaves_its_key() {
        let _ = Harness::builder().with_context_setup(crate::theme::install).build_ui(|ui| {
            let pen = Pen { ui, at: Pos2::ZERO, scale: 0.5, veil: None };
            for (word, room) in [("Super", 38.0), ("Super", 20.0)] {
                let size = pen.fitting(Print::Text(word), 25.0, room);
                let width = pen.width(word, size);
                assert!(width <= room && width > room * 0.85, "{word}: {width} of {room} at {size}");
            }
            for (print, size, room) in [("⌘", 25.0, 38.0), ("Ctrl", 19.0, 50.0), ("Alt", 19.0, 34.0)] {
                assert_eq!(pen.fitting(Print::Text(print), size, room), size, "{print}");
            }
            assert_eq!(pen.fitting(Print::Panes, 19.0, 34.0), 19.0);
        });
    }
}
