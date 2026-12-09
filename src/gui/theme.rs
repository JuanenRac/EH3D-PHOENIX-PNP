// =============================================================================
// EH3D-PHOENIX-PNP - src/gui/theme.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - the colours of the window.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
//! The themes of the window: data, without any drawing. The default is the dark look of the family with the green of this program; the words of the
//! panels take the same colours as the shared look.

/// A colour as red, green and blue.
pub type Rgb = (u8, u8, u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    Phoenix,
    Light,
    Contrast,
}

/// The colours of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: Rgb,
    pub panel: Rgb,
    pub raised: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
    pub accent2: Rgb,
    pub ok: Rgb,
    pub warn: Rgb,
    pub danger: Rgb,
    pub board: Rgb,
    pub grid: Rgb,
    pub feeder: Rgb,
    pub path: Rgb,
    pub dark: bool,
}

/// The relative luminance of a colour, as the guidelines of contrast define it.
fn luminance(c: Rgb) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// The contrast of two colours, from 1 (the same) to 21 (black on white).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The colour of words written on a filled button: black or white, whichever is read better.
pub fn ink_on(fill: Rgb) -> Rgb {
    let (black, white) = ((0, 0, 0), (0xff, 0xff, 0xff));
    if contrast(fill, black) > contrast(fill, white) {
        black
    } else {
        white
    }
}

impl ThemeId {
    pub const ALL: [ThemeId; 3] = [ThemeId::Phoenix, ThemeId::Light, ThemeId::Contrast];

    /// The word of the configuration file (`gui_theme = phoenix`).
    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Phoenix => "phoenix",
            ThemeId::Light => "light",
            ThemeId::Contrast => "contrast",
        }
    }

    /// The theme a word names, without regard to case.
    pub fn from_key(text: &str) -> Option<ThemeId> {
        let t = text.trim().to_ascii_lowercase();
        ThemeId::ALL.into_iter().find(|id| id.key() == t)
    }

    pub fn palette(self) -> Palette {
        match self {
            ThemeId::Phoenix => Palette {
                background: (0x1e, 0x20, 0x24),
                panel: (0x25, 0x27, 0x2c),
                raised: (0x2c, 0x2f, 0x35),
                line: (0x3a, 0x3e, 0x46),
                text: (0xe4, 0xe6, 0xea),
                dim: (0x9e, 0xa4, 0xae),
                accent: (0x3f, 0xd6, 0x8c),
                accent2: (0x8f, 0xe8, 0xb4),
                ok: (0x6f, 0xcf, 0x7a),
                warn: (0xf2, 0xb5, 0x44),
                danger: (0xff, 0x7a, 0x7a),
                board: (0x10, 0x3a, 0x2a),
                grid: (0x18, 0x36, 0x2a),
                feeder: (0x4c, 0xc9, 0xf0),
                path: (0xff, 0xb0, 0x00),
                dark: true,
            },
            ThemeId::Light => Palette {
                background: (0xf7, 0xf8, 0xfa),
                panel: (0xff, 0xff, 0xff),
                raised: (0xec, 0xee, 0xf2),
                line: (0xc9, 0xcd, 0xd6),
                text: (0x1d, 0x20, 0x26),
                dim: (0x50, 0x57, 0x62),
                accent: (0x0a, 0x72, 0x50),
                accent2: (0x0a, 0x68, 0x48),
                ok: (0x17, 0x6a, 0x2c),
                warn: (0x7c, 0x50, 0x00),
                danger: (0xa8, 0x1f, 0x19),
                board: (0xd3, 0xe8, 0xdb),
                grid: (0xd6, 0xe2, 0xdb),
                feeder: (0x1a, 0x6f, 0xa8),
                path: (0xb3, 0x6b, 0x00),
                dark: false,
            },
            ThemeId::Contrast => Palette {
                background: (0x00, 0x00, 0x00),
                panel: (0x00, 0x00, 0x00),
                raised: (0x1a, 0x1a, 0x1a),
                line: (0xff, 0xff, 0xff),
                text: (0xff, 0xff, 0xff),
                dim: (0xc8, 0xc8, 0xc8),
                accent: (0x00, 0xff, 0x7f),
                accent2: (0xff, 0xff, 0x00),
                ok: (0x00, 0xff, 0x00),
                warn: (0xff, 0xd0, 0x00),
                danger: (0xff, 0x40, 0x40),
                board: (0x00, 0x30, 0x18),
                grid: (0x40, 0x40, 0x40),
                feeder: (0x00, 0xd0, 0xff),
                path: (0xff, 0xff, 0x00),
                dark: true,
            },
        }
    }

    /// The word of the theme in the window.
    pub fn text(self) -> super::texts::Text {
        match self {
            ThemeId::Phoenix => super::texts::Text::ThemePhoenix,
            ThemeId::Light => super::texts::Text::ThemeLight,
            ThemeId::Contrast => super::texts::Text::ThemeContrast,
        }
    }
}
