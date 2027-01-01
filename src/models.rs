//! Data models, sorting, normalization, formatting, and demo workspace.

use chrono::{DateTime, Duration, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub username: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub msg_type: String,
    pub content: String,
    pub caption: String,
    pub file_name: String,
    pub created_at: String,
    pub reply_to_id: Option<String>,
    pub is_edited: bool,
    pub is_deleted: bool,
    pub is_read: bool,
    pub status: String, // "pending", "sent", "failed"
    pub reactions: Vec<Reaction>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub name: String,
    pub username: String,
    pub chat_type: String,
    pub other_user_id: String,
    pub unread_count: u32,
    pub is_pinned: bool,
    pub is_online: bool,
    pub updated_at: String,
    pub last_message: Option<Message>,
    pub hidden: bool,
}

pub fn parse_stamp(iso: &str) -> i64 {
    DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

pub fn format_time(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn format_day_label(iso: &str) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(iso) else {
        return String::new();
    };
    let local = dt.with_timezone(&Local).date_naive();
    let today = Local::now().date_naive();
    if local == today {
        return "Сегодня".to_string();
    }
    if local == today - Duration::days(1) {
        return "Вчера".to_string();
    }
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let m = (local.format("%m").to_string().parse::<usize>().unwrap_or(1)).clamp(1, 12);
    format!("{} {}", local.format("%d").to_string().trim_start_matches('0'), MONTHS[m - 1])
}

pub fn format_message_preview(msg: &Message) -> String {
    if msg.is_deleted {
        return "Сообщение удалено".to_string();
    }
    let mtype = msg.msg_type.to_uppercase();
    if mtype == "TEXT" || mtype.is_empty() {
        let s = msg.content.replace('\n', " ");
        if s.trim().is_empty() {
            "Пустое сообщение".to_string()
        } else {
            s
        }
    } else {
        let badge = match mtype.as_str() {
            "IMAGE" => "🖼 Фото".to_string(),
            "VIDEO" => "🎬 Видео".to_string(),
            "VOICE" => "🎤 Голосовое".to_string(),
            "AUDIO" => "🎵 Аудио".to_string(),
            "FILE" => {
                if msg.file_name.is_empty() {
                    "📎 Файл".to_string()
                } else {
                    format!("📎 {}", msg.file_name)
                }
            }
            "STICKER" => "🌟 Стикер".to_string(),
            "CALL" => "📞 Звонок".to_string(),
            _ => format!("[{mtype}]"),
        };
        if msg.caption.trim().is_empty() {
            badge
        } else {
            format!("{badge}: {}", msg.caption.trim())
        }
    }
}

pub fn chat_monogram(chat: &Chat) -> String {
    match chat.chat_type.as_str() {
        "SAVED" => return "★ ".to_string(),
        "CHANNEL" => return "◈ ".to_string(),
        _ => {}
    }
    let words: Vec<&str> = chat.name.split_whitespace().collect();
    if words.len() >= 2 {
        let a = words[0].chars().next().unwrap_or('Б');
        let b = words[1].chars().next().unwrap_or(' ');
        format!("{a}{b}").to_uppercase()
    } else {
        let chars: String = chat.name.chars().take(2).collect();
        if chars.is_empty() {
            "Б".to_string()
        } else {
            chars.to_uppercase()
        }
    }
}

pub fn format_code_spaced(code: &str) -> String {
    let c = code.trim();
    if c.len() == 6 {
        let chars: Vec<char> = c.chars().collect();
        return format!(
            "{} {} {}  ·  {} {} {}",
            chars[0], chars[1], chars[2], chars[3], chars[4], chars[5]
        );
    }
    if c.len() == 10 {
        return format!("{} · {}", &c[..5], &c[5..]);
    }
    if c.is_empty() {
        "· · ·   · · ·".to_string()
    } else {
        c.to_string()
    }
}

pub fn parse_message(raw: &Value, fallback_chat_id: &str) -> Message {
    let s = |k: &str| raw.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let b = |k: &str| raw.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let sender = raw.get("sender");
    let sender_name = sender
        .and_then(|v| v.get("name").or_else(|| v.get("username")))
        .and_then(|v| v.as_str())
        .or_else(|| raw.get("senderName").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let reactions = raw
        .get("reactions")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|r| {
                    let emoji = r.get("emoji")?.as_str()?.to_string();
                    let user_id = r
                        .get("userId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    Some(Reaction { emoji, user_id })
                })
                .collect()
        })
        .unwrap_or_default();

    let chat_id = {
        let c = s("chatId");
        if c.is_empty() {
            fallback_chat_id.to_string()
        } else {
            c
        }
    };
    Message {
        id: s("id"),
        chat_id,
        sender_id: s("senderId"),
        sender_name,
        msg_type: {
            let t = s("type");
            if t.is_empty() {
                "TEXT".to_string()
            } else {
                t.to_uppercase()
            }
        },
        content: s("content"),
        caption: s("caption"),
        file_name: s("fileName"),
        created_at: s("createdAt"),
        reply_to_id: raw
            .get("replyToId")
            .and_then(|v| v.as_str())
            .filter(|x| !x.is_empty())
            .map(|x| x.to_string()),
        is_edited: b("isEdited"),
        is_deleted: b("isDeleted"),
        is_read: b("isRead"),
        status: "sent".to_string(),
        reactions,
    }
}

