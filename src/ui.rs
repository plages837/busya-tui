//! Zero-flicker Ratatui renderer for Busya TUI (Rust Edition).

use std::collections::HashMap;
use std::time::Instant;

use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::animations::{
    render_aurora_banner, render_compact_banner, render_live_wave, render_progress_bar,
    render_spinner, render_typing_wave,
};
use crate::app::{App, ChatFocus, LoginTab, Modal, ScreenMode, OAUTH_PROVIDERS};
use crate::models::{
    chat_monogram, format_code_spaced, format_day_label, format_message_preview, format_time,
    Message,
};
use crate::qr::render_qr_lines_compact;
use crate::theme::{avatar_color, lerp_rgb, Theme, INK_DARK, WHITE};

#[derive(Debug, Clone, Copy)]
enum BtnVariant {
    Primary,
    Secondary,
    TabActive,
    TabIdle,
    Danger,
    Provider(Color),
}

fn provider_style(pid: &str) -> (&'static str, Color) {
    match pid {
        "google" => ("G", Color::Rgb(96, 165, 250)),
        "yandex" => ("Я", Color::Rgb(248, 113, 113)),
        "telegram" => ("✈", Color::Rgb(56, 189, 248)),
        "discord" => ("◈", Color::Rgb(129, 140, 248)),
        "steam" => ("◉", Color::Rgb(103, 232, 249)),
        _ => ("•", Color::Rgb(167, 139, 250)),
    }
}

fn render_button(
    frame: &mut Frame,
    rect: Rect,
    icon: &str,
    label: &str,
    variant: BtnVariant,
    hovered: bool,
    theme: &Theme,
) {
    if rect.width < 3 || rect.height < 2 {
        return;
    }
    let (bg, border_col, icon_col, text_col, bold) = match variant {
        BtnVariant::Primary => {
            let bg = lerp_rgb(theme.surface, theme.accent, if hovered { 0.34 } else { 0.19 });
            let bd = if hovered { lerp_rgb(theme.accent, WHITE, 0.38) } else { theme.accent };
            let fg = if hovered { WHITE } else { lerp_rgb(theme.accent, WHITE, 0.55) };
            (bg, bd, theme.accent, fg, true)
        }
        BtnVariant::Secondary => {
            let bg = if hovered { lerp_rgb(theme.surface2, theme.accent2, 0.22) } else { theme.surface2 };
            let bd = if hovered { lerp_rgb(theme.accent2, WHITE, 0.25) } else { theme.border };
            let fg = if hovered { WHITE } else { theme.text };
            (bg, bd, theme.accent2, fg, hovered)
        }
        BtnVariant::TabActive => {
            let bg = lerp_rgb(theme.surface, theme.accent, if hovered { 0.36 } else { 0.24 });
            let bd = if hovered { WHITE } else { theme.accent };
            (bg, bd, WHITE, WHITE, true)
        }
        BtnVariant::TabIdle => {
            let bg = if hovered { theme.hover } else { theme.surface2 };
            let bd = if hovered { theme.accent2 } else { theme.border };
            let fg = if hovered { theme.text } else { theme.muted };
            (bg, bd, theme.muted, fg, hovered)
        }
        BtnVariant::Danger => {
            let bg = lerp_rgb(theme.surface, theme.danger, if hovered { 0.36 } else { 0.18 });
            let bd = if hovered { lerp_rgb(theme.danger, WHITE, 0.32) } else { theme.danger };
            let fg = if hovered { WHITE } else { lerp_rgb(theme.danger, WHITE, 0.45) };
            (bg, bd, theme.danger, fg, true)
        }
        BtnVariant::Provider(brand) => {
            let bg = lerp_rgb(theme.surface, brand, if hovered { 0.28 } else { 0.13 });
            let bd = if hovered { lerp_rgb(brand, WHITE, 0.35) } else { lerp_rgb(theme.border, brand, 0.55) };
            let fg = if hovered { WHITE } else { theme.text };
            (bg, bd, brand, fg, true)
        }
    };

    let mut spans = Vec::with_capacity(3);
    if !icon.is_empty() {
        spans.push(Span::styled(
            format!("{icon} "),
            Style::default().fg(icon_col).add_modifier(Modifier::BOLD),
        ));
    }
    let text_style = if bold {
        Style::default().fg(text_col).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_col)
    };
    spans.push(Span::styled(label.to_string(), text_style));

    let widget = Paragraph::new(Line::from(spans))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(border_col))
                .style(Style::default().bg(bg)),
        );
    frame.render_widget(widget, rect);
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    app.hits = Default::default();
    let area = frame.area();
    let theme = app.theme();

    frame.render_widget(Block::default().style(Style::default().bg(theme.bg).fg(theme.text)), area);

    match app.screen {
        ScreenMode::Boot => draw_boot(frame, area, app, theme),
        ScreenMode::Login => draw_login(frame, area, app, theme),
        ScreenMode::Chat => draw_chat(frame, area, app, theme),
    }

    draw_modal(frame, area, app, theme);

    if let Some((msg, is_err, _)) = &app.toast {
        let width = (msg.chars().count() as u16 + 4).min(area.width.saturating_sub(4)).max(16);
        let toast_area = Rect {
            x: area.x + area.width.saturating_sub(width + 2),
            y: area.y + area.height.saturating_sub(4),
            width,
            height: 3,
        };
        let border_col = if *is_err { theme.danger } else { theme.accent };
        frame.render_widget(Clear, toast_area);
        let p = Paragraph::new(Line::from(Span::styled(
            msg.as_str(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(border_col))
                .style(Style::default().bg(theme.surface2)),
        );
        frame.render_widget(p, toast_area);
    }
}

fn draw_boot(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let inner = centered_rect(72, 11, area);
    let mut lines = render_aurora_banner(app.frame, inner.width, theme, app.banner_state);
    lines.push(Line::from(""));
    lines.push(render_spinner(app.frame, "Подключаюсь к Busya Messenger…", theme));
    frame.render_widget(Paragraph::new(lines).alignment(Alignment::Center), inner);
}

fn draw_qr_fullscreen(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let qr_lines = if app.qr_url.is_empty() {
        vec![Line::from("  Загружаю QR…  ")]
    } else {
        render_qr_lines_compact(&app.qr_url)
    };
    let qr_w = (qr_lines.first().map(|l| l.width()).unwrap_or(20) as u16) + 2;
    let qr_h = (qr_lines.len() as u16) + 2;
    let top_h = qr_h.min(area.height.saturating_sub(2));
    let rect = centered_rect(qr_w.min(area.width), top_h, Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height.saturating_sub(2),
    });
    frame.render_widget(
        Paragraph::new(qr_lines)
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(theme.accent))
                    .style(Style::default().bg(WHITE)),
            ),
        rect,
    );
    let foot = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(2),
        width: area.width,
        height: 2,
    };
    let left_str = app
        .qr_expires_at
        .map(|exp| {
            let secs = exp.saturating_duration_since(Instant::now()).as_secs();
            format!("  ·  {}:{:02}", secs / 60, secs % 60)
        })
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled(
                format!("Код: {}{left_str}", format_code_spaced(&app.qr_code)),
                Style::default().fg(theme.accent2).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "Нажми [Esc], [Z] или кликни, чтобы вернуться  ·  [R] Обновить QR",
                Style::default().fg(theme.muted),
            )),
        ])
        .alignment(Alignment::Center),
        foot,
    );
}

