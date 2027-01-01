//! Compact Unicode half-block QR renderer (high contrast on dark terminals).

use qrcode::{Color as QrColor, EcLevel, QrCode};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

const DARK: Color = Color::Rgb(11, 13, 20);
const LIGHT: Color = Color::Rgb(255, 255, 255);

fn build_lines(data: &str, border_x: usize, border_y: usize) -> Vec<Line<'static>> {
    let Ok(code) = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::L) else {
        return vec![Line::from("Ошибка генерации QR")];
    };
    let size = code.width();
    let total_w = size + border_x * 2;
    let total_h = size + border_y * 2;
    let is_dark = |x: usize, y: usize| -> bool {
        if x < border_x || y < border_y || x >= border_x + size || y >= border_y + size {
            return false;
        }
        code[(x - border_x, y - border_y)] == QrColor::Dark
    };

    let style = Style::default().fg(DARK).bg(LIGHT);
    let mut lines = Vec::with_capacity(total_h.div_ceil(2));
    for y in (0..total_h).step_by(2) {
        let mut row = String::with_capacity(total_w);
        for x in 0..total_w {
            let top = is_dark(x, y);
            let bot = if y + 1 < total_h {
                is_dark(x, y + 1)
            } else {
                false
            };
            row.push(match (top, bot) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        lines.push(Line::from(Span::styled(row, style)));
    }
    lines
}

/// Render a QR code using EcLevel::L and symmetric quiet zone.
pub fn render_qr_lines(data: &str, border: usize) -> Vec<Line<'static>> {
    build_lines(data, border, border)
}

/// Render a compact QR code (`EcLevel::L`, Version 6 for Busya URLs -> 22 rows tall)
/// with clean quiet zone on all sides so phone cameras lock onto finder squares reliably.
pub fn render_qr_lines_compact(data: &str) -> Vec<Line<'static>> {
    build_lines(data, 2, 1)
}

/// Print a compact QR code with ANSI TrueColor escape sequences (for --check-live).
pub fn print_qr_ansi(data: &str, border: usize) {
    let Ok(code) = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::L) else {
        println!("Ошибка генерации QR");
        return;
    };
    let size = code.width();
    let total = size + border * 2;
    let is_dark = |x: usize, y: usize| -> bool {
        if x < border || y < border || x >= border + size || y >= border + size {
            return false;
        }
        code[(x - border, y - border)] == QrColor::Dark
    };
    for y in (0..total).step_by(2) {
        let mut row = String::with_capacity(total * 3);
        for x in 0..total {
            let top = is_dark(x, y);
            let bot = if y + 1 < total {
                is_dark(x, y + 1)
            } else {
                false
            };
            row.push(match (top, bot) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        println!("\x1b[38;2;11;13;20;48;2;255;255;255m{row}\x1b[0m");
    }
}
