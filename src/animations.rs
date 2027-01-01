//! Smooth 30–60 FPS procedural TrueColor terminal animations.

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::{lerp_rgb, Theme, WHITE};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const WAVE: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const FRAC: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];
const STARS: [char; 6] = ['·', '∙', '˚', '✧', '✦', '∘'];
const TYPING: [char; 8] = ['⠁', '⠂', '⠄', '⡀', '⢀', '⠠', '⠐', '⠈'];

const WORDMARK: [&str; 6] = [
    "██████╗ ██╗   ██╗███████╗██╗   ██╗ █████╗ ",
    "██╔══██╗██║   ██║██╔════╝╚██╗ ██╔╝██╔══██╗",
    "██████╔╝██║   ██║███████╗ ╚████╔╝ ███████║",
    "██╔══██╗██║   ██║╚════██║  ╚██╔╝  ██╔══██║",
    "██████╔╝╚██████╔╝███████║   ██║   ██║  ██║",
    "╚═════╝  ╚═════╝ ╚══════╝   ╚═╝   ╚═╝  ╚═╝",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerState {
    Idle,
    Scanning,
    Browser,
    Success,
    Error,
}

fn cat_rows(frame: u64, state: BannerState) -> [String; 6] {
    let blink = matches!(frame % 90, 82..=86);
    let twitch = matches!(frame % 70, 35..=37);
    let tail_idx = ((((frame as f32) * 0.11).sin() + 1.0) * 1.49) as usize;
    let tail = ["~╮", "─╮", "╭~"][tail_idx.min(2)];
    let sp = ["✦", "✧", "˚", "·"][((frame / 10) as usize) % 4];
    let ear_l = if twitch { "╱▁" } else { "╱╲" };
    let ear_r = "╱╲";

    let (eyes, top) = match state {
        BannerState::Success => ("^ ω ^", format!("  {sp}   {ear_l}  {ear_r}   {sp}")),
        BannerState::Error => ("o . o", format!("  !   {ear_l}  {ear_r}   !")),
        BannerState::Browser => (
            if blink { "─ ‿ ─" } else { "◉ ‿ ◉" },
            format!("  {sp}   {ear_l}  {ear_r}  ◎"),
        ),
        BannerState::Scanning => (
            if blink { "─ ‿ ─" } else { "◈ ‿ ◈" },
            format!("  ∘   {ear_l}  {ear_r}   {sp}"),
        ),
        BannerState::Idle => (
            if blink { "─ ω ─" } else { "● ω ●" },
            format!("  {sp}   {ear_l}  {ear_r}   "),
        ),
    };

    [
        format!("{top:<17}"),
        format!("     (  {eyes}  )  "),
        "    ╭┤   ═   ├╮  ".to_string(),
        format!("   {tail}│  Busya  │  "),
        "     ╰─┴───┴─╯   ".to_string(),
        "     ··  ·  ··   ".to_string(),
    ]
}

pub fn render_aurora_banner(
    frame: u64,
    width: u16,
    theme: &Theme,
    state: BannerState,
) -> Vec<Line<'static>> {
    let w = (width as usize).max(58);
    let (primary, secondary) = match state {
        BannerState::Success => (theme.accent, WHITE),
        BannerState::Error => (theme.danger, theme.warn),
        BannerState::Browser => (theme.accent2, theme.accent),
        _ => (theme.accent, theme.accent2),
    };

    let cat = cat_rows(frame, state);
    let word_w = WORDMARK[0].chars().count();
    let cat_w = 17usize;
    let gap = w.saturating_sub(cat_w + word_w + 2) / 2;
    let f = frame as f32;
    let sweep = (f * 0.85) % ((word_w as f32) + 28.0) - 14.0;

    let mut lines = Vec::with_capacity(7);

    for (row_idx, cat_line) in cat.iter().enumerate() {
        let mut spans: Vec<Span<'static>> = Vec::with_capacity(w / 2);

        // Animated cat mascot
        let cat_t = ((f * 0.08 + (row_idx as f32) * 0.45).sin() + 1.0) * 0.5;
        let cat_col = lerp_rgb(primary, secondary, cat_t);
        for (ci, ch) in cat_line.chars().enumerate() {
            let st = match ch {
                '✦' | '✧' | '˚' | '◎' => {
                    let g = ((f * 0.2 + ci as f32).sin() + 1.0) * 0.5;
                    Style::default()
                        .fg(lerp_rgb(theme.warn, WHITE, g))
                        .add_modifier(Modifier::BOLD)
                }
                '●' | '◉' | '◈' | '^' => {
                    Style::default().fg(WHITE).add_modifier(Modifier::BOLD)
                }
                'ω' | '‿' => Style::default().fg(primary).add_modifier(Modifier::BOLD),
                _ => Style::default().fg(cat_col),
            };
            spans.push(Span::styled(ch.to_string(), st));
        }

        // Parallax starfield gap
        for gx in 0..gap {
            let seed = (gx * 37 + row_idx * 91 + (frame as usize / 8)) % 29;
            if seed == 0 {
                let ch = STARS[(gx + frame as usize / 6) % STARS.len()];
                let g = ((f * 0.14 + gx as f32 + row_idx as f32).sin() + 1.0) * 0.5;
                spans.push(Span::styled(
                    ch.to_string(),
                    Style::default().fg(lerp_rgb(theme.muted, WHITE, g)),
                ));
            } else {
                spans.push(Span::raw(" "));
            }
        }

        // Shimmering wordmark
        for (wx, ch) in WORDMARK[row_idx].chars().enumerate() {
            if ch == ' ' {
                spans.push(Span::raw(" "));
                continue;
            }
            let grad = (wx as f32) / ((word_w - 1).max(1) as f32);
            let base = lerp_rgb(primary, secondary, grad);
            let dist = ((wx as f32) + (row_idx as f32) * 1.8 - sweep).abs();
            if dist < 4.5 {
                let shine = 1.0 - dist / 4.5;
                spans.push(Span::styled(
                    ch.to_string(),
                    Style::default()
                        .fg(lerp_rgb(base, WHITE, shine * 0.85))
                        .add_modifier(Modifier::BOLD),
                ));
            } else if ch == '█' {
                spans.push(Span::styled(
                    ch.to_string(),
                    Style::default().fg(base).add_modifier(Modifier::BOLD),
                ));
            } else {
                spans.push(Span::styled(
                    ch.to_string(),
                    Style::default().fg(lerp_rgb(base, theme.muted, 0.35)),
                ));
            }
        }

        // Right starfield tail
        let used = cat_w + gap + word_w;
        let rem = w.saturating_sub(used);
        for rx in 0..rem {
            let seed = (rx * 53 + row_idx * 67 + (frame as usize / 7)) % 23;
            if seed == 0 {
                let ch = STARS[(rx + row_idx + frame as usize / 8) % STARS.len()];
                let g = ((f * 0.16 + rx as f32 * 0.7 + row_idx as f32).sin() + 1.0) * 0.5;
                spans.push(Span::styled(
                    ch.to_string(),
                    Style::default().fg(lerp_rgb(theme.muted, secondary, g)),
                ));
            } else {
                spans.push(Span::raw(" "));
            }
        }

        lines.push(Line::from(spans));
    }

    // Bottom smooth sine-wave aurora ribbon
    let mut wave_spans = Vec::with_capacity(w);
    for x in 0..w {
        let phase = (x as f32) * 0.16 - f * 0.14;
        let v = ((phase.sin() * 0.55 + (phase * 0.45 + 1.7).sin() * 0.45) + 1.0) * 0.5;
        let idx = ((v * (WAVE.len() as f32)) as usize).min(WAVE.len() - 1);
        let col_t = (((x as f32) * 0.08 - f * 0.07).sin() + 1.0) * 0.5;
        wave_spans.push(Span::styled(
            WAVE[idx].to_string(),
            Style::default().fg(lerp_rgb(primary, secondary, col_t)),
        ));
    }
    lines.push(Line::from(wave_spans));
    lines
}