fn draw_login(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    if app.qr_fullscreen {
        draw_qr_fullscreen(frame, area, app, theme);
        return;
    }

    let compact_qr = app.login_tab == LoginTab::Qr && area.height < 39;
    let card_w = 90u16.min(area.width.saturating_sub(2)).max(60);
    let card_h = 42u16.min(area.height).max(22);
    let card = centered_rect(card_w, card_h, area);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(card);
    frame.render_widget(block, card);

    let banner_h = if compact_qr { 2 } else { 7 };
    let show_subtitle = !compact_qr;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(banner_h),                         // Aurora banner
            Constraint::Length(if show_subtitle { 1 } else { 0 }), // Subtitle
            Constraint::Length(3),                                // Segmented tabs
            Constraint::Min(10),                                  // Active pane
            Constraint::Length(1),                                // Hint bar
        ])
        .split(inner);

    // Hero animation
    let banner = if compact_qr {
        render_compact_banner(app.frame, chunks[0].width, theme, app.banner_state)
    } else {
        render_aurora_banner(app.frame, chunks[0].width, theme, app.banner_state)
    };
    frame.render_widget(Paragraph::new(banner), chunks[0]);

    // Subtitle
    if show_subtitle {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "✦  Busya Messenger v1.0.2  ·  Native Rust TrueColor Engine  ·  0% Flicker  ✦",
                Style::default().fg(theme.muted),
            )))
            .alignment(Alignment::Center),
            chunks[1],
        );
    }

    // Tabs
    let tab_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
        ])
        .split(chunks[2]);
    let qr_tab_area = pad_h(tab_cols[0], 1);
    let br_tab_area = pad_h(tab_cols[1], 1);
    let dm_tab_area = pad_h(tab_cols[2], 1);
    render_button(
        frame,
        qr_tab_area,
        "📱",
        "QR-код [1]",
        if app.login_tab == LoginTab::Qr { BtnVariant::TabActive } else { BtnVariant::TabIdle },
        app.is_hovered(qr_tab_area),
        theme,
    );
    render_button(
        frame,
        br_tab_area,
        "🌐",
        "Через браузер [2]",
        if app.login_tab == LoginTab::Browser { BtnVariant::TabActive } else { BtnVariant::TabIdle },
        app.is_hovered(br_tab_area),
        theme,
    );
    render_button(
        frame,
        dm_tab_area,
        "✨",
        "Демо [3]",
        BtnVariant::TabIdle,
        app.is_hovered(dm_tab_area),
        theme,
    );
    app.hits.tab_qr = qr_tab_area;
    app.hits.tab_browser = br_tab_area;
    app.hits.tab_demo = dm_tab_area;

    match app.login_tab {
        LoginTab::Qr => draw_login_qr(frame, chunks[3], app, theme),
        LoginTab::Browser => draw_login_browser(frame, chunks[3], app, theme),
    }

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "[1] QR · [2] Браузер · [3] Демо · [Z] Весь QR · [R] Обновить QR · [T] Тема · [Q] Выход",
            Style::default().fg(theme.muted),
        )))
        .alignment(Alignment::Center),
        chunks[4],
    );
}

