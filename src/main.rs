//! Entry point for Busya Messenger TUI (Native Rust / Ratatui / Zero-Flicker Engine).

mod animations;
mod api;
mod app;
mod browser;
mod models;
mod qr;
mod realtime;
mod storage;
mod theme;
mod ui;

use std::io::{self, Write};
use std::time::Duration;

use crossterm::event::{DisableMouseCapture, EnableMouseCapture, Event, EventStream};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use futures_util::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;

use crate::api::BusyaApi;
use crate::app::{App, AppEvent};
use crate::qr::print_qr_ansi;
use crate::storage::clear_session;

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
}

async fn check_live() -> Result<(), String> {
    let api = BusyaApi::new();
    let cfg = api.auth_config().await.map_err(|e| e.to_string())?;
    let mut enabled: Vec<String> = cfg
        .get("providers")
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .filter(|(_, v)| v.as_bool() == Some(true))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    enabled.sort();
    println!(
        "\x1b[32mOK\x1b[0m /auth/flow/config — провайдеры ({}): {}",
        enabled.len(),
        enabled.join(", ")
    );

    let data = api.qr_start().await.map_err(|e| e.to_string())?;
    let code = data.get("code").and_then(|v| v.as_str()).unwrap_or("");
    let qr_url = data.get("qrUrl").and_then(|v| v.as_str()).unwrap_or("");
    if code.is_empty() || qr_url.is_empty() {
        return Err(format!("Неожиданный ответ /auth/flow/web/start: {data}"));
    }
    println!("\x1b[32mOK\x1b[0m /auth/flow/web/start — Код: \x1b[1m{code}\x1b[0m");
    print_qr_ansi(qr_url, 2);
    println!("qrUrl: {qr_url}");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--logout") {
        clear_session();
        println!("Сохранённая сессия Busya TUI (Rust) удалена.");
        return Ok(());
    }
    if args.iter().any(|a| a == "--check-live") {
        if let Err(e) = check_live().await {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let demo = args.iter().any(|a| a == "--demo");

    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();
    let mut app = App::new(demo, tx);
    app.start_boot();

    let mut events = EventStream::new();
    let mut tick_interval = tokio::time::interval(Duration::from_millis(33)); // ~30 FPS diff-only

    while !app.should_quit {
        // Synchronized update wrapper prevents tearing/flickering in Windows Terminal, WezTerm, Kitty, etc.
        let _ = io::stdout().write_all(b"\x1b[?2026h");
        terminal.draw(|f| ui::draw(f, &mut app))?;
        let _ = io::stdout().write_all(b"\x1b[?2026l");
        let _ = io::stdout().flush();

        tokio::select! {
            _ = tick_interval.tick() => {
                app.tick();
            }
            Some(ev) = rx.recv() => {
                app.handle_event(ev);
                while let Ok(more) = rx.try_recv() {
                    app.handle_event(more);
                }
            }
            maybe_term = events.next() => {
                if let Some(Ok(ev)) = maybe_term {
                    match ev {
                        Event::Key(k) => app.handle_key(k),
                        Event::Mouse(m) => app.handle_mouse(m),
                        Event::Paste(text) => {
                            if app.screen == app::ScreenMode::Login && app.cabinet_focused {
                                let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
                                for ch in digits.chars() {
                                    if app.cabinet_input.len() < 10 {
                                        app.cabinet_input.push(ch);
                                    }
                                }
                            } else if app.screen == app::ScreenMode::Chat {
                                match app.focus {
                                    app::ChatFocus::Search => app.search_input.push_str(&text),
                                    app::ChatFocus::Composer => app.composer_input.push_str(&text),
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    restore_terminal();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;

    #[test]
    fn test_qr_render() {
        let long_url = "https://busyamessenger.ru/web-login?requestId=9K-klxr1R_SF-xa7k2O82u3dWfgLFPHw88cQDmwUhIA&challenge=E6W9ZWMJNz7-oe-jH4oCL3Wtr8SFaWguDB3h4iOKpsc";
        let lines = qr::render_qr_lines_compact(long_url);
        // 141-byte URL fits in QR Version 7-L (45x45) + 1px vertical quiet zone = 24 half-block rows.
        assert!(lines.len() <= 24, "compact QR too tall: {} rows", lines.len());
        let widths: std::collections::HashSet<usize> = lines.iter().map(|l| l.width()).collect();
        assert_eq!(widths.len(), 1);
    }

    #[test]
    fn test_dpapi_roundtrip() {
        let dir = PathBuf::from(std::env::temp_dir()).join(format!("busya_rs_test_{}", uuid::Uuid::new_v4()));
        let token = "secret-busya-token-123456";
        storage::save_session_at(&dir, token).expect("dpapi save");
        assert_eq!(storage::load_session_at(&dir).as_deref(), Some(token));
        storage::clear_session_at(&dir);
        assert!(storage::load_session_at(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn test_resolve_windows_browser_argv() {
        let url = "https://busyamessenger.ru/login.html?cabinet=1&x=2";
        let argv = browser::resolve_windows_browser_argv(url).expect("default browser");
        assert!(std::path::Path::new(&argv[0]).is_file());
        assert!(argv.iter().any(|p| p.contains(url)));
    }

    #[test]
    fn test_animations_all_states() {
        let t = &theme::THEMES[1];
        for state in [
            animations::BannerState::Idle,
            animations::BannerState::Scanning,
            animations::BannerState::Browser,
            animations::BannerState::Success,
            animations::BannerState::Error,
        ] {
            let lines = animations::render_aurora_banner(14, 82, t, state);
            assert_eq!(lines.len(), 7);
        }
        assert_eq!(animations::render_progress_bar(0.6, 20, t).width(), 20);
        assert!(animations::render_spinner(3, "Тест", t).to_string().contains("Тест"));
        assert!(animations::render_live_wave(5, true, false, 0.8, t).to_string().contains("LIVE"));
        assert!(animations::render_live_wave(5, false, true, 0.0, t).to_string().contains("DEMO"));
        assert!(animations::render_typing_wave(2, "Мария", t).to_string().contains("Мария"));
    }

    #[test]
    fn test_models_sort_and_merge() {
        let mut chats = vec![
            models::Chat { id: "c1".into(), updated_at: "2027-01-01T12:00:00Z".into(), ..Default::default() },
            models::Chat { id: "c2".into(), is_pinned: true, updated_at: "2026-12-01T00:00:00Z".into(), ..Default::default() },
            models::Chat { id: "c3".into(), unread_count: 3, updated_at: "2027-01-01T10:00:00Z".into(), ..Default::default() },
        ];
        models::sort_chats(&mut chats);
        assert_eq!(chats.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["c2", "c3", "c1"]);

        let dead = std::collections::HashSet::new();
        let merged = models::merge_messages(
            &[models::Message { id: "m1".into(), content: "old".into(), created_at: "2027-01-01T10:00:00Z".into(), ..Default::default() }],
            &[
                models::Message { id: "m1".into(), content: "new".into(), created_at: "2027-01-01T10:00:00Z".into(), ..Default::default() },
                models::Message { id: "m2".into(), content: "second".into(), created_at: "2027-01-01T10:01:00Z".into(), ..Default::default() },
            ],
            &dead,
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].content, "new");
    }

    #[tokio::test]
    async fn test_captcha_opens_once_per_flow() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = app::App::new(false, tx);
        assert!(app.mark_stage_opened("flow-abc", "LOGIN_CAPTCHA"));
        assert!(!app.mark_stage_opened("flow-abc", "LOGIN_CAPTCHA"));
        assert!(app.mark_stage_opened("flow-abc", "OAUTH"));
        assert!(app.mark_stage_opened("flow-xyz", "LOGIN_CAPTCHA"));
        app.cancel_browser_flow();
        assert!(app.mark_stage_opened("flow-xyz", "LOGIN_CAPTCHA"));
    }

    #[tokio::test]
    async fn test_oauth_profile_and_failed_stages() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = app::App::new(false, tx);
        app.flow_gen = 1;
        app.browser_active = true;
        app.handle_event(app::AppEvent::FlowUpdate {
            gen: 1,
            resp: serde_json::json!({ "stage": "PROFILE", "flowId": "f1", "proof": "p1" }),
        });
        assert!(!app.browser_active);
        assert!(app.browser_note.contains("не привязан"));

        app.browser_active = true;
        app.handle_event(app::AppEvent::FlowUpdate {
            gen: 1,
            resp: serde_json::json!({ "stage": "FAILED", "flowId": "f2", "proof": "p2" }),
        });
        assert!(!app.browser_active);
        assert!(app.browser_note.contains("не подтвердил"));
    }

    #[tokio::test]
    async fn test_ratatui_login_and_chat_render() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut app = app::App::new(false, tx);
        app.screen = app::ScreenMode::Login;
        app.qr_code = "123456".into();
        app.qr_url = "https://busyamessenger.ru/web-login?requestId=9K-klxr1R_SF-xa7k2O82u3dWfgLFPHw88cQDmwUhIA&challenge=E6W9ZWMJNz7-oe-jH4oCL3Wtr8SFaWguDB3h4iOKpsc".into();

        let backend = TestBackend::new(100, 34);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        assert!(app.hits.tab_browser.width > 0);
        assert!(app.hits.btn_qr_zoom.width > 0);

        // Fullscreen QR at small 80x25 terminal
        app.qr_fullscreen = true;
        let mut small_term = Terminal::new(TestBackend::new(80, 25)).unwrap();
        small_term.draw(|f| ui::draw(f, &mut app)).unwrap();
        app.qr_fullscreen = false;

        app.login_tab = app::LoginTab::Browser;
        terminal.draw(|f| ui::draw(f, &mut app)).unwrap();
        assert!(app.hits.btn_open_cabinet.width > 0);
        assert!(!app.hits.oauth_btns.is_empty());
        assert!(!app.hits.oauth_btns.iter().any(|(id, _)| id == "yandex"));

        app.enter_demo();
        let mut chat_term = Terminal::new(TestBackend::new(120, 36)).unwrap();
        chat_term.draw(|f| ui::draw(f, &mut app)).unwrap();
        assert_eq!(app.hits.chat_rows.len(), 4);
    }
}