pub fn render_compact_banner(
    frame: u64,
    width: u16,
    theme: &Theme,
    state: BannerState,
) -> Vec<Line<'static>> {
    let w = (width as usize).max(40);
    let f = frame as f32;
    let (primary, secondary) = match state {
        BannerState::Success => (theme.accent, WHITE),
        BannerState::Error => (theme.danger, theme.warn),
        BannerState::Browser => (theme.accent2, theme.accent),
        _ => (theme.accent, theme.accent2),
    };
    let blink = matches!(frame % 90, 82..=86);
    let eyes = match state {
        BannerState::Success => "^ω^",
        BannerState::Error => "o.o",
        BannerState::Browser => if blink { "─‿─" } else { "◉‿◉" },
        _ => if blink { "─ω─" } else { "●ω●" },
    };
    let sp = ["✦", "✧", "˚", "·"][((frame / 10) as usize) % 4];
    let title = format!("{sp}  ({eyes})  BUSYA MESSENGER  ·  v1.0.2  {sp}");
    let pad = w.saturating_sub(title.chars().count()) / 2;
    let mut top_spans = vec![Span::raw(" ".repeat(pad))];
    let tlen = title.chars().count().max(1) as f32;
    for (i, ch) in title.chars().enumerate() {
        let g = (i as f32) / tlen;
        let col = lerp_rgb(primary, secondary, ((g - f * 0.03).sin().abs()).min(1.0));
        top_spans.push(Span::styled(ch.to_string(), Style::default().fg(col).add_modifier(Modifier::BOLD)));
    }
    let mut wave_spans = Vec::with_capacity(w);
    for x in 0..w {
        let phase = (x as f32) * 0.18 - f * 0.15;
        let v = ((phase.sin() * 0.6 + (phase * 0.5 + 1.4).sin() * 0.4) + 1.0) * 0.5;
        let idx = ((v * (WAVE.len() as f32)) as usize).min(WAVE.len() - 1);
        let col_t = (((x as f32) * 0.08 - f * 0.07).sin() + 1.0) * 0.5;
        wave_spans.push(Span::styled(WAVE[idx].to_string(), Style::default().fg(lerp_rgb(primary, secondary, col_t))));
    }
    vec![Line::from(top_spans), Line::from(wave_spans)]
}