fn draw_login_qr(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let qr_lines = if app.qr_url.is_empty() {
        vec![Line::from("  Загружаю QR…  ")]
    } else {
        render_qr_lines_compact(&app.qr_url)
    };
    let qr_w = (qr_lines.first().map(|l| l.width()).unwrap_or(18) as u16 + 2).min(area.width / 2 + 8);
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(qr_w), Constraint::Min(26)])
        .split(pad_h(area, 1));

    let needed_h = qr_lines.len() as u16 + 2;
    if cols[0].height < needed_h {
        let warn_rect = centered_rect(cols[0].width.saturating_sub(2), 5, cols[0]);
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled("QR больше высоты окна", Style::default().fg(theme.warn).add_modifier(Modifier::BOLD))),
                Line::from(Span::styled("Нажми [Z] — полный экран", Style::default().fg(theme.accent))),
                Line::from(Span::styled("или увеличь окно", Style::default().fg(theme.muted))),
            ])
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(theme.warn))
                    .style(Style::default().bg(theme.surface2)),
            ),
            warn_rect,
        );
    } else {
        let qr_rect = Rect {
            x: cols[0].x,
            y: cols[0].y + (cols[0].height.saturating_sub(needed_h)) / 2,
            width: cols[0].width,
            height: needed_h,
        };
        frame.render_widget(
            Paragraph::new(qr_lines)
                .alignment(Alignment::Center)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default().fg(theme.accent))
                        .style(Style::default().bg(WHITE)),
                ),
            qr_rect,
        );
    }

    let info_area = pad_left(cols[1], 2);
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // label
            Constraint::Length(3), // 6-digit code
            Constraint::Length(3), // steps
            Constraint::Length(1), // progress bar
            Constraint::Length(1), // spinner status
            Constraint::Length(3), // buttons
            Constraint::Min(0),
        ])
        .split(info_area);

    frame.render_widget(
        Paragraph::new(Span::styled("Код подтверждения:", Style::default().fg(theme.muted))),
        rows[0],
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format_code_spaced(&app.qr_code),
            Style::default()
                .fg(theme.accent2)
                .add_modifier(Modifier::BOLD),
        )))
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.border))
                .style(Style::default().bg(theme.surface2)),
        ),
        rows[1],
    );
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("1. Открой Busya на телефоне"),
            Line::from("2. Профиль → Сканировать QR"),
            Line::from("3. Сверь 6 цифр и подтверди вход"),
        ])
        .style(Style::default().fg(theme.text)),
        rows[2],
    );

    if let Some(exp) = app.qr_expires_at {
        let left = exp.saturating_duration_since(Instant::now()).as_secs_f32();
        let ratio = left / app.qr_total_secs.max(1.0);
        let mins = (left as u64) / 60;
        let secs = (left as u64) % 60;
        let bar_w = (rows[3].width as usize).saturating_sub(8).max(10);
        let mut bar_line = render_progress_bar(ratio, bar_w, theme);
        bar_line.spans.push(Span::styled(
            format!(" {mins}:{secs:02}"),
            Style::default().fg(theme.muted),
        ));
        frame.render_widget(Paragraph::new(bar_line), rows[3]);
    }
    frame.render_widget(
        Paragraph::new(render_spinner(app.frame, &app.qr_status, theme)),
        rows[4],
    );

    let btn_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(17), Constraint::Length(17), Constraint::Min(0)])
        .split(rows[5]);
    let r_btn = btn_cols[0];
    let z_btn = pad_left(btn_cols[1], 1);
    render_button(frame, r_btn, "↻", "Обновить [R]", BtnVariant::Primary, app.is_hovered(r_btn), theme);
    render_button(frame, z_btn, "⛶", "Весь QR [Z]", BtnVariant::Secondary, app.is_hovered(z_btn), theme);
    app.hits.btn_qr_refresh = r_btn;
    app.hits.btn_qr_zoom = z_btn;
    app.hits.btn_switch_browser = Rect::default();
}