pub fn normalize_chat(raw: &Value, meta: Option<&Value>) -> Chat {
    fn pick_str<'a>(v: &'a Value, k: &str) -> &'a str {
        v.get(k).and_then(|x| x.as_str()).unwrap_or("")
    }
    let other_id = pick_str(raw, "otherUserId").to_string();
    let mut member_name = String::new();
    let mut member_user = String::new();
    if let Some(members) = raw.get("members").and_then(|v| v.as_array()) {
        for m in members {
            let uid = m
                .get("userId")
                .or_else(|| m.get("user").and_then(|u| u.get("id")))
                .or_else(|| m.get("id"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !other_id.is_empty() && uid == other_id {
                let u = m.get("user").unwrap_or(m);
                member_name = pick_str(u, "name").to_string();
                member_user = pick_str(u, "username").to_string();
                break;
            }
        }
    }

    let id = pick_str(raw, "id").to_string();
    let name = {
        let n = pick_str(raw, "name");
        if !n.is_empty() {
            n.to_string()
        } else if !member_name.is_empty() {
            member_name
        } else if !member_user.is_empty() {
            member_user.clone()
        } else {
            "Чат".to_string()
        }
    };
    let username = {
        let u = pick_str(raw, "username");
        if !u.is_empty() {
            u.to_string()
        } else {
            member_user
        }
    };
    let is_pinned_val = |v: &Value| {
        matches!(
            v.get("isPinned"),
            Some(Value::Bool(true)) | Some(Value::Number(_)) | Some(Value::String(_))
        ) && !matches!(
            v.get("isPinned"),
            Some(Value::Number(n)) if n.as_i64() == Some(0)
        ) && !matches!(
            v.get("isPinned"),
            Some(Value::String(s)) if s == "0" || s.is_empty()
        )
    };
    let is_pinned = is_pinned_val(raw) || meta.map(is_pinned_val).unwrap_or(false);
    let hidden = meta
        .and_then(|m| m.get("hiddenAt"))
        .map(|v| !v.is_null() && v.as_str().map(|s| !s.is_empty()).unwrap_or(true))
        .unwrap_or(false);
    let unread = raw
        .get("unreadCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let last_message = raw
        .get("messages")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .map(|m| parse_message(m, &id));

    Chat {
        id,
        name,
        username,
        chat_type: {
            let t = pick_str(raw, "type");
            if t.is_empty() {
                "PRIVATE".to_string()
            } else {
                t.to_uppercase()
            }
        },
        other_user_id: other_id,
        unread_count: unread,
        is_pinned,
        is_online: raw.get("isOnline").and_then(|v| v.as_bool()).unwrap_or(false),
        updated_at: pick_str(raw, "updatedAt").to_string(),
        last_message,
        hidden,
    }
}

pub fn sort_chats(chats: &mut [Chat]) {
    chats.sort_by(|a, b| {
        let time_a = a
            .last_message
            .as_ref()
            .map(|m| parse_stamp(&m.created_at))
            .filter(|&t| t > 0)
            .unwrap_or_else(|| parse_stamp(&a.updated_at));
        let time_b = b
            .last_message
            .as_ref()
            .map(|m| parse_stamp(&m.created_at))
            .filter(|&t| t > 0)
            .unwrap_or_else(|| parse_stamp(&b.updated_at));
        b.is_pinned
            .cmp(&a.is_pinned)
            .then_with(|| (b.unread_count > 0).cmp(&(a.unread_count > 0)))
            .then_with(|| time_b.cmp(&time_a))
            .then_with(|| a.id.cmp(&b.id))
    });
}

pub fn merge_messages(
    existing: &[Message],
    incoming: &[Message],
    tombstones: &std::collections::HashSet<String>,
) -> Vec<Message> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, Message> = BTreeMap::new();
    for m in existing {
        if !m.id.is_empty() && !tombstones.contains(&m.id) {
            map.insert(m.id.clone(), m.clone());
        }
    }
    for m in incoming {
        if !m.id.is_empty() && !tombstones.contains(&m.id) {
            map.insert(m.id.clone(), m.clone());
        }
    }
    let mut items: Vec<Message> = map.into_values().collect();
    items.sort_by(|a, b| parse_stamp(&a.created_at).cmp(&parse_stamp(&b.created_at)).then_with(|| a.id.cmp(&b.id)));
    items
}

pub fn build_demo_data() -> (
    User,
    Vec<Chat>,
    std::collections::HashMap<String, Vec<Message>>,
) {
    use std::collections::HashMap;
    let now = Utc::now();
    let ts = |mins: i64| (now - Duration::minutes(mins)).to_rfc3339();
    let uid = "demo-user";
    let maria_id = "demo-maria";
    let user = User {
        id: uid.to_string(),
        name: "Александр".to_string(),
        username: "alex".to_string(),
    };

    let maria_msgs = vec![
        Message {
            id: "demo-m1".into(),
            chat_id: "demo-chat-maria".into(),
            sender_id: maria_id.into(),
            sender_name: "Мария".into(),
            msg_type: "TEXT".into(),
            content: "Привет! Это реально нативный Rust без мерцания? ⚡".into(),
            created_at: ts(95),
            status: "sent".into(),
            ..Default::default()
        },
        Message {
            id: "demo-m2".into(),
            chat_id: "demo-chat-maria".into(),
            sender_id: uid.into(),
            sender_name: "Вы".into(),
            msg_type: "TEXT".into(),
            content: "Да! Ratatui + diff-буфер + Synchronized Update — 0 перезагрузок экрана и ~10 МБ RAM.".into(),
            created_at: ts(92),
            reply_to_id: Some("demo-m1".into()),
            is_read: true,
            status: "sent".into(),
            ..Default::default()
        },
        Message {
            id: "demo-m3".into(),
            chat_id: "demo-chat-maria".into(),
            sender_id: maria_id.into(),
            sender_name: "Мария".into(),
            msg_type: "TEXT".into(),
            content: "Огонь! Нажми Ctrl+T чтобы переключить TrueColor-тему или просто напиши сюда.".into(),
            created_at: ts(3),
            status: "sent".into(),
            reactions: vec![Reaction {
                emoji: "🔥".into(),
                user_id: uid.into(),
            }],
            ..Default::default()
        },
    ];

    let team_msgs = vec![
        Message {
            id: "demo-t1".into(),
            chat_id: "demo-chat-team".into(),
            sender_id: "demo-dev".into(),
            sender_name: "Денис".into(),
            msg_type: "TEXT".into(),
            content: "Релиз 6.1.65 залит на сервер ✅".into(),
            created_at: ts(180),
            status: "sent".into(),
            ..Default::default()
        },
        Message {
            id: "demo-t2".into(),
            chat_id: "demo-chat-team".into(),
            sender_id: maria_id.into(),
            sender_name: "Мария".into(),
            msg_type: "TEXT".into(),
            content: "Отлично, теперь тестируем нативный Rust TUI!".into(),
            created_at: ts(120),
            status: "sent".into(),
            ..Default::default()
        },
    ];

    let saved_msgs = vec![Message {
        id: "demo-s1".into(),
        chat_id: "demo-chat-saved".into(),
        sender_id: uid.into(),
        sender_name: "Вы".into(),
        msg_type: "TEXT".into(),
        content: "Ctrl+K поиск · Ctrl+B панель · Ctrl+T тема · Ctrl+A меню сообщения · F1 помощь".into(),
        created_at: ts(1500),
        is_read: true,
        status: "sent".into(),
        ..Default::default()
    }];

    let news_msgs = vec![Message {
        id: "demo-c1".into(),
        chat_id: "demo-chat-news".into(),
        sender_id: "demo-official".into(),
        sender_name: "Новости Busya".into(),
        msg_type: "TEXT".into(),
        content: "Добро пожаловать в Busya TUI (Rust Edition)! /help — список команд.".into(),
        created_at: ts(3000),
        status: "sent".into(),
        ..Default::default()
    }];

    let mut chats = vec![
        Chat {
            id: "demo-chat-maria".into(),
            name: "Мария".into(),
            username: "maria".into(),
            chat_type: "PRIVATE".into(),
            other_user_id: maria_id.into(),
            unread_count: 1,
            is_pinned: true,
            is_online: true,
            updated_at: maria_msgs.last().unwrap().created_at.clone(),
            last_message: maria_msgs.last().cloned(),
            hidden: false,
        },
        Chat {
            id: "demo-chat-team".into(),
            name: "Команда Busya".into(),
            username: "busya_team".into(),
            chat_type: "GROUP".into(),
            unread_count: 2,
            updated_at: team_msgs.last().unwrap().created_at.clone(),
            last_message: team_msgs.last().cloned(),
            ..Default::default()
        },
        Chat {
            id: "demo-chat-saved".into(),
            name: "Избранное".into(),
            chat_type: "SAVED".into(),
            is_pinned: true,
            updated_at: saved_msgs.last().unwrap().created_at.clone(),
            last_message: saved_msgs.last().cloned(),
            ..Default::default()
        },
        Chat {
            id: "demo-chat-news".into(),
            name: "Новости Busya".into(),
            username: "busya_news".into(),
            chat_type: "CHANNEL".into(),
            updated_at: news_msgs.last().unwrap().created_at.clone(),
            last_message: news_msgs.last().cloned(),
            ..Default::default()
        },
    ];
    sort_chats(&mut chats);

    let mut messages = HashMap::new();
    messages.insert("demo-chat-maria".into(), maria_msgs);
    messages.insert("demo-chat-team".into(), team_msgs);
    messages.insert("demo-chat-saved".into(), saved_msgs);
    messages.insert("demo-chat-news".into(), news_msgs);
    (user, chats, messages)
}
