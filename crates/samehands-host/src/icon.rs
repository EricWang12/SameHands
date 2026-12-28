//! The app's picture, and how the tray shows with it what the engine is doing (design §7.1).

/// Same Hands' icon for the programs, the Start menu, its windows and the tray. To change it, replace this
/// one file; its 32- and 64-pixel pictures must not be compressed. It was made from the two .svg files
/// beside it: icon.svg from 40 pixels up, icon-small.svg below, with lines a little thicker per step.
pub const ICON_FILE: &[u8] = include_bytes!("../../../assets/samehands.ico");

/// The size of the tray icon.
pub const TRAY_SIZE: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconState {
    Active,
    Paused,
    Inactive,
    Shadow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Badge {
    None,
    Warning,
    Error,
}

/// The 64-pixel picture of the icon as RGBA pixels, for windows of our own.
pub fn app_icon() -> (Vec<u8>, usize) {
    const SIZE: usize = 64;
    let mut px = picture(SIZE);
    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
    (px, SIZE)
}

/// One picture of the icon as BGRA pixels (what Windows wants), from the top row down.
pub fn picture(size: usize) -> Vec<u8> {
    let entry = pictures().find(|e| e[0] as usize == size).expect("a picture of this size");
    let at = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    // A bitmap header of 40 bytes, then the rows from the bottom up.
    ICON_FILE[at + 40..][..4 * size * size].chunks(4 * size).rev().flatten().copied().collect()
}

/// The entries of the icon file, 16 bytes each.
pub fn pictures() -> impl Iterator<Item = &'static [u8; 16]> {
    ICON_FILE[6..].as_chunks().0.iter().take(ICON_FILE[4] as usize)
}

/// The tray icon as BGRA pixels: the picture in its own colors while Same Hands works, in the one color of
/// the state otherwise, and a dot in the lower right corner for a problem.
///
/// `size` = 32 or 64.
pub fn draw(state: IconState, badge: Badge, size: usize) -> Vec<u8> {
    let tint = match state {
        IconState::Active => None,
        IconState::Paused => Some([0x87, 0x7F, 0x7A]),
        IconState::Inactive => Some([0x1F, 0x7A, 0xE0]),
        IconState::Shadow => Some([0x27, 0xA2, 0xC9]),
    };
    let dot = match badge {
        Badge::None => None,
        Badge::Warning => Some([0x00, 0xB7, 0xF5]),
        Badge::Error => Some([0x35, 0x39, 0xE5]),
    };
    let mut px = picture(size);
    let scale = size as f32 / 32.0;
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mix = |p: &mut [u8; 4], color: [u8; 3], part: f32| {
            for (c, to) in p.iter_mut().zip(color) {
                *c = (*c as f32 * (1.0 - part) + to as f32 * part).round() as u8;
            }
        };
        if let Some(tint) = tint {
            // The strong colors of the picture take the tint, its light ones stay light.
            let strength = 1.0 - *p[..3].iter().min().unwrap() as f32 / 255.0;
            p[..3].fill(255);
            mix(p, tint, strength);
        }
        if let Some(dot) = dot {
            let (x, y) = ((i % size) as f32 + 0.5, (i / size) as f32 + 0.5);
            let part = (6.5 * scale - (x - 26.0 * scale).hypot(y - 26.0 * scale)).clamp(0.0, 1.0);
            mix(p, dot, part);
            p[3] = p[3].max((part * 255.0) as u8);
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_icon_is_upright_and_not_compressed() {
        let (px, size) = app_icon();
        assert_eq!(px.len(), 4 * size * size);
        assert_eq!(px[3], 0, "corner is transparent");
        assert_eq!(px[(size / 2 * size + 8) * 4 + 3], 255, "the picture is where it should be");
    }

    /// In color it works; in one color it does not, and the color says why.
    #[test]
    fn the_tray_shows_the_picture_in_color_only_while_it_works() {
        let at = |px: &[u8], x: usize, y: usize| px[(y * TRAY_SIZE + x) * 4..][..4].to_vec();
        let active = draw(IconState::Active, Badge::None, TRAY_SIZE);
        assert!(active == picture(TRAY_SIZE), "its own colors");
        assert_eq!(at(&active, 0, 0)[3], 0, "corner is transparent");
        let others = [IconState::Paused, IconState::Inactive, IconState::Shadow];
        let drawn = others.map(|s| draw(s, Badge::None, TRAY_SIZE));
        for (state, px) in others.iter().zip(&drawn) {
            assert!(px != &active, "{state:?}");
            assert!(px.iter().skip(3).step_by(4).eq(active.iter().skip(3).step_by(4)), "same shape");
        }
        let gray = |p: &[u8]| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() < 16;
        assert!(drawn[0].as_chunks::<4>().0.iter().all(|p| p[3] == 0 || gray(p)), "paused is gray");
        assert!(!drawn[1].as_chunks::<4>().0.iter().all(|p| p[3] == 0 || gray(p)));
        assert!(drawn[1] != drawn[2]);
    }

    #[test]
    fn a_badge_sits_in_the_lower_right_corner_in_every_state() {
        for state in [IconState::Active, IconState::Paused, IconState::Inactive, IconState::Shadow] {
            for (badge, bgra) in
                [(Badge::Warning, [0x00, 0xB7, 0xF5, 255]), (Badge::Error, [0x35, 0x39, 0xE5, 255])]
            {
                let (plain, px) = (draw(state, Badge::None, TRAY_SIZE), draw(state, badge, TRAY_SIZE));
                assert_eq!(px[(26 * TRAY_SIZE + 26) * 4..][..4], bgra);
                assert!(px[..16 * TRAY_SIZE * 4] == plain[..16 * TRAY_SIZE * 4], "the upper half stays");
            }
        }
    }

    #[test]
    fn the_large_picture_has_the_same_badge() {
        let px = draw(IconState::Active, Badge::Error, 64);
        assert_eq!(px.len(), 4 * 64 * 64);
        assert_eq!(px[(52 * 64 + 52) * 4..][..4], [0x35, 0x39, 0xE5, 255]);
        assert!(px[..32 * 64 * 4] == picture(64)[..32 * 64 * 4]);
    }
}