fn draw_login_browser(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Section 1 header
            Constraint::Length(3), // OAuth buttons
            Constraint::Length(6), // Cabinet box
            Constraint::Length(if app.browser_active { 5 } else { 0 }), // Active flow box
            Constraint::Min(1),    // Note
        ])
        .split(pad_h(area, 1));

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            "1. Быстрый вход в один клик (откроется системный браузер):",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))),
        rows[0],
    );

    let enabled_list: Vec<(&str, &str)> = OAUTH_PROVIDERS
        .iter()
        .copied()
        .filter(|(id, _)| app.enabled_providers.contains(*id))
        .collect();
    let list_to_draw = if enabled_list.is_empty() {
        OAUTH_PROVIDERS.to_vec()
    } else {
        enabled_list
    };
    let n = list_to_draw.len().max(1) as u32;
    let o_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints((0..n).map(|_| Constraint::Ratio(1, n)).collect::<Vec<_>>())
        .split(rows[1]);
    app.hits.oauth_btns.clear();
    for (i, (pid, label)) in list_to_draw.iter().enumerate() {
        let b_area = o_cols[i];
        let b_rect = Rect {
            x: b_area.x,
            y: b_area.y,
            width: b_area.width.saturating_sub(1),
            height: b_area.height,
        };
        let (icon, brand_col) = provider_style(pid);
        render_button(
            frame,
            b_rect,
            icon,
            label,
            BtnVariant::Provider(brand_col),
            app.is_hovered(b_rect),
            theme,
        );
        app.hits.oauth_btns.push(((*pid).to_string(), b_rect));
    }

    // Cabinet box
    let cab_block = Block::default()
        .title(Span::styled(
            " 2. Личный кабинет (почта / пароль / любой способ) ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface2));
    let cab_inner = cab_block.inner(rows[2]);
    frame.render_widget(cab_block, rows[2]);

    let cab_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(3)])
        .split(cab_inner);
    frame.render_widget(
        Paragraph::new(Span::styled(
            "Открой busyamessenger.ru/login.html?cabinet=1, нажми «Получить код» и вставь 10 цифр:",
            Style::default().fg(theme.muted),
        )),
        cab_rows[0],
    );
    let cab_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(21), Constraint::Length(24), Constraint::Length(18), Constraint::Min(0)])
        .split(cab_rows[1]);
    render_button(
        frame,
        cab_cols[0],
        "↗",
        "Открыть браузер",
        BtnVariant::Primary,
        app.is_hovered(cab_cols[0]),
        theme,
    );
    app.hits.btn_open_cabinet = cab_cols[0];

    let inp_rect = pad_h(cab_cols[1], 1);
    let inp_text = if app.cabinet_input.is_empty() {
        Span::styled("10-значный код…", Style::default().fg(theme.muted))
    } else {
        Span::styled(
            format!("{}{}", app.cabinet_input, if app.cabinet_focused && (app.frame / 10) % 2 == 0 { "▎" } else { "" }),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )
    };
    frame.render_widget(
        Paragraph::new(Line::from(inp_text)).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(if app.cabinet_focused { theme.accent } else { theme.border }))
                .style(Style::default().bg(theme.surface)),
        ),
        inp_rect,
    );
    app.hits.cabinet_input = inp_rect;

    render_button(
        frame,
        cab_cols[2],
        "→",
        "Войти по коду",
        BtnVariant::Secondary,
        app.is_hovered(cab_cols[2]),
        theme,
    );
    app.hits.btn_cabinet_submit = cab_cols[2];

    // Active flow box
    if app.browser_active {
        let ab = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.accent2))
            .style(Style::default().bg(theme.surface2));
        let ai = ab.inner(rows[3]);
        frame.render_widget(ab, rows[3]);
        let ar = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Length(3)])
            .split(ai);
        frame.render_widget(Paragraph::new(render_spinner(app.frame, &app.browser_status, theme)), ar[0]);
        let ab_cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(22), Constraint::Length(21), Constraint::Length(17), Constraint::Min(0)])
            .split(ar[1]);
        let r_reopen = ab_cols[0];
        let r_copy = pad_left(ab_cols[1], 1);
        let r_cancel = pad_left(ab_cols[2], 1);
        render_button(frame, r_reopen, "↗", "Открыть снова [O]", BtnVariant::Primary, app.is_hovered(r_reopen), theme);
        render_button(frame, r_copy, "⧉", "Копировать [C]", BtnVariant::Secondary, app.is_hovered(r_copy), theme);
        render_button(frame, r_cancel, "✕", "Отмена [Esc]", BtnVariant::Danger, app.is_hovered(r_cancel), theme);
        app.hits.btn_reopen = r_reopen;
        app.hits.btn_copy = r_copy;
        app.hits.btn_cancel_browser = r_cancel;
    }

    if !app.browser_note.is_empty() {
        frame.render_widget(
            Paragraph::new(app.browser_note.as_str())
                .style(Style::default().fg(theme.warn))
                .wrap(Wrap { trim: true }),
            rows[4],
        );
    }
}