pub fn render_progress_bar(ratio: f32, width: usize, theme: &Theme) -> Line<'static> {
    let r = ratio.clamp(0.0, 1.0);
    let w = width.max(8);
    let bar_col = if r > 0.45 {
        lerp_rgb(theme.warn, theme.accent, (r - 0.45) / 0.55)
    } else {
        lerp_rgb(theme.danger, theme.warn, r / 0.45)
    };
    let exact = r * (w as f32);
    let full = exact.floor() as usize;
    let frac = (((exact - (full as f32)) * ((FRAC.len() - 1) as f32)) as usize).min(FRAC.len() - 1);
    let mut spans = Vec::with_capacity(w);
    for i in 0..w {
        if i < full {
            let t = (i as f32) / ((w - 1).max(1) as f32);
            spans.push(Span::styled(
                "█",
                Style::default().fg(lerp_rgb(bar_col, WHITE, 0.14 * t)),
            ));
        } else if i == full && frac > 0 {
            spans.push(Span::styled(
                FRAC[frac].to_string(),
                Style::default().fg(bar_col).bg(theme.surface2),
            ));
        } else {
            spans.push(Span::styled("░", Style::default().fg(theme.border)));
        }
    }
    Line::from(spans)
}

pub fn render_spinner(frame: u64, label: &str, theme: &Theme) -> Line<'static> {
    let spin = SPINNER[((frame / 2) as usize) % SPINNER.len()];
    let t = (((frame as f32) * 0.16).sin() + 1.0) * 0.5;
    Line::from(vec![
        Span::styled(
            format!("{spin} "),
            Style::default()
                .fg(lerp_rgb(theme.accent, theme.accent2, t))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            label.to_string(),
            Style::default().fg(lerp_rgb(theme.text, theme.accent, 0.22 * t)),
        ),
    ])
}

pub fn render_live_wave(
    frame: u64,
    connected: bool,
    demo: bool,
    boost: f32,
    theme: &Theme,
) -> Line<'static> {
    let f = frame as f32;
    if demo {
        let p = ((f * 0.12).sin() + 1.0) * 0.5;
        let mut spans = vec![
            Span::styled(
                "◆ ",
                Style::default()
                    .fg(lerp_rgb(theme.warn, WHITE, p * 0.45))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "DEMO ",
                Style::default()
                    .fg(theme.warn)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        for i in 0..4 {
            let idx = (1 + (((f * 0.14 + (i as f32) * 0.9).sin() + 1.0) * 1.4) as usize).min(7);
            spans.push(Span::styled(
                WAVE[idx].to_string(),
                Style::default().fg(lerp_rgb(theme.warn, theme.accent2, p)),
            ));
        }
        return Line::from(spans);
    }

    if connected {
        let b = boost.clamp(0.0, 1.0);
        let p = ((f * 0.16).sin() + 1.0) * 0.5;
        let mut spans = vec![Span::styled(
            "● LIVE ",
            Style::default()
                .fg(lerp_rgb(theme.accent, WHITE, 0.3 * p + 0.5 * b))
                .add_modifier(Modifier::BOLD),
        )];
        for i in 0..5 {
            let amp = (((f * (0.2 + 0.1 * b) + (i as f32) * 1.05).sin()) + 1.0) * 0.5;
            let idx = ((amp * (0.55 + 0.45 * b)) * 7.0) as usize;
            spans.push(Span::styled(
                WAVE[idx.min(7)].to_string(),
                Style::default().fg(lerp_rgb(theme.accent, theme.accent2, (i as f32) / 4.0)),
            ));
        }
        return Line::from(spans);
    }

    let blink = (frame / 12) % 2 == 0;
    Line::from(vec![
        Span::styled(
            if blink { "○ " } else { "◌ " },
            Style::default()
                .fg(theme.danger)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "OFFLINE",
            Style::default()
                .fg(theme.danger)
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

pub fn render_typing_wave(frame: u64, name: &str, theme: &Theme) -> Line<'static> {
    let mut spans = vec![
        Span::styled("🐱 ", Style::default().fg(theme.accent)),
        Span::styled(
            format!("{name} печатает лапками "),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::ITALIC),
        ),
    ];
    for i in 0..4 {
        let ch = TYPING[((frame / 2) as usize + i * 2) % TYPING.len()];
        spans.push(Span::styled(
            ch.to_string(),
            Style::default()
                .fg(lerp_rgb(theme.accent, theme.accent2, (i as f32) / 3.0))
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}
