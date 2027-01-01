//! Curated TrueColor themes and color interpolation helpers.

use ratatui::style::Color;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub id: &'static str,
    pub label: &'static str,
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub hover: Color,
    pub border: Color,
    pub accent: Color,
    pub accent2: Color,
    pub text: Color,
    pub muted: Color,
    pub warn: Color,
    pub danger: Color,
}

pub const THEMES: [Theme; 5] = [
    Theme {
        id: "obsidian",
        label: "Obsidian",
        bg: Color::Rgb(9, 12, 18),
        surface: Color::Rgb(16, 21, 32),
        surface2: Color::Rgb(23, 31, 47),
        hover: Color::Rgb(29, 41, 64),
        border: Color::Rgb(38, 50, 72),
        accent: Color::Rgb(52, 211, 153),
        accent2: Color::Rgb(129, 140, 248),
        text: Color::Rgb(238, 242, 255),
        muted: Color::Rgb(139, 150, 176),
        warn: Color::Rgb(251, 191, 36),
        danger: Color::Rgb(251, 113, 133),
    },
    Theme {
        id: "aurora",
        label: "Aurora",
        bg: Color::Rgb(9, 7, 20),
        surface: Color::Rgb(18, 13, 38),
        surface2: Color::Rgb(28, 21, 56),
        hover: Color::Rgb(38, 28, 75),
        border: Color::Rgb(54, 40, 102),
        accent: Color::Rgb(56, 189, 248),
        accent2: Color::Rgb(232, 121, 249),
        text: Color::Rgb(245, 243, 255),
        muted: Color::Rgb(157, 147, 196),
        warn: Color::Rgb(252, 211, 77),
        danger: Color::Rgb(251, 113, 133),
    },
    Theme {
        id: "matrix",
        label: "Matrix",
        bg: Color::Rgb(3, 7, 4),
        surface: Color::Rgb(7, 17, 9),
        surface2: Color::Rgb(12, 29, 16),
        hover: Color::Rgb(19, 44, 25),
        border: Color::Rgb(25, 64, 34),
        accent: Color::Rgb(34, 197, 94),
        accent2: Color::Rgb(74, 222, 128),
        text: Color::Rgb(220, 252, 231),
        muted: Color::Rgb(93, 140, 106),
        warn: Color::Rgb(163, 230, 53),
        danger: Color::Rgb(248, 113, 113),
    },
    Theme {
        id: "nord",
        label: "Nord",
        bg: Color::Rgb(30, 36, 48),
        surface: Color::Rgb(37, 44, 59),
        surface2: Color::Rgb(46, 54, 71),
        hover: Color::Rgb(54, 64, 84),
        border: Color::Rgb(65, 76, 99),
        accent: Color::Rgb(136, 192, 208),
        accent2: Color::Rgb(180, 142, 173),
        text: Color::Rgb(236, 239, 244),
        muted: Color::Rgb(154, 166, 191),
        warn: Color::Rgb(235, 203, 139),
        danger: Color::Rgb(191, 97, 106),
    },
    Theme {
        id: "amber",
        label: "Amber",
        bg: Color::Rgb(14, 10, 4),
        surface: Color::Rgb(23, 17, 7),
        surface2: Color::Rgb(34, 25, 10),
        hover: Color::Rgb(46, 34, 13),
        border: Color::Rgb(66, 48, 21),
        accent: Color::Rgb(245, 158, 11),
        accent2: Color::Rgb(251, 191, 36),
        text: Color::Rgb(254, 243, 199),
        muted: Color::Rgb(161, 131, 82),
        warn: Color::Rgb(252, 211, 77),
        danger: Color::Rgb(248, 113, 113),
    },
];

pub const WHITE: Color = Color::Rgb(255, 255, 255);
pub const INK_DARK: Color = Color::Rgb(9, 12, 18);

pub fn theme_index(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}

pub fn color_rgb(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (238, 242, 255),
    }
}

pub fn lerp_rgb(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let (r1, g1, b1) = color_rgb(a);
    let (r2, g2, b2) = color_rgb(b);
    let lerp = |x: u8, y: u8| -> u8 {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::Rgb(lerp(r1, r2), lerp(g1, g2), lerp(b1, b2))
}

const AVATAR_PALETTE: [Color; 7] = [
    Color::Rgb(52, 211, 153),
    Color::Rgb(129, 140, 248),
    Color::Rgb(56, 189, 248),
    Color::Rgb(244, 114, 182),
    Color::Rgb(251, 191, 36),
    Color::Rgb(167, 139, 250),
    Color::Rgb(45, 212, 191),
];

pub fn avatar_color(seed: &str) -> Color {
    let mut hash: u32 = 2166136261;
    for b in seed.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    AVATAR_PALETTE[(hash as usize) % AVATAR_PALETTE.len()]
}