fn draw_chat(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let main_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Topbar
            Constraint::Min(10),   // Workspace
            Constraint::Length(1), // Footer hint
        ])
        .split(area);

    // Topbar
    let top_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let top_inner = top_block.inner(main_rows[0]);
    frame.render_widget(top_block, main_rows[0]);
    let top_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(12), // Brand
            Constraint::Min(14),    // User
            Constraint::Length(16), // Unread
            Constraint::Length(14), // Theme
            Constraint::Length(16), // Live wave
        ])
        .split(pad_h(top_inner, 1));
    frame.render_widget(
        Paragraph::new(Span::styled("🐱 BUSYA", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD))),
        top_cols[0],
    );
    let user_str = app
        .user
        .as_ref()
        .map(|u| if u.username.is_empty() { u.name.clone() } else { format!("{} · @{}", u.name, u.username) })
        .unwrap_or_default();
    frame.render_widget(Paragraph::new(Span::styled(user_str, Style::default().fg(theme.text))), top_cols[1]);
    let total_unread: u32 = app.chats.iter().map(|c| c.unread_count).sum();
    if total_unread > 0 {
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!("● {total_unread} новых"),
                Style::default().fg(theme.accent2).add_modifier(Modifier::BOLD),
            )),
            top_cols[2],
        );
    }
    frame.render_widget(
        Paragraph::new(Span::styled(format!("◆ {}", theme.label), Style::default().fg(theme.muted))),
        top_cols[3],
    );
    frame.render_widget(
        Paragraph::new(render_live_wave(app.frame, app.connected, app.demo, app.signal_boost, theme))
            .alignment(Alignment::Right),
        top_cols[4],
    );

    // Workspace split
    let ws_cols = if app.sidebar_visible {
        let sb_w = 34u16.min(area.width / 3).max(24);
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(sb_w), Constraint::Min(24)])
            .split(main_rows[1])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(0), Constraint::Min(24)])
            .split(main_rows[1])
    };

    if app.sidebar_visible {
        draw_sidebar(frame, ws_cols[0], app, theme);
    }
    draw_chat_pane(frame, ws_cols[1], app, theme);

    // Footer
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " Ctrl+K Поиск · Ctrl+B Панель · Ctrl+T Тема · Ctrl+R Обновить · Ctrl+A Меню сообщения · F1 Помощь · Ctrl+Q Выход",
            Style::default().fg(theme.muted),
        )))
        .style(Style::default().bg(theme.surface)),
        main_rows[2],
    );
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    app.hits.sidebar_area = area;
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // Head
            Constraint::Length(3), // Search
            Constraint::Min(4),    // Chats
        ])
        .split(inner);

    let count = app.filtered_chats().len();
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!("  ЧАТЫ · {count}"),
            Style::default().fg(theme.muted).add_modifier(Modifier::BOLD),
        )),
        rows[0],
    );

    let search_rect = pad_h(rows[1], 1);
    let search_text = if app.search_input.is_empty() {
        Span::styled("Поиск (Ctrl+K)…", Style::default().fg(theme.muted))
    } else {
        Span::styled(
            format!("{}{}", app.search_input, if app.focus == ChatFocus::Search { "▎" } else { "" }),
            Style::default().fg(theme.text),
        )
    };
    frame.render_widget(
        Paragraph::new(Line::from(search_text)).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(if app.focus == ChatFocus::Search { theme.accent } else { theme.border }))
                .style(Style::default().bg(theme.surface2)),
        ),
        search_rect,
    );
    app.hits.search_area = search_rect;

    app.hits.chat_rows.clear();
    let list_area = rows[2];
    let mut y = list_area.y;
    let active_id = app.active_chat_id.clone();
    let filtered_ids: Vec<String> = app.filtered_chats().iter().map(|c| c.id.clone()).collect();
    for (idx, cid) in filtered_ids.iter().enumerate() {
        if y + 3 > list_area.y + list_area.height {
            break;
        }
        let Some(chat) = app.chats.iter().find(|c| &c.id == cid) else { continue };
        let is_active = active_id.as_deref() == Some(chat.id.as_str());
        let is_cursor = app.focus == ChatFocus::ChatList && idx == app.selected_chat_idx;
        let row_rect = Rect {
            x: list_area.x,
            y,
            width: list_area.width,
            height: 3,
        };
        let row_hovered = app.is_hovered(row_rect);
        let bg = if is_active || is_cursor {
            theme.hover
        } else if row_hovered {
            theme.surface2
        } else {
            theme.surface
        };
        let av = avatar_color(&chat.id);
        let mono = chat_monogram(chat);
        let mut name_disp: String = chat.name.chars().take(16).collect();
        if chat.name.chars().count() > 16 {
            name_disp.push('…');
        }
        let t_str = chat
            .last_message
            .as_ref()
            .map(|m| format_time(&m.created_at))
            .unwrap_or_else(|| format_time(&chat.updated_at));
        let mut l1 = vec![
            Span::styled(format!(" {mono} "), Style::default().fg(INK_DARK).bg(av).add_modifier(Modifier::BOLD)),
            Span::raw(" "),
        ];
        if chat.is_pinned {
            l1.push(Span::styled("📌 ", Style::default().fg(theme.warn)));
        }
        l1.push(Span::styled(
            name_disp,
            Style::default()
                .fg(if is_active { theme.accent } else { theme.text })
                .add_modifier(Modifier::BOLD),
        ));
        if !t_str.is_empty() {
            l1.push(Span::styled(format!(" {t_str}"), Style::default().fg(theme.muted)));
        }

        let mut preview = chat
            .last_message
            .as_ref()
            .map(format_message_preview)
            .unwrap_or_else(|| "Нет сообщений".to_string());
        let max_p = if chat.unread_count > 0 { 18 } else { 23 };
        if preview.chars().count() > max_p {
            preview = preview.chars().take(max_p - 1).collect::<String>() + "…";
        }
        let mut l2 = vec![Span::styled(
            if chat.is_online && chat.chat_type == "PRIVATE" { "  ●  " } else { "     " },
            Style::default().fg(theme.accent),
        )];
        l2.push(Span::styled(preview, Style::default().fg(theme.muted)));
        if chat.unread_count > 0 {
            l2.push(Span::raw(" "));
            l2.push(Span::styled(
                format!(" {} ", chat.unread_count),
                Style::default()
                    .fg(INK_DARK)
                    .bg(theme.accent2)
                    .add_modifier(Modifier::BOLD),
            ));
        }

        frame.render_widget(
            Paragraph::new(vec![Line::from(l1), Line::from(l2)]).block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(theme.surface2))
                    .style(Style::default().bg(bg)),
            ),
            row_rect,
        );
        app.hits.chat_rows.push((chat.id.clone(), row_rect));
        y += 3;
    }
}

