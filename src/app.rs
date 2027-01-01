//! Application state, async event bus, keyboard/mouse handling, and hitboxes.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use serde_json::Value;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::animations::BannerState;
use crate::api::BusyaApi;
use crate::browser::{copy_to_clipboard, open_url_in_browser};
use crate::models::{build_demo_data, merge_messages, parse_message, sort_chats, Chat, Message, Reaction, User};
use crate::realtime::{spawn_realtime, RealtimeCmd, RealtimeEvent};
use crate::storage::{load_prefs, save_prefs, Prefs};
use crate::theme::{theme_index, Theme, THEMES};

pub const OAUTH_PROVIDERS: [(&str, &str); 4] = [
    ("google", "Google"),
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("steam", "Steam"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenMode {
    Boot,
    Login,
    Chat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginTab {
    Qr,
    Browser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFocus {
    Composer,
    Search,
    ChatList,
    Messages,
}

#[derive(Debug, Clone)]
pub enum Modal {
    None,
    Help,
    MessageAction {
        msg: Message,
        is_mine: bool,
    },
    SecretPrompt {
        title: String,
        prompt: String,
        is_password: bool,
        allow_email: bool,
        flow_id: String,
        proof: String,
        stage: String,
        input: String,
    },
}

#[derive(Debug)]
pub enum AppEvent {
    BootSession(Option<User>),
    AuthConfig(HashSet<String>),
    QrStarted {
        gen: u64,
        code: String,
        qr_url: String,
        expires_at: Instant,
        total_secs: f32,
    },
    QrError {
        gen: u64,
        message: String,
    },
    QrStatus {
        gen: u64,
        status: String,
    },
    QrAuthenticated(User),
    OAuthStarted {
        gen: u64,
        provider: String,
        flow_id: String,
        proof: String,
        url: String,
    },
    FlowUpdate {
        gen: u64,
        resp: Value,
    },
    FlowError {
        gen: u64,
        message: String,
    },
    FlowStageHint {
        gen: u64,
        text: String,
    },
    ChatsLoaded(Vec<Chat>),
    MessagesLoaded {
        chat_id: String,
        messages: Vec<Message>,
    },
    MessageSent {
        chat_id: String,
        local_id: String,
        saved: Result<Message, String>,
    },
    MessageEdited {
        chat_id: String,
        msg_id: String,
        content: String,
        res: Result<(), String>,
    },
    MessageDeleted {
        chat_id: String,
        msg_id: String,
        mode: String,
        res: Result<(), String>,
    },
    Realtime(RealtimeEvent),
    Toast(String, bool),
}

#[derive(Debug, Default)]
pub struct UiHits {
    pub tab_qr: Rect,
    pub tab_browser: Rect,
    pub tab_demo: Rect,
    pub btn_qr_refresh: Rect,
    pub btn_qr_zoom: Rect,
    pub btn_switch_browser: Rect,
    pub oauth_btns: Vec<(String, Rect)>,
    pub btn_open_cabinet: Rect,
    pub btn_cabinet_submit: Rect,
    pub cabinet_input: Rect,
    pub btn_reopen: Rect,
    pub btn_copy: Rect,
    pub btn_cancel_browser: Rect,
    pub sidebar_area: Rect,
    pub search_area: Rect,
    pub chat_rows: Vec<(String, Rect)>,
    pub msg_area: Rect,
    pub msg_rows: Vec<(usize, Rect)>,
    pub composer_area: Rect,
    pub send_btn: Rect,
    pub modal_btns: Vec<(String, Rect)>,
}

pub fn rect_contains(r: Rect, col: u16, row: u16) -> bool {
    r.width > 0 && r.height > 0 && col >= r.x && col < r.x + r.width && row >= r.y && row < r.y + r.height
}

pub struct App {
    pub api: BusyaApi,
    pub tx: mpsc::UnboundedSender<AppEvent>,
    pub rt_tx: Option<mpsc::UnboundedSender<RealtimeCmd>>,
    pub should_quit: bool,
    pub frame: u64,
    pub theme_idx: usize,
    pub screen: ScreenMode,
    pub demo: bool,
    pub connected: bool,
    pub signal_boost: f32,

    // Login state
    pub login_tab: LoginTab,
    pub banner_state: BannerState,
    pub enabled_providers: HashSet<String>,
    pub qr_gen: u64,
    pub qr_code: String,
    pub qr_url: String,
    pub qr_expires_at: Option<Instant>,
    pub qr_total_secs: f32,
    pub qr_status: String,
    pub qr_fullscreen: bool,
    pub flow_gen: u64,
    pub flow_polling_gen: u64,
    pub opened_flow_stages: HashSet<(String, String)>,
    pub hover_pos: Option<(u16, u16)>,
    pub browser_active: bool,
    pub browser_status: String,
    pub browser_url: String,
    pub browser_note: String,
    pub cabinet_input: String,
    pub cabinet_focused: bool,

    // Chat state
    pub user: Option<User>,
    pub chats: Vec<Chat>,
    pub messages: HashMap<String, Vec<Message>>,
    pub active_chat_id: Option<String>,
    pub selected_chat_idx: usize,
    pub selected_msg_idx: Option<usize>,
    pub msg_scroll_from_bottom: usize,
    pub sidebar_visible: bool,
    pub focus: ChatFocus,
    pub search_input: String,
    pub composer_input: String,
    pub reply_to: Option<Message>,
    pub editing: Option<Message>,
    pub typing_until: HashMap<String, Instant>,
    pub fresh_msg_ids: HashSet<String>,
    pub tombstones: HashSet<String>,
    pub last_typing_sent: Instant,
    pub modal: Modal,

    // Toast & hitboxes
    pub toast: Option<(String, bool, Instant)>,
    pub hits: UiHits,
    pub last_periodic_refresh: Instant,
}

impl App {
    pub fn new(demo: bool, tx: mpsc::UnboundedSender<AppEvent>) -> Self {
        let prefs = load_prefs();
        let t_idx = prefs.theme.as_deref().map(theme_index).unwrap_or(0);
        let api = BusyaApi::new();
        let enabled: HashSet<String> = OAUTH_PROVIDERS.iter().map(|(id, _)| (*id).to_string()).collect();

        let mut app = Self {
            api,
            tx,
            rt_tx: None,
            should_quit: false,
            frame: 0,
            theme_idx: t_idx,
            screen: if demo { ScreenMode::Chat } else { ScreenMode::Boot },
            demo,
            connected: false,
            signal_boost: 0.0,
            login_tab: LoginTab::Qr,
            banner_state: BannerState::Scanning,
            enabled_providers: enabled,
            qr_gen: 0,
            qr_code: String::new(),
            qr_url: String::new(),
            qr_expires_at: None,
            qr_total_secs: 300.0,
            qr_status: "Запрашиваю QR-код…".to_string(),
            qr_fullscreen: false,
            flow_gen: 0,
            flow_polling_gen: 0,
            opened_flow_stages: HashSet::new(),
            hover_pos: None,
            browser_active: false,
            browser_status: String::new(),
            browser_url: String::new(),
            browser_note: String::new(),
            cabinet_input: String::new(),
            cabinet_focused: false,
            user: None,
            chats: Vec::new(),
            messages: HashMap::new(),
            active_chat_id: None,
            selected_chat_idx: 0,
            selected_msg_idx: None,
            msg_scroll_from_bottom: 0,
            sidebar_visible: true,
            focus: ChatFocus::Composer,
            search_input: String::new(),
            composer_input: String::new(),
            reply_to: None,
            editing: None,
            typing_until: HashMap::new(),
            fresh_msg_ids: HashSet::new(),
            tombstones: HashSet::new(),
            last_typing_sent: Instant::now() - Duration::from_secs(10),
            modal: Modal::None,
            toast: None,
            hits: UiHits::default(),
            last_periodic_refresh: Instant::now(),
        };

        if demo {
            app.enter_demo();
        }
        app
    }

    pub fn theme(&self) -> &'static Theme {
        &THEMES[self.theme_idx % THEMES.len()]
    }

    pub fn cycle_theme(&mut self) {
        self.theme_idx = (self.theme_idx + 1) % THEMES.len();
        let t = self.theme();
        save_prefs(&Prefs {
            theme: Some(t.id.to_string()),
        });
        self.set_toast(format!("Тема: {}", t.label), false);
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_err: bool) {
        self.toast = Some((msg.into(), is_err, Instant::now() + Duration::from_secs(4)));
    }

    pub fn start_boot(&mut self) {
        if self.demo {
            return;
        }
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let mut user_opt = None;
            if api.token().is_some() {
                if let Ok(me) = api.me().await {
                    if let Some(u) = me.get("user") {
                        if let Some(id) = u.get("id").and_then(|v| v.as_str()) {
                            user_opt = Some(User {
                                id: id.to_string(),
                                name: u.get("name").and_then(|v| v.as_str()).unwrap_or("Пользователь").to_string(),
                                username: u.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            });
                        }
                    }
                }
            }
            let _ = tx.send(AppEvent::BootSession(user_opt));
        });
    }

    pub fn enter_demo(&mut self) {
        self.disconnect_realtime();
        self.qr_gen += 1;
        self.flow_gen += 1;
        self.demo = true;
        self.connected = false;
        let (user, chats, messages) = build_demo_data();
        self.active_chat_id = chats.first().map(|c| c.id.clone());
        self.user = Some(user);
        self.chats = chats;
        self.messages = messages;
        self.selected_chat_idx = 0;
        self.msg_scroll_from_bottom = 0;
        self.focus = ChatFocus::Composer;
        self.modal = Modal::None;
        self.screen = ScreenMode::Chat;
    }

    fn show_login(&mut self) {
        self.disconnect_realtime();
        self.screen = ScreenMode::Login;
        self.login_tab = LoginTab::Qr;
        self.banner_state = BannerState::Scanning;
        self.load_auth_config();
        self.start_qr_flow();
    }

    fn load_auth_config(&self) {
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            if let Ok(cfg) = api.auth_config().await {
                if let Some(map) = cfg.get("providers").and_then(|v| v.as_object()) {
                    let enabled: HashSet<String> = map
                        .iter()
                        .filter(|(_, v)| v.as_bool() == Some(true))
                        .map(|(k, _)| k.clone())
                        .collect();
                    if !enabled.is_empty() {
                        let _ = tx.send(AppEvent::AuthConfig(enabled));
                    }
                }
            }
        });
    }

    pub fn start_qr_flow(&mut self) {
        self.qr_gen += 1;
        let gen = self.qr_gen;
        self.qr_code.clear();
        self.qr_url.clear();
        self.qr_expires_at = None;
        self.qr_status = "Запрашиваю QR-код у сервера…".to_string();
        self.banner_state = BannerState::Scanning;

        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let data = match api.qr_start().await {
                Ok(d) => d,
                Err(e) => {
                    let _ = tx.send(AppEvent::QrError { gen, message: e.message });
                    return;
                }
            };
            let code = data.get("code").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let qr_url = data.get("qrUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let exp_ms = data.get("expiresAt").and_then(|v| v.as_i64()).unwrap_or(0);
            let now_ms = Utc::now().timestamp_millis();
            let total_secs = if exp_ms > now_ms {
                ((exp_ms - now_ms) as f32 / 1000.0).max(60.0)
            } else {
                300.0
            };
            let expires_at = Instant::now() + Duration::from_secs_f32(total_secs);
            let _ = tx.send(AppEvent::QrStarted {
                gen,
                code,
                qr_url,
                expires_at,
                total_secs,
            });

            loop {
                if Instant::now() >= expires_at {
                    let _ = tx.send(AppEvent::QrStatus {
                        gen,
                        status: "expired".to_string(),
                    });
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
                if let Ok(ans) = api.qr_status().await {
                    let st = ans
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if st == "authenticated" || st == "claimed" {
                        if let Ok(me) = api.me().await {
                            if let Some(u) = me.get("user") {
                                if let Some(id) = u.get("id").and_then(|v| v.as_str()) {
                                    let _ = tx.send(AppEvent::QrAuthenticated(User {
                                        id: id.to_string(),
                                        name: u.get("name").and_then(|v| v.as_str()).unwrap_or("Пользователь").to_string(),
                                        username: u.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                    }));
                                    return;
                                }
                            }
                        }
                        let _ = tx.send(AppEvent::QrError {
                            gen,
                            message: "Не удалось получить профиль".to_string(),
                        });
                        return;
                    } else if st == "denied" {
                        let _ = tx.send(AppEvent::QrStatus {
                            gen,
                            status: "denied".to_string(),
                        });
                        return;
                    }
                }
            }
        });
    }

    pub fn is_hovered(&self, r: Rect) -> bool {
        match self.hover_pos {
            Some((c, row)) => rect_contains(r, c, row),
            None => false,
        }
    }

    pub fn mark_stage_opened(&mut self, flow_id: &str, stage: &str) -> bool {
        if flow_id.is_empty() {
            return false;
        }
        self.opened_flow_stages
            .insert((flow_id.to_string(), stage.to_string()))
    }

    pub fn start_oauth(&mut self, provider: &str) {
        self.flow_gen += 1;
        let gen = self.flow_gen;
        self.flow_polling_gen = gen;
        self.opened_flow_stages.clear();
        self.browser_active = true;
        self.browser_note.clear();
        self.browser_status = format!("Подготавливаю вход через {provider}…");
        self.banner_state = BannerState::Browser;
        let prov = provider.to_string();
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            match api.oauth_start(&prov).await {
                Ok(resp) => {
                    let flow_id = resp.get("flowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let proof = resp.get("proof").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let url = resp.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let _ = tx.send(AppEvent::OAuthStarted {
                        gen,
                        provider: prov,
                        flow_id: flow_id.clone(),
                        proof: proof.clone(),
                        url,
                    });
                    poll_flow_loop(api, tx, gen, flow_id, proof, "OAUTH").await;
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::FlowError { gen, message: e.message });
                }
            }
        });
    }

    pub fn open_cabinet_browser(&mut self) {
        let url = self.api.cabinet_url();
        self.browser_active = true;
        self.browser_url = url.clone();
        self.browser_status = "Войди в личный кабинет и вставь 10-значный код выше…".to_string();
        self.banner_state = BannerState::Browser;
        self.cabinet_focused = true;
        self.launch_url(&url);
    }

    pub fn submit_cabinet_code(&mut self) {
        let digits: String = self.cabinet_input.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() != 10 {
            self.browser_note = "Нужно ввести ровно 10 цифр кода из личного кабинета.".to_string();
            return;
        }
        self.cabinet_input.clear();
        self.flow_gen += 1;
        let gen = self.flow_gen;
        self.flow_polling_gen = 0;
        self.opened_flow_stages.clear();
        self.browser_active = true;
        self.browser_note.clear();
        self.browser_status = "Проверяю код из личного кабинета…".to_string();
        self.banner_state = BannerState::Browser;
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            match api.cabinet_redeem(&digits).await {
                Ok(resp) => {
                    let _ = tx.send(AppEvent::FlowUpdate { gen, resp });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::FlowError { gen, message: e.message });
                }
            }
        });
    }

    pub fn cancel_browser_flow(&mut self) {
        self.flow_gen += 1;
        self.flow_polling_gen = 0;
        self.opened_flow_stages.clear();
        self.browser_active = false;
        self.browser_status.clear();
        self.browser_url.clear();
        self.browser_note.clear();
        self.banner_state = BannerState::Browser;
    }

    pub fn launch_url(&mut self, url: &str) {
        self.browser_url = url.to_string();
        match open_url_in_browser(url) {
            Ok(via) => self.set_toast(format!("Открыл в браузере ({via})"), false),
            Err(err) => {
                let copied = copy_to_clipboard(url);
                if copied {
                    self.browser_note = format!("Не удалось открыть ({err}). Ссылка скопирована: {url}");
                    self.set_toast("Ссылка скопирована — вставь в браузер!", true);
                } else {
                    self.browser_note = format!("Открой вручную: {url}");
                    self.set_toast("Не удалось открыть браузер", true);
                }
            }
        }
    }

    fn enter_authenticated(&mut self, user: User) {
        self.demo = false;
        self.qr_gen += 1;
        self.flow_gen += 1;
        self.user = Some(user.clone());
        self.chats.clear();
        self.messages.clear();
        self.active_chat_id = None;
        self.tombstones.clear();
        self.modal = Modal::None;
        self.screen = ScreenMode::Chat;
        self.focus = ChatFocus::Composer;
        self.refresh_chats();
        if let Some(tok) = self.api.token() {
            let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
            let (rt_evt_tx, mut rt_evt_rx) = mpsc::unbounded_channel();
            spawn_realtime(user.id, tok, self.api.cookie_header(), cmd_rx, rt_evt_tx);
            self.rt_tx = Some(cmd_tx);
            let app_tx = self.tx.clone();
            tokio::spawn(async move {
                while let Some(ev) = rt_evt_rx.recv().await {
                    if app_tx.send(AppEvent::Realtime(ev)).is_err() {
                        break;
                    }
                }
            });
        }
    }

    fn disconnect_realtime(&mut self) {
        if let Some(tx) = self.rt_tx.take() {
            let _ = tx.send(RealtimeCmd::Disconnect);
        }
        self.connected = false;
    }

    pub fn refresh_chats(&self) {
        if self.demo {
            return;
        }
        let Some(user) = &self.user else { return };
        let uid = user.id.clone();
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            match api.get_chats(&uid).await {
                Ok(chats) => {
                    let _ = tx.send(AppEvent::ChatsLoaded(chats));
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::Toast(e.message, true));
                }
            }
        });
    }

    pub fn load_messages(&self, chat_id: &str, more: bool) {
        if self.demo {
            return;
        }
        let Some(user) = &self.user else { return };
        let uid = user.id.clone();
        let cid = chat_id.to_string();
        let offset = if more {
            self.messages
                .get(&cid)
                .map(|v| v.iter().filter(|m| m.status == "sent").count())
                .unwrap_or(0)
        } else {
            0
        };
        let api = self.api.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            match api.get_messages(&cid, &uid, 80, offset).await {
                Ok(msgs) => {
                    let _ = tx.send(AppEvent::MessagesLoaded { chat_id: cid, messages: msgs });
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::Toast(e.message, true));
                }
            }
        });
    }

    pub fn select_chat(&mut self, chat_id: String) {
        self.reply_to = None;
        self.editing = None;
        self.selected_msg_idx = None;
        self.msg_scroll_from_bottom = 0;
        self.active_chat_id = Some(chat_id.clone());
        if self.demo {
            for c in &mut self.chats {
                if c.id == chat_id {
                    c.unread_count = 0;
                }
            }
        } else {
            self.load_messages(&chat_id, false);
            if let Some(u) = &self.user {
                let api = self.api.clone();
                let uid = u.id.clone();
                let cid = chat_id.clone();
                tokio::spawn(async move {
                    api.mark_read(&cid, &uid).await;
                });
            }
            for c in &mut self.chats {
                if c.id == chat_id {
                    c.unread_count = 0;
                }
            }
        }
    }

    pub fn filtered_chats(&self) -> Vec<&Chat> {
        let q = self.search_input.trim().to_lowercase();
        self.chats
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.username.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn active_chat(&self) -> Option<&Chat> {
        let cid = self.active_chat_id.as_deref()?;
        self.chats.iter().find(|c| c.id == cid)
    }

    pub fn tick(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.signal_boost > 0.0 {
            self.signal_boost = (self.signal_boost - 0.04).max(0.0);
        }
        if let Some((_, _, exp)) = &self.toast {
            if Instant::now() >= *exp {
                self.toast = None;
            }
        }
        if self.screen == ScreenMode::Chat
            && !self.demo
            && self.last_periodic_refresh.elapsed() >= Duration::from_secs(15)
        {
            self.last_periodic_refresh = Instant::now();
            self.refresh_chats();
            if let Some(cid) = self.active_chat_id.clone() {
                self.load_messages(&cid, false);
            }
        }
    }

    pub fn handle_event(&mut self, ev: AppEvent) {
        match ev {
            AppEvent::BootSession(Some(user)) => self.enter_authenticated(user),
            AppEvent::BootSession(None) => self.show_login(),
            AppEvent::AuthConfig(set) => self.enabled_providers = set,
            AppEvent::QrStarted { gen, code, qr_url, expires_at, total_secs } if gen == self.qr_gen => {
                self.qr_code = code;
                self.qr_url = qr_url;
                self.qr_expires_at = Some(expires_at);
                self.qr_total_secs = total_secs;
                self.qr_status = "Жду подтверждения с телефона…".to_string();
                self.banner_state = BannerState::Scanning;
            }
            AppEvent::QrError { gen, message } if gen == self.qr_gen => {
                self.qr_status = format!("Ошибка: {message}");
                self.banner_state = BannerState::Error;
            }
            AppEvent::QrStatus { gen, status } if gen == self.qr_gen => {
                self.banner_state = BannerState::Error;
                self.qr_status = if status == "denied" {
                    "Вход отклонён на телефоне. Нажми [R].".to_string()
                } else {
                    "QR-код истёк. Нажми [R].".to_string()
                };
            }
            AppEvent::QrAuthenticated(user) => {
                self.banner_state = BannerState::Success;
                self.enter_authenticated(user);
            }
            AppEvent::OAuthStarted { gen, provider, flow_id, proof: _, url } if gen == self.flow_gen => {
                self.browser_status = format!("Подтверди вход через {provider} в браузере…");
                if self.mark_stage_opened(&flow_id, "OAUTH") {
                    self.launch_url(&url);
                }
            }
            AppEvent::FlowStageHint { gen, text } if gen == self.flow_gen => {
                self.browser_status = text;
            }
            AppEvent::FlowError { gen, message } if gen == self.flow_gen => {
                self.flow_polling_gen = 0;
                self.browser_active = false;
                self.browser_note = format!("Ошибка: {message}");
                self.banner_state = BannerState::Error;
            }
            AppEvent::FlowUpdate { gen, resp } if gen == self.flow_gen => {
                self.handle_flow_update(gen, resp);
            }
            AppEvent::ChatsLoaded(mut chats) => {
                sort_chats(&mut chats);
                if let Some(rt) = &self.rt_tx {
                    let _ = rt.send(RealtimeCmd::JoinRooms(
                        chats.iter().map(|c| c.id.clone()).collect(),
                    ));
                }
                self.chats = chats;
                if self.active_chat_id.is_none() {
                    if let Some(first) = self.chats.first().map(|c| c.id.clone()) {
                        self.select_chat(first);
                    }
                }
            }
            AppEvent::MessagesLoaded { chat_id, messages } => {
                let prev = self.messages.get(&chat_id).cloned().unwrap_or_default();
                self.messages
                    .insert(chat_id, merge_messages(&prev, &messages, &self.tombstones));
            }
            AppEvent::MessageSent { chat_id, local_id, saved } => {
                match saved {
                    Ok(msg) => {
                        let mut list = self.messages.remove(&chat_id).unwrap_or_default();
                        list.retain(|m| m.id != local_id);
                        self.fresh_msg_ids.insert(msg.id.clone());
                        let merged = merge_messages(&list, &[msg.clone()], &self.tombstones);
                        self.messages.insert(chat_id.clone(), merged);
                        for c in &mut self.chats {
                            if c.id == chat_id {
                                c.updated_at = msg.created_at.clone();
                                c.last_message = Some(msg.clone());
                            }
                        }
                        sort_chats(&mut self.chats);
                        self.signal_boost = 1.0;
                    }
                    Err(err) => {
                        if let Some(list) = self.messages.get_mut(&chat_id) {
                            if let Some(m) = list.iter_mut().find(|m| m.id == local_id) {
                                m.status = "failed".to_string();
                            }
                        }
                        self.set_toast(format!("Не отправлено: {err}"), true);
                    }
                }
            }
            AppEvent::MessageEdited { chat_id, msg_id, content, res } => match res {
                Ok(()) => {
                    if let Some(list) = self.messages.get_mut(&chat_id) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == msg_id) {
                            m.content = content;
                            m.is_edited = true;
                        }
                    }
                }
                Err(e) => self.set_toast(format!("Ошибка правки: {e}"), true),
            },
            AppEvent::MessageDeleted { chat_id, msg_id, mode, res } => match res {
                Ok(()) => {
                    if mode == "FOR_ME" {
                        self.tombstones.insert(msg_id.clone());
                        if let Some(list) = self.messages.get_mut(&chat_id) {
                            list.retain(|m| m.id != msg_id);
                        }
                    } else if let Some(list) = self.messages.get_mut(&chat_id) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == msg_id) {
                            m.content = "Сообщение удалено".to_string();
                            m.is_deleted = true;
                        }
                    }
                }
                Err(e) => self.set_toast(format!("Ошибка удаления: {e}"), true),
            },
            AppEvent::Realtime(rt_ev) => self.handle_realtime(rt_ev),
            AppEvent::Toast(msg, is_err) => self.set_toast(msg, is_err),
            _ => {}
        }
    }

    fn handle_flow_update(&mut self, gen: u64, resp: Value) {
        let stage = resp
            .get("stage")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_uppercase();
        let flow_id = resp.get("flowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let proof = resp.get("proof").and_then(|v| v.as_str()).unwrap_or("").to_string();

        if stage == "DONE" {
            let token = resp.get("accessToken").and_then(|v| v.as_str()).unwrap_or("");
            let user_val = resp.get("user");
            if let (false, Some(u)) = (token.is_empty(), user_val) {
                self.api.set_session_token(token);
                let user = User {
                    id: u.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    name: u.get("name").and_then(|v| v.as_str()).unwrap_or("Пользователь").to_string(),
                    username: u.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                };
                self.banner_state = BannerState::Success;
                self.modal = Modal::None;
                self.enter_authenticated(user);
            } else {
                self.banner_state = BannerState::Error;
                self.browser_status = "Сервер не вернул токен сессии.".to_string();
            }
            return;
        }

        if stage == "LOGIN_CAPTCHA" {
            let curl = self.api.captcha_url(&flow_id, &proof);
            self.browser_url = curl.clone();
            self.browser_status = "Пройди проверку безопасности hCaptcha в браузере…".to_string();
            if self.mark_stage_opened(&flow_id, "LOGIN_CAPTCHA") {
                self.launch_url(&curl);
            }
            if self.flow_polling_gen != gen {
                self.flow_polling_gen = gen;
                let api = self.api.clone();
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    poll_flow_loop(api, tx, gen, flow_id, proof, "LOGIN_CAPTCHA").await;
                });
            }
            return;
        }

        if stage == "PROFILE" {
            self.flow_polling_gen = 0;
            self.browser_active = false;
            self.banner_state = BannerState::Error;
            self.browser_note = "Этот аккаунт сервиса ещё не привязан к Busya. Войди через «Личный кабинет» (почта/пароль) или привяжи сервис в приложении Busya.".to_string();
            return;
        }

        if stage == "FAILED" {
            self.flow_polling_gen = 0;
            self.browser_active = false;
            self.banner_state = BannerState::Error;
            self.browser_note = "Сервис не подтвердил вход. Попробуй снова или войди через «Личный кабинет».".to_string();
            return;
        }

        if stage == "CLOUD" {
            self.modal = Modal::SecretPrompt {
                title: "Облачный пароль".to_string(),
                prompt: "Введи дополнительный облачный пароль Busya:".to_string(),
                is_password: true,
                allow_email: false,
                flow_id,
                proof,
                stage,
                input: String::new(),
            };
            return;
        }

        if stage == "DEVICE" {
            self.modal = Modal::SecretPrompt {
                title: "Подтверждение устройства".to_string(),
                prompt: "Введи 6-значный код из чата «Пароли и коды» или запроси письмо:".to_string(),
                is_password: false,
                allow_email: true,
                flow_id,
                proof,
                stage,
                input: String::new(),
            };
        }
    }

    fn handle_realtime(&mut self, ev: RealtimeEvent) {
        match ev {
            RealtimeEvent::Connection(ok) => {
                self.connected = ok;
                if ok {
                    self.signal_boost = 1.0;
                    self.refresh_chats();
                    if let Some(cid) = self.active_chat_id.clone() {
                        self.load_messages(&cid, false);
                    }
                }
            }
            RealtimeEvent::Event { name, data } => {
                if self.demo || self.user.is_none() {
                    return;
                }
                let my_uid = self.user.as_ref().map(|u| u.id.as_str()).unwrap_or("");
                match name.as_str() {
                    "newMessage" => {
                        let msg = parse_message(&data, "");
                        if msg.chat_id.is_empty() || msg.id.is_empty() {
                            return;
                        }
                        self.fresh_msg_ids.insert(msg.id.clone());
                        let prev = self.messages.get(&msg.chat_id).cloned().unwrap_or_default();
                        self.messages.insert(
                            msg.chat_id.clone(),
                            merge_messages(&prev, &[msg.clone()], &self.tombstones),
                        );
                        let mut found = false;
                        for c in &mut self.chats {
                            if c.id == msg.chat_id {
                                found = true;
                                c.updated_at = msg.created_at.clone();
                                c.last_message = Some(msg.clone());
                                if msg.sender_id != my_uid && Some(&msg.chat_id) != self.active_chat_id.as_ref() {
                                    c.unread_count += 1;
                                }
                            }
                        }
                        sort_chats(&mut self.chats);
                        if !found {
                            self.refresh_chats();
                        }
                        if Some(&msg.chat_id) == self.active_chat_id.as_ref() {
                            let api = self.api.clone();
                            let cid = msg.chat_id.clone();
                            let uid = my_uid.to_string();
                            tokio::spawn(async move { api.mark_read(&cid, &uid).await });
                        }
                        self.signal_boost = 1.0;
                    }
                    "editMessage" => {
                        let mid = data.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let cid = data.get("chatId").and_then(|v| v.as_str()).unwrap_or("");
                        let content = data.get("content").and_then(|v| v.as_str());
                        if let Some(list) = self.messages.get_mut(cid) {
                            if let Some(m) = list.iter_mut().find(|m| m.id == mid) {
                                if let Some(txt) = content {
                                    m.content = txt.to_string();
                                }
                                m.is_edited = true;
                            }
                        }
                        self.signal_boost = 0.7;
                    }
                    "deleteMessage" => {
                        let mid = data.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let mode = data.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if mode == "FOR_ME" {
                            self.tombstones.insert(mid.to_string());
                            for list in self.messages.values_mut() {
                                list.retain(|m| m.id != mid);
                            }
                        } else {
                            for list in self.messages.values_mut() {
                                if let Some(m) = list.iter_mut().find(|m| m.id == mid) {
                                    m.content = "Сообщение удалено".to_string();
                                    m.is_deleted = true;
                                }
                            }
                        }
                    }
                    "userTyping" => {
                        let cid = data.get("chatId").and_then(|v| v.as_str()).unwrap_or("");
                        let uid = data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
                        if !cid.is_empty() && uid != my_uid {
                            if data.get("isTyping").and_then(|v| v.as_bool()) == Some(false) {
                                self.typing_until.remove(cid);
                            } else {
                                self.typing_until
                                    .insert(cid.to_string(), Instant::now() + Duration::from_millis(4500));
                            }
                        }
                    }
                    "userStatus" => {
                        let uid = data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
                        let online = data.get("status").and_then(|v| v.as_str()) == Some("online");
                        for c in &mut self.chats {
                            if c.other_user_id == uid {
                                c.is_online = online;
                            }
                        }
                    }
                    "chat_read_state" => {
                        let cid = data.get("chatId").and_then(|v| v.as_str()).unwrap_or("");
                        for c in &mut self.chats {
                            if c.id == cid {
                                c.unread_count = 0;
                            }
                        }
                    }
                    "messagesRead" => {
                        let cid = data.get("chatId").and_then(|v| v.as_str()).unwrap_or("");
                        let uid = data.get("userId").and_then(|v| v.as_str()).unwrap_or("");
                        if uid != my_uid {
                            if let Some(list) = self.messages.get_mut(cid) {
                                for m in list.iter_mut() {
                                    if m.sender_id == my_uid {
                                        m.is_read = true;
                                    }
                                }
                            }
                        }
                    }
                    "chat_list_state" | "chatUpdated" => {
                        self.refresh_chats();
                    }
                    "reactionUpdated" | "messageReaction" | "messageReactions" => {
                        if let Some(cid) = self.active_chat_id.clone() {
                            self.load_messages(&cid, false);
                        }
                        self.signal_boost = 0.6;
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn submit_composer(&mut self) {
        let raw = self.composer_input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        self.composer_input.clear();
        if raw.starts_with('/') {
            self.handle_slash_command(&raw);
            return;
        }
        let Some(cid) = self.active_chat_id.clone() else {
            self.set_toast("Сначала выбери чат", true);
            return;
        };
        let Some(user) = self.user.clone() else { return };

        if let Some(target) = self.editing.take() {
            if self.demo {
                if let Some(list) = self.messages.get_mut(&cid) {
                    if let Some(m) = list.iter_mut().find(|m| m.id == target.id) {
                        m.content = raw;
                        m.is_edited = true;
                    }
                }
                self.signal_boost = 1.0;
            } else {
                let api = self.api.clone();
                let tx = self.tx.clone();
                let mid = target.id.clone();
                tokio::spawn(async move {
                    let res = api.edit_message(&mid, &user.id, &raw).await.map_err(|e| e.message);
                    let _ = tx.send(AppEvent::MessageEdited { chat_id: cid, msg_id: mid, content: raw, res });
                });
            }
            return;
        }

        let reply_id = self.reply_to.take().map(|m| m.id);
        let local_id = format!("client_{}", Uuid::new_v4().simple());
        let now_iso = Utc::now().to_rfc3339();
        let optimistic = Message {
            id: local_id.clone(),
            chat_id: cid.clone(),
            sender_id: user.id.clone(),
            sender_name: "Вы".to_string(),
            msg_type: "TEXT".to_string(),
            content: raw.clone(),
            created_at: now_iso.clone(),
            reply_to_id: reply_id.clone(),
            status: if self.demo { "sent" } else { "pending" }.to_string(),
            ..Default::default()
        };
        let prev = self.messages.get(&cid).cloned().unwrap_or_default();
        self.fresh_msg_ids.insert(local_id.clone());
        self.messages
            .insert(cid.clone(), merge_messages(&prev, &[optimistic.clone()], &self.tombstones));
        for c in &mut self.chats {
            if c.id == cid {
                c.updated_at = now_iso.clone();
                c.last_message = Some(optimistic.clone());
            }
        }
        sort_chats(&mut self.chats);
        self.msg_scroll_from_bottom = 0;
        self.signal_boost = 1.0;

        if !self.demo {
            let api = self.api.clone();
            let tx = self.tx.clone();
            tokio::spawn(async move {
                let res = api
                    .send_message(&cid, &user.id, &raw, reply_id.as_deref())
                    .await
                    .map_err(|e| e.message);
                let _ = tx.send(AppEvent::MessageSent {
                    chat_id: cid,
                    local_id,
                    saved: res,
                });
            });
        }
    }

    fn handle_slash_command(&mut self, raw: &str) {
        let mut parts = raw.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_lowercase();
        let arg = parts.next().unwrap_or("").trim().to_lowercase();
        match cmd.as_str() {
            "/help" => self.modal = Modal::Help,
            "/theme" => {
                if let Some(idx) = THEMES.iter().position(|t| t.id == arg) {
                    self.theme_idx = idx;
                    save_prefs(&Prefs { theme: Some(THEMES[idx].id.to_string()) });
                    self.set_toast(format!("Тема: {}", THEMES[idx].label), false);
                } else {
                    self.cycle_theme();
                }
            }
            "/refresh" => {
                self.refresh_chats();
                if let Some(cid) = self.active_chat_id.clone() {
                    self.load_messages(&cid, false);
                }
                self.set_toast("Обновлено", false);
            }
            "/older" => {
                if let Some(cid) = self.active_chat_id.clone() {
                    self.load_messages(&cid, true);
                }
            }
            "/demo" => self.enter_demo(),
            "/logout" => self.logout(),
            "/quit" => self.should_quit = true,
            _ => self.set_toast(format!("Неизвестная команда: {cmd} (/help)"), true),
        }
    }

    pub fn logout(&mut self) {
        self.disconnect_realtime();
        if !self.demo {
            let api = self.api.clone();
            tokio::spawn(async move { api.logout().await });
        }
        self.user = None;
        self.chats.clear();
        self.messages.clear();
        self.active_chat_id = None;
        self.demo = false;
        self.show_login();
    }

    pub fn perform_modal_action(&mut self, action: &str) {
        if let Modal::Help = self.modal {
            self.modal = Modal::None;
            return;
        }
        if let Modal::SecretPrompt { flow_id, proof, stage, input, .. } = self.modal.clone() {
            match action {
                "cancel" => {
                    self.modal = Modal::None;
                    self.cancel_browser_flow();
                }
                "mail" => {
                    let api = self.api.clone();
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        match api.flow_device_request_email(&flow_id, &proof).await {
                            Ok(_) => { let _ = tx.send(AppEvent::Toast("Код отправлен на почту!".to_string(), false)); }
                            Err(e) => { let _ = tx.send(AppEvent::Toast(e.message, true)); }
                        }
                    });
                }
                "submit" => {
                    let val = input.trim().to_string();
                    if val.is_empty() {
                        return;
                    }
                    let gen = self.flow_gen;
                    let api = self.api.clone();
                    let tx = self.tx.clone();
                    self.modal = Modal::None;
                    tokio::spawn(async move {
                        let res = if stage == "CLOUD" {
                            api.flow_cloud_verify(&flow_id, &proof, &val).await
                        } else {
                            api.flow_device_verify(&flow_id, &proof, &val).await
                        };
                        match res {
                            Ok(resp) => { let _ = tx.send(AppEvent::FlowUpdate { gen, resp }); }
                            Err(e) => { let _ = tx.send(AppEvent::FlowError { gen, message: e.message }); }
                        }
                    });
                }
                _ => {}
            }
            return;
        }
        if let Modal::MessageAction { msg, .. } = self.modal.clone() {
            self.modal = Modal::None;
            let Some(cid) = self.active_chat_id.clone() else { return };
            let Some(user) = self.user.clone() else { return };
            if action == "close" {
                return;
            }
            if action == "reply" {
                self.editing = None;
                self.reply_to = Some(msg);
                self.focus = ChatFocus::Composer;
                return;
            }
            if action == "edit" {
                self.reply_to = None;
                self.composer_input = msg.content.clone();
                self.editing = Some(msg);
                self.focus = ChatFocus::Composer;
                return;
            }
            if let Some(emoji) = action.strip_prefix("react:") {
                if self.demo {
                    if let Some(list) = self.messages.get_mut(&cid) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == msg.id) {
                            if let Some(pos) = m.reactions.iter().position(|r| r.emoji == emoji && r.user_id == user.id) {
                                m.reactions.remove(pos);
                            } else {
                                m.reactions.push(Reaction {
                                    emoji: emoji.to_string(),
                                    user_id: user.id.clone(),
                                });
                            }
                        }
                    }
                } else if let Some(rt) = &self.rt_tx {
                    let _ = rt.send(RealtimeCmd::ToggleReaction {
                        chat_id: cid,
                        message_id: msg.id,
                        emoji: emoji.to_string(),
                    });
                }
                return;
            }
            if action == "delete_me" || action == "delete_all" {
                let mode = if action == "delete_me" { "FOR_ME" } else { "FOR_EVERYONE" };
                if self.demo {
                    if mode == "FOR_ME" {
                        self.tombstones.insert(msg.id.clone());
                        if let Some(list) = self.messages.get_mut(&cid) {
                            list.retain(|m| m.id != msg.id);
                        }
                    } else if let Some(list) = self.messages.get_mut(&cid) {
                        if let Some(m) = list.iter_mut().find(|m| m.id == msg.id) {
                            m.content = "Сообщение удалено".to_string();
                            m.is_deleted = true;
                        }
                    }
                } else {
                    let api = self.api.clone();
                    let tx = self.tx.clone();
                    let mid = msg.id.clone();
                    let mode_s = mode.to_string();
                    tokio::spawn(async move {
                        let res = api.delete_message(&mid, &user.id, &mode_s).await.map_err(|e| e.message);
                        let _ = tx.send(AppEvent::MessageDeleted {
                            chat_id: cid,
                            msg_id: mid,
                            mode: mode_s,
                            res,
                        });
                    });
                }
            }
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
            self.should_quit = true;
            return;
        }

        // Handle active modal first
        match &mut self.modal {
            Modal::Help => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::F(1) | KeyCode::Char('q')) {
                    self.modal = Modal::None;
                }
                return;
            }
            Modal::MessageAction { .. } => {
                if key.code == KeyCode::Esc {
                    self.modal = Modal::None;
                }
                return;
            }
            Modal::SecretPrompt { input, .. } => {
                match key.code {
                    KeyCode::Esc => self.perform_modal_action("cancel"),
                    KeyCode::Enter => self.perform_modal_action("submit"),
                    KeyCode::Backspace => { input.pop(); }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => input.push(c),
                    _ => {}
                }
                return;
            }
            Modal::None => {}
        }

        match self.screen {
            ScreenMode::Boot => {
                if key.code == KeyCode::Char('q') {
                    self.should_quit = true;
                }
            }
            ScreenMode::Login => self.handle_login_key(key),
            ScreenMode::Chat => self.handle_chat_key(key),
        }
    }

    fn handle_login_key(&mut self, key: KeyEvent) {
        if self.login_tab == LoginTab::Browser && self.cabinet_focused {
            match key.code {
                KeyCode::Esc => {
                    self.cabinet_focused = false;
                }
                KeyCode::Enter => {
                    self.cabinet_focused = false;
                    self.submit_cabinet_code();
                }
                KeyCode::Backspace => {
                    self.cabinet_input.pop();
                }
                KeyCode::Char(c) if c.is_ascii_digit() && self.cabinet_input.len() < 10 => {
                    self.cabinet_input.push(c);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('1') => {
                self.qr_fullscreen = false;
                self.login_tab = LoginTab::Qr;
                self.banner_state = BannerState::Scanning;
            }
            KeyCode::Char('2') => {
                self.qr_fullscreen = false;
                self.login_tab = LoginTab::Browser;
                self.banner_state = BannerState::Browser;
            }
            KeyCode::Char('3') | KeyCode::Char('d') => {
                self.qr_fullscreen = false;
                self.enter_demo();
            }
            KeyCode::Char('z') if self.login_tab == LoginTab::Qr => {
                self.qr_fullscreen = !self.qr_fullscreen;
            }
            KeyCode::Char('r') => self.start_qr_flow(),
            KeyCode::Char('t') => self.cycle_theme(),
            KeyCode::Char('o') if !self.browser_url.is_empty() => {
                let u = self.browser_url.clone();
                self.launch_url(&u);
            }
            KeyCode::Char('c') if !self.browser_url.is_empty() => {
                if copy_to_clipboard(&self.browser_url) {
                    self.set_toast("Ссылка скопирована в буфер", false);
                }
            }
            KeyCode::Esc if self.qr_fullscreen => self.qr_fullscreen = false,
            KeyCode::Esc if self.browser_active => self.cancel_browser_flow(),
            KeyCode::Char('q') => self.should_quit = true,
            _ => {}
        }
    }

    fn handle_chat_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl {
            match key.code {
                KeyCode::Char('k') => {
                    self.sidebar_visible = true;
                    self.focus = ChatFocus::Search;
                    return;
                }
                KeyCode::Char('b') => {
                    self.sidebar_visible = !self.sidebar_visible;
                    return;
                }
                KeyCode::Char('t') => {
                    self.cycle_theme();
                    return;
                }
                KeyCode::Char('r') => {
                    self.refresh_chats();
                    if let Some(cid) = self.active_chat_id.clone() {
                        self.load_messages(&cid, false);
                    }
                    self.set_toast("Обновлено", false);
                    return;
                }
                KeyCode::Char('a') => {
                    self.open_message_modal();
                    return;
                }
                _ => {}
            }
        }
        if key.code == KeyCode::F(1) {
            self.modal = Modal::Help;
            return;
        }
        if key.code == KeyCode::Esc {
            self.reply_to = None;
            self.editing = None;
            self.focus = ChatFocus::Composer;
            return;
        }

        match self.focus {
            ChatFocus::Search => match key.code {
                KeyCode::Enter => {
                    let target = self.filtered_chats().first().map(|c| c.id.clone());
                    if let Some(cid) = target {
                        self.select_chat(cid);
                    }
                    self.focus = ChatFocus::Composer;
                }
                KeyCode::Backspace => { self.search_input.pop(); }
                KeyCode::Down => self.focus = ChatFocus::ChatList,
                KeyCode::Char(c) => self.search_input.push(c),
                _ => {}
            },
            ChatFocus::ChatList => {
                let ids: Vec<String> = self.filtered_chats().iter().map(|c| c.id.clone()).collect();
                match key.code {
                    KeyCode::Up => self.selected_chat_idx = self.selected_chat_idx.saturating_sub(1),
                    KeyCode::Down if !ids.is_empty() => {
                        self.selected_chat_idx = (self.selected_chat_idx + 1).min(ids.len() - 1);
                    }
                    KeyCode::Enter => {
                        if let Some(cid) = ids.get(self.selected_chat_idx) {
                            self.select_chat(cid.clone());
                            self.focus = ChatFocus::Composer;
                        }
                    }
                    KeyCode::Tab => self.focus = ChatFocus::Composer,
                    _ => {}
                }
            }
            ChatFocus::Messages => {
                let count = self
                    .active_chat_id
                    .as_deref()
                    .and_then(|cid| self.messages.get(cid))
                    .map(|v| v.len())
                    .unwrap_or(0);
                match key.code {
                    KeyCode::Up => {
                        self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_add(2);
                        if count > 0 {
                            let cur = self.selected_msg_idx.unwrap_or(count - 1);
                            self.selected_msg_idx = Some(cur.saturating_sub(1));
                        }
                    }
                    KeyCode::Down => {
                        self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_sub(2);
                        if count > 0 {
                            let cur = self.selected_msg_idx.unwrap_or(count - 1);
                            self.selected_msg_idx = Some((cur + 1).min(count - 1));
                        }
                    }
                    KeyCode::Enter => self.open_message_modal(),
                    KeyCode::Tab => self.focus = ChatFocus::Composer,
                    _ => {}
                }
            }
            ChatFocus::Composer => match key.code {
                KeyCode::Enter => self.submit_composer(),
                KeyCode::Backspace => { self.composer_input.pop(); }
                KeyCode::Up => {
                    self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_add(2);
                }
                KeyCode::Down => {
                    self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_sub(2);
                }
                KeyCode::Tab => self.focus = ChatFocus::ChatList,
                KeyCode::Char(c) => {
                    self.composer_input.push(c);
                    if !self.demo
                        && !self.composer_input.starts_with('/')
                        && self.last_typing_sent.elapsed() >= Duration::from_secs(3)
                    {
                        self.last_typing_sent = Instant::now();
                        if let (Some(rt), Some(cid), Some(u)) =
                            (&self.rt_tx, &self.active_chat_id, &self.user)
                        {
                            let _ = rt.send(RealtimeCmd::Typing {
                                chat_id: cid.clone(),
                                user_id: u.id.clone(),
                                is_typing: true,
                            });
                        }
                    }
                }
                _ => {}
            },
        }
    }

    pub fn open_message_modal(&mut self) {
        let Some(cid) = self.active_chat_id.as_deref() else { return };
        let Some(list) = self.messages.get(cid) else { return };
        if list.is_empty() {
            self.set_toast("В чате пока нет сообщений", true);
            return;
        }
        let idx = self.selected_msg_idx.unwrap_or(list.len() - 1).min(list.len() - 1);
        let msg = list[idx].clone();
        let is_mine = self.user.as_ref().map(|u| u.id == msg.sender_id).unwrap_or(false);
        self.modal = Modal::MessageAction { msg, is_mine };
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        let col = mouse.column;
        let row = mouse.row;
        match mouse.kind {
            MouseEventKind::Moved => {
                self.hover_pos = Some((col, row));
            }
            MouseEventKind::ScrollUp if self.screen == ScreenMode::Chat => {
                self.hover_pos = Some((col, row));
                if rect_contains(self.hits.msg_area, col, row) {
                    self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_add(3);
                }
            }
            MouseEventKind::ScrollDown if self.screen == ScreenMode::Chat => {
                self.hover_pos = Some((col, row));
                if rect_contains(self.hits.msg_area, col, row) {
                    self.msg_scroll_from_bottom = self.msg_scroll_from_bottom.saturating_sub(3);
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.hover_pos = Some((col, row));
                // Modal clicks take priority
                if !matches!(self.modal, Modal::None) {
                    for (action, rect) in self.hits.modal_btns.clone() {
                        if rect_contains(rect, col, row) {
                            self.perform_modal_action(&action);
                            return;
                        }
                    }
                    return;
                }

                if self.screen == ScreenMode::Login {
                    if self.qr_fullscreen {
                        self.qr_fullscreen = false;
                        return;
                    }
                    if rect_contains(self.hits.tab_qr, col, row) {
                        self.login_tab = LoginTab::Qr;
                        self.cabinet_focused = false;
                        self.banner_state = BannerState::Scanning;
                    } else if rect_contains(self.hits.tab_browser, col, row)
                        || rect_contains(self.hits.btn_switch_browser, col, row)
                    {
                        self.login_tab = LoginTab::Browser;
                        self.cabinet_focused = false;
                        self.banner_state = BannerState::Browser;
                    } else if rect_contains(self.hits.tab_demo, col, row) {
                        self.enter_demo();
                    } else if rect_contains(self.hits.btn_qr_refresh, col, row) {
                        self.start_qr_flow();
                    } else if rect_contains(self.hits.btn_qr_zoom, col, row) {
                        self.qr_fullscreen = true;
                    } else if rect_contains(self.hits.btn_open_cabinet, col, row) {
                        self.open_cabinet_browser();
                    } else if rect_contains(self.hits.cabinet_input, col, row) {
                        self.cabinet_focused = true;
                    } else if rect_contains(self.hits.btn_cabinet_submit, col, row) {
                        self.cabinet_focused = false;
                        self.submit_cabinet_code();
                    } else if rect_contains(self.hits.btn_reopen, col, row) && !self.browser_url.is_empty() {
                        let u = self.browser_url.clone();
                        self.launch_url(&u);
                    } else if rect_contains(self.hits.btn_copy, col, row) && !self.browser_url.is_empty() {
                        if copy_to_clipboard(&self.browser_url) {
                            self.set_toast("Ссылка скопирована!", false);
                        }
                    } else if rect_contains(self.hits.btn_cancel_browser, col, row) {
                        self.cancel_browser_flow();
                    } else {
                        for (pid, rect) in self.hits.oauth_btns.clone() {
                            if rect_contains(rect, col, row) {
                                self.cabinet_focused = false;
                                self.start_oauth(&pid);
                                return;
                            }
                        }
                        self.cabinet_focused = false;
                    }
                    return;
                }

                if self.screen == ScreenMode::Chat {
                    if rect_contains(self.hits.search_area, col, row) {
                        self.focus = ChatFocus::Search;
                    } else if rect_contains(self.hits.composer_area, col, row) {
                        self.focus = ChatFocus::Composer;
                    } else if rect_contains(self.hits.send_btn, col, row) {
                        self.submit_composer();
                    } else {
                        for (cid, rect) in self.hits.chat_rows.clone() {
                            if rect_contains(rect, col, row) {
                                self.select_chat(cid);
                                self.focus = ChatFocus::Composer;
                                return;
                            }
                        }
                        for (idx, rect) in self.hits.msg_rows.clone() {
                            if rect_contains(rect, col, row) {
                                self.selected_msg_idx = Some(idx);
                                self.open_message_modal();
                                return;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

async fn poll_flow_loop(
    api: BusyaApi,
    tx: mpsc::UnboundedSender<AppEvent>,
    gen: u64,
    flow_id: String,
    proof: String,
    initial_stage: &str,
) {
    let mut captcha_emitted = initial_stage == "LOGIN_CAPTCHA";
    let mut exchanging_emitted = false;
    let mut last_stage = initial_stage.to_string();
    for _ in 0..240 {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        match api.flow_status(&flow_id, &proof).await {
            Ok(resp) => {
                let stage = resp
                    .get("stage")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_uppercase();
                if matches!(stage.as_str(), "DONE" | "CLOUD" | "DEVICE" | "PROFILE" | "FAILED") {
                    let _ = tx.send(AppEvent::FlowUpdate { gen, resp });
                    return;
                }
                if stage == "LOGIN_CAPTCHA" {
                    if !captcha_emitted {
                        captcha_emitted = true;
                        last_stage = stage;
                        let _ = tx.send(AppEvent::FlowUpdate { gen, resp });
                    }
                    // Keep polling in this SAME loop until captcha completes (never respawn/re-open!).
                    continue;
                }
                if stage == "EXCHANGING" && !exchanging_emitted {
                    exchanging_emitted = true;
                    let _ = tx.send(AppEvent::FlowStageHint {
                        gen,
                        text: "Проверяю ответ сервиса…".to_string(),
                    });
                }
                if stage != last_stage {
                    last_stage = stage;
                }
            }
            Err(err) => {
                if matches!(err.status, Some(400) | Some(401)) {
                    let _ = tx.send(AppEvent::FlowError {
                        gen,
                        message: err.message,
                    });
                    return;
                }
            }
        }
    }
    let _ = tx.send(AppEvent::FlowError {
        gen,
        message: "Время ожидания входа истекло.".to_string(),
    });
}