fn draw_chat_pane(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let cid = app.active_chat_id.clone();
    let typing_name = cid.as_deref().and_then(|id| {
        let until = app.typing_until.get(id)?;
        if *until > Instant::now() {
            app.active_chat().map(|c| c.name.clone())
        } else {
            None
        }
    });
    let show_action = app.reply_to.is_some() || app.editing.is_some();

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header
            Constraint::Min(4),    // Messages
            Constraint::Length(if typing_name.is_some() { 1 } else { 0 }),
            Constraint::Length(if show_action { 1 } else { 0 }),
            Constraint::Length(3), // Composer
        ])
        .split(area);

    // Header
    let hdr_block = Block::default()
        .borders(Borders::BOTTOM)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let hdr_inner = hdr_block.inner(rows[0]);
    frame.render_widget(hdr_block, rows[0]);
    let hdr_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(24)])
        .split(pad_h(hdr_inner, 1));

    let msg_count = cid
        .as_deref()
        .and_then(|id| app.messages.get(id))
        .map(|v| v.len())
        .unwrap_or(0);
    if let Some(chat) = app.active_chat() {
        let av = avatar_color(&chat.id);
        let mut h_spans = vec![
            Span::styled(
                format!(" {} ", chat_monogram(chat)),
                Style::default().fg(INK_DARK).bg(av).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", chat.name),
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            ),
        ];
        if !chat.username.is_empty() {
            h_spans.push(Span::styled(format!("  @{}", chat.username), Style::default().fg(theme.muted)));
        }
        frame.render_widget(Paragraph::new(Line::from(h_spans)), hdr_cols[0]);
        let meta = if typing_name.is_some() {
            Span::styled("● печатает…", Style::default().fg(theme.accent))
        } else if chat.is_online && chat.chat_type == "PRIVATE" {
            Span::styled(format!("● в сети · {msg_count} сообщ."), Style::default().fg(theme.accent))
        } else {
            Span::styled(format!("{msg_count} сообщ."), Style::default().fg(theme.muted))
        };
        frame.render_widget(Paragraph::new(Line::from(meta)).alignment(Alignment::Right), hdr_cols[1]);
    } else {
        frame.render_widget(Paragraph::new("Выберите чат слева"), hdr_cols[0]);
    }

    // Messages
    app.hits.msg_area = rows[1];
    app.hits.msg_rows.clear();
    let msgs_area = pad_h(rows[1], 1);
    if let Some(cid) = cid.as_deref() {
        let my_uid = app.user.as_ref().map(|u| u.id.as_str()).unwrap_or("");
        let msgs = app.messages.get(cid).cloned().unwrap_or_default();
        let by_id: HashMap<&str, &Message> = msgs.iter().map(|m| (m.id.as_str(), m)).collect();

        let mut blocks: Vec<(usize, Vec<Line<'static>>)> = Vec::new();
        let mut last_day = String::new();
        for (idx, m) in msgs.iter().enumerate() {
            let mut m_lines = Vec::new();
            let day = format_day_label(&m.created_at);
            if !day.is_empty() && day != last_day {
                last_day = day.clone();
                m_lines.push(Line::from(Span::styled(
                    format!("  ──────── ✦ {day} ✦ ────────"),
                    Style::default().fg(theme.muted),
                )));
            }
            let is_mine = m.sender_id == my_uid;
            let rail = if app.fresh_msg_ids.contains(&m.id) {
                WHITE
            } else if is_mine {
                theme.accent
            } else {
                theme.accent2
            };
            let sender_label = if is_mine {
                "Вы".to_string()
            } else if !m.sender_name.is_empty() {
                m.sender_name.clone()
            } else {
                "Собеседник".to_string()
            };
            let mut head = vec![
                Span::styled("┃ ", Style::default().fg(rail).add_modifier(Modifier::BOLD)),
                Span::styled(sender_label, Style::default().fg(rail).add_modifier(Modifier::BOLD)),
                Span::styled(format!("  ·  {}", format_time(&m.created_at)), Style::default().fg(theme.muted)),
            ];
            if m.is_edited {
                head.push(Span::styled(" (изм.)", Style::default().fg(theme.muted)));
            }
            if is_mine && !m.is_deleted {
                match m.status.as_str() {
                    "pending" => head.push(Span::styled(" ◌", Style::default().fg(theme.warn))),
                    "failed" => head.push(Span::styled(" !ошибка", Style::default().fg(theme.danger))),
                    _ if m.is_read => head.push(Span::styled(" ✓✓", Style::default().fg(theme.accent))),
                    _ => head.push(Span::styled(" ✓", Style::default().fg(theme.muted))),
                }
            }
            m_lines.push(Line::from(head));

            if let Some(rid) = m.reply_to_id.as_deref() {
                if let Some(parent) = by_id.get(rid) {
                    let mut ptxt = format_message_preview(parent);
                    if ptxt.chars().count() > 62 {
                        ptxt = ptxt.chars().take(61).collect::<String>() + "…";
                    }
                    m_lines.push(Line::from(vec![
                        Span::styled("┃ ", Style::default().fg(rail)),
                        Span::styled(
                            format!("╭─ ↩ {ptxt}"),
                            Style::default().fg(theme.muted).add_modifier(Modifier::ITALIC),
                        ),
                    ]));
                }
            }

            let body = format_message_preview(m);
            let body_style = if m.is_deleted {
                Style::default().fg(theme.muted).add_modifier(Modifier::ITALIC)
            } else {
                Style::default().fg(theme.text)
            };
            for ln in body.lines() {
                m_lines.push(Line::from(vec![
                    Span::styled("┃ ", Style::default().fg(rail)),
                    Span::styled(format!("  {ln}"), body_style),
                ]));
            }

            if !m.reactions.is_empty() {
                let mut counts: Vec<(String, usize)> = Vec::new();
                for r in &m.reactions {
                    if let Some((_, c)) = counts.iter_mut().find(|(e, _)| e == &r.emoji) {
                        *c += 1;
                    } else {
                        counts.push((r.emoji.clone(), 1));
                    }
                }
                let mut rspans = vec![Span::styled("┃   ", Style::default().fg(rail))];
                for (e, c) in counts {
                    let lbl = if c > 1 { format!(" {e} {c} ") } else { format!(" {e} ") };
                    rspans.push(Span::styled(lbl, Style::default().fg(theme.warn).bg(theme.surface2)));
                    rspans.push(Span::raw(" "));
                }
                m_lines.push(Line::from(rspans));
            }
            m_lines.push(Line::from(""));
            blocks.push((idx, m_lines));
        }

        let total_lines: usize = blocks.iter().map(|(_, v)| v.len()).sum();
        let view_h = msgs_area.height as usize;
        let max_scroll = total_lines.saturating_sub(view_h);
        if app.msg_scroll_from_bottom > max_scroll {
            app.msg_scroll_from_bottom = max_scroll;
        }
        let start = max_scroll.saturating_sub(app.msg_scroll_from_bottom);
        let mut cur_line = 0usize;
        let mut out_lines: Vec<Line<'static>> = Vec::with_capacity(view_h);
        for (idx, blines) in blocks {
            let blen = blines.len();
            let b_start = cur_line;
            let b_end = cur_line + blen;
            if b_end > start && b_start < start + view_h {
                let vis_y = msgs_area.y + b_start.saturating_sub(start) as u16;
                let vis_h = (b_end.min(start + view_h) - b_start.max(start)) as u16;
                app.hits.msg_rows.push((
                    idx,
                    Rect {
                        x: msgs_area.x,
                        y: vis_y,
                        width: msgs_area.width,
                        height: vis_h,
                    },
                ));
                let slice_from = start.saturating_sub(b_start);
                let slice_to = (start + view_h).saturating_sub(b_start).min(blen);
                out_lines.extend(blines.into_iter().skip(slice_from).take(slice_to - slice_from));
            }
            cur_line += blen;
        }
        frame.render_widget(Paragraph::new(out_lines), msgs_area);
    }

    // Typing bar
    if let Some(name) = typing_name {
        frame.render_widget(
            Paragraph::new(render_typing_wave(app.frame, &name, theme)),
            pad_h(rows[2], 1),
        );
    }

    // Reply/Edit bar
    if let Some(target) = &app.editing {
        let p = format_message_preview(target);
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" ✎ Редактирование: {p}  (Esc — отмена)"),
                Style::default().fg(theme.warn),
            ))
            .style(Style::default().bg(theme.surface2)),
            rows[3],
        );
    } else if let Some(target) = &app.reply_to {
        let p = format_message_preview(target);
        frame.render_widget(
            Paragraph::new(Span::styled(
                format!(" ↩ Ответ на: {p}  (Esc — отмена)"),
                Style::default().fg(theme.warn),
            ))
            .style(Style::default().bg(theme.surface2)),
            rows[3],
        );
    }

    // Composer
    let comp_block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(theme.border))
        .style(Style::default().bg(theme.surface));
    let comp_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(8)])
        .split(rows[4]);
    let _ = comp_block;
    let inp_text = if app.composer_input.is_empty() {
        Span::styled("Написать сообщение… (/help — команды)", Style::default().fg(theme.muted))
    } else {
        Span::styled(
            format!(
                "{}{}",
                app.composer_input,
                if app.focus == ChatFocus::Composer && (app.frame / 10) % 2 == 0 { "▎" } else { "" }
            ),
            Style::default().fg(theme.text),
        )
    };
    let inp_rect = comp_cols[0];
    frame.render_widget(
        Paragraph::new(Line::from(inp_text)).block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(if app.focus == ChatFocus::Composer { theme.accent } else { theme.border }))
                .style(Style::default().bg(theme.surface2)),
        ),
        inp_rect,
    );
    app.hits.composer_area = inp_rect;

    let send_rect = pad_left(comp_cols[1], 1);
    render_button(frame, send_rect, "✦", "→", BtnVariant::Primary, app.is_hovered(send_rect), theme);
    app.hits.send_btn = send_rect;
}

fn draw_modal(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    match app.modal.clone() {
        Modal::None => {}
        Modal::Help => {
            let rect = centered_rect(64.min(area.width.saturating_sub(4)), 21.min(area.height.saturating_sub(2)), area);
            frame.render_widget(Clear, rect);
            let lines = vec![
                Line::from(Span::styled("Горячие клавиши", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD))),
                Line::from("  Ctrl+K         — поиск по чатам"),
                Line::from("  Ctrl+B         — скрыть/показать список чатов"),
                Line::from("  Ctrl+T         — сменить тему (5 тем TrueColor)"),
                Line::from("  Ctrl+R         — обновить чаты и историю"),
                Line::from("  Ctrl+A / клик  — действия с сообщением"),
                Line::from("  Esc            — отменить ответ/редактирование"),
                Line::from("  F1             — эта справка"),
                Line::from("  Ctrl+Q         — выход"),
                Line::from(""),
                Line::from(Span::styled("Команды в строке ввода", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD))),
                Line::from("  /theme [имя]   — obsidian | aurora | matrix | nord | amber"),
                Line::from("  /refresh       — обновить чаты и сообщения"),
                Line::from("  /older         — подгрузить старые сообщения"),
                Line::from("  /demo          — переключиться в демо-режим"),
                Line::from("  /logout        — выйти из аккаунта"),
                Line::from("  /quit          — закрыть приложение"),
            ];
            let block = Block::default()
                .title(Span::styled(" ✦ Busya TUI — справка ", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.accent))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            frame.render_widget(Paragraph::new(lines), inner);
            app.hits.modal_btns.push(("close".to_string(), rect));
        }
        Modal::MessageAction { msg, is_mine } => {
            let rect = centered_rect(58.min(area.width.saturating_sub(4)), 13, area);
            frame.render_widget(Clear, rect);
            let block = Block::default()
                .title(Span::styled(" ✦ Действие с сообщением ", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.accent))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(1),
                    Constraint::Length(3),
                    Constraint::Length(3),
                    Constraint::Length(3),
                ])
                .split(inner);
            let mut prev = format_message_preview(&msg);
            if prev.chars().count() > 50 {
                prev = prev.chars().take(49).collect::<String>() + "…";
            }
            frame.render_widget(Paragraph::new(Span::styled(prev, Style::default().fg(theme.muted))), rows[0]);
            app.hits.modal_btns.clear();

            let emojis = ["👍", "❤️", "🔥", "😂", "🐱"];
            let r_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints((0..5).map(|_| Constraint::Ratio(1, 5)).collect::<Vec<_>>())
                .split(rows[1]);
            for (i, e) in emojis.iter().enumerate() {
                let r = Rect { x: r_cols[i].x, y: r_cols[i].y, width: r_cols[i].width.saturating_sub(1), height: r_cols[i].height };
                render_button(frame, r, "", e, BtnVariant::Secondary, app.is_hovered(r), theme);
                app.hits.modal_btns.push((format!("react:{e}"), r));
            }

            let a_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Ratio(1, 2), Constraint::Ratio(1, 2)])
                .split(rows[2]);
            let r_reply = Rect { x: a_cols[0].x, y: a_cols[0].y, width: a_cols[0].width.saturating_sub(1), height: a_cols[0].height };
            render_button(frame, r_reply, "↩", "Ответить", BtnVariant::Primary, app.is_hovered(r_reply), theme);
            app.hits.modal_btns.push(("reply".to_string(), r_reply));
            if is_mine && !msg.is_deleted && msg.msg_type == "TEXT" {
                render_button(frame, a_cols[1], "✎", "Изменить", BtnVariant::Secondary, app.is_hovered(a_cols[1]), theme);
                app.hits.modal_btns.push(("edit".to_string(), a_cols[1]));
            }

            let d_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Ratio(1, 3), Constraint::Ratio(1, 3), Constraint::Ratio(1, 3)])
                .split(rows[3]);
            let r_del_me = Rect { x: d_cols[0].x, y: d_cols[0].y, width: d_cols[0].width.saturating_sub(1), height: d_cols[0].height };
            let r_del_all = Rect { x: d_cols[1].x, y: d_cols[1].y, width: d_cols[1].width.saturating_sub(1), height: d_cols[1].height };
            render_button(frame, r_del_me, "🗑", "У меня", BtnVariant::Secondary, app.is_hovered(r_del_me), theme);
            app.hits.modal_btns.push(("delete_me".to_string(), r_del_me));
            if is_mine && !msg.is_deleted {
                render_button(frame, r_del_all, "✕", "У всех", BtnVariant::Danger, app.is_hovered(r_del_all), theme);
                app.hits.modal_btns.push(("delete_all".to_string(), r_del_all));
            }
            render_button(frame, d_cols[2], "", "Закрыть", BtnVariant::Secondary, app.is_hovered(d_cols[2]), theme);
            app.hits.modal_btns.push(("close".to_string(), d_cols[2]));
        }
        Modal::SecretPrompt { title, prompt, is_password, allow_email, input, .. } => {
            let rect = centered_rect(60.min(area.width.saturating_sub(4)), 11, area);
            frame.render_widget(Clear, rect);
            let block = Block::default()
                .title(Span::styled(format!(" ✦ {title} "), Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(theme.accent))
                .style(Style::default().bg(theme.surface));
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(2), Constraint::Length(3), Constraint::Length(3)])
                .split(inner);
            frame.render_widget(Paragraph::new(prompt).style(Style::default().fg(theme.muted)), rows[0]);
            let shown = if is_password {
                "•".repeat(input.chars().count())
            } else {
                input
            };
            frame.render_widget(
                Paragraph::new(format!("{shown}▎")).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default().fg(theme.accent))
                        .style(Style::default().bg(theme.surface2)),
                ),
                rows[1],
            );
            app.hits.modal_btns.clear();
            let b_cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Ratio(1, 3), Constraint::Ratio(1, 3), Constraint::Ratio(1, 3)])
                .split(rows[2]);
            let r_ok = Rect { x: b_cols[0].x, y: b_cols[0].y, width: b_cols[0].width.saturating_sub(1), height: b_cols[0].height };
            let r_mail = Rect { x: b_cols[1].x, y: b_cols[1].y, width: b_cols[1].width.saturating_sub(1), height: b_cols[1].height };
            render_button(frame, r_ok, "✓", "Подтвердить", BtnVariant::Primary, app.is_hovered(r_ok), theme);
            app.hits.modal_btns.push(("submit".to_string(), r_ok));
            if allow_email {
                render_button(frame, r_mail, "✉", "На почту", BtnVariant::Secondary, app.is_hovered(r_mail), theme);
                app.hits.modal_btns.push(("mail".to_string(), r_mail));
            }
            render_button(frame, b_cols[2], "✕", "Отмена", BtnVariant::Danger, app.is_hovered(b_cols[2]), theme);
            app.hits.modal_btns.push(("cancel".to_string(), b_cols[2]));
        }
    }
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(w) / 2,
        y: area.y + area.height.saturating_sub(h) / 2,
        width: w,
        height: h,
    }
}

fn pad_h(r: Rect, p: u16) -> Rect {
    Rect {
        x: r.x + p,
        y: r.y,
        width: r.width.saturating_sub(p * 2),
        height: r.height,
    }
}

fn pad_left(r: Rect, p: u16) -> Rect {
    Rect {
        x: r.x + p,
        y: r.y,
        width: r.width.saturating_sub(p),
        height: r.height,
    }
}
