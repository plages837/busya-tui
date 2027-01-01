//! Async HTTP client for Busya Messenger (https://busyamessenger.ru).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, COOKIE, ORIGIN, SET_COOKIE, USER_AGENT};
use reqwest::{Client, Method};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::{normalize_chat, parse_message, Chat, Message};
use crate::storage::{clear_session, load_session, save_session};

pub const ORIGIN_URL: &str = "https://busyamessenger.ru";
const UA: &str = "BusyaTUI-RS/1.0";
const SESSION_COOKIE: &str = "busya_web_session";

#[derive(Debug, Clone)]
pub struct ApiError {
    pub message: String,
    pub status: Option<u16>,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

#[derive(Clone)]
pub struct BusyaApi {
    http: Client,
    origin: String,
    cookies: Arc<Mutex<HashMap<String, String>>>,
}

impl BusyaApi {
    pub fn new() -> Self {
        let mut initial = HashMap::new();
        if let Some(tok) = load_session() {
            initial.insert(SESSION_COOKIE.to_string(), tok);
        }
        let http = Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client build");
        Self {
            http,
            origin: ORIGIN_URL.to_string(),
            cookies: Arc::new(Mutex::new(initial)),
        }
    }

    pub fn token(&self) -> Option<String> {
        self.cookies
            .lock()
            .ok()
            .and_then(|c| c.get(SESSION_COOKIE).cloned())
            .filter(|s| !s.is_empty())
    }

    pub fn set_session_token(&self, token: &str) {
        let clean = token.trim();
        if clean.is_empty() {
            return;
        }
        if let Ok(mut map) = self.cookies.lock() {
            map.insert(SESSION_COOKIE.to_string(), clean.to_string());
        }
        let _ = save_session(clean);
    }

    pub fn clear_tokens(&self) {
        if let Ok(mut map) = self.cookies.lock() {
            map.clear();
        }
        clear_session();
    }

    pub fn cookie_header(&self) -> String {
        self.cookies
            .lock()
            .map(|map| {
                map.iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            })
            .unwrap_or_default()
    }

    pub fn captcha_url(&self, flow_id: &str, proof: &str) -> String {
        format!(
            "{}/auth/flow/captcha?flowId={}&proof={}",
            self.origin,
            urlencoding::encode(flow_id),
            urlencoding::encode(proof)
        )
    }

    pub fn cabinet_url(&self) -> String {
        format!("{}/login.html?cabinet=1", self.origin)
    }

    fn capture_set_cookies(&self, headers: &reqwest::header::HeaderMap) {
        let mut session_to_save: Option<String> = None;
        if let Ok(mut map) = self.cookies.lock() {
            for val in headers.get_all(SET_COOKIE) {
                if let Ok(s) = val.to_str() {
                    if let Some(kv) = s.split(';').next() {
                        if let Some((k, v)) = kv.split_once('=') {
                            let key = k.trim();
                            let value = v.trim();
                            if value.is_empty() {
                                map.remove(key);
                            } else {
                                map.insert(key.to_string(), value.to_string());
                                if key == SESSION_COOKIE {
                                    session_to_save = Some(value.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(tok) = session_to_save {
            let _ = save_session(&tok);
        }
    }

    pub async fn request(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, ApiError> {
        let url = format!("{}{}", self.origin, path);
        let mut req = self
            .http
            .request(method, &url)
            .header(ORIGIN, &self.origin)
            .header(USER_AGENT, UA);

        let cookie_hdr = self.cookie_header();
        if !cookie_hdr.is_empty() {
            req = req.header(COOKIE, cookie_hdr);
        }
        if let Some(tok) = self.token() {
            req = req.header(AUTHORIZATION, format!("Bearer {tok}"));
        }
        if let Some(b) = body {
            req = req.json(&b);
        }

        let resp = req.send().await.map_err(|e| ApiError {
            message: format!("Ошибка сети: {e}"),
            status: None,
        })?;
        let status = resp.status().as_u16();
        self.capture_set_cookies(resp.headers());

        let text = resp.text().await.unwrap_or_default();
        let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

        if !(200..300).contains(&status) || data.get("error").is_some() {
            let msg = data
                .get("message")
                .and_then(|v| v.as_str())
                .or_else(|| data.get("error").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("Ошибка сервера ({status})"));
            return Err(ApiError {
                message: msg,
                status: Some(status),
            });
        }
        Ok(data)
    }

    pub async fn auth_config(&self) -> Result<Value, ApiError> {
        self.request(Method::GET, "/auth/flow/config", None).await
    }

    pub async fn qr_start(&self) -> Result<Value, ApiError> {
        self.request(Method::POST, "/auth/flow/web/start", Some(json!({}))).await
    }

    pub async fn qr_status(&self) -> Result<Value, ApiError> {
        self.request(Method::GET, "/auth/flow/web/status", None).await
    }

    pub async fn oauth_start(&self, provider: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/oauth/start",
            Some(json!({ "provider": provider, "device": "Busya TUI" })),
        )
        .await
    }

    pub async fn cabinet_redeem(&self, code: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/cabinet/redeem",
            Some(json!({ "code": code, "device": "Busya TUI" })),
        )
        .await
    }

    pub async fn flow_status(&self, flow_id: &str, proof: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/status",
            Some(json!({ "flowId": flow_id, "proof": proof })),
        )
        .await
    }

    pub async fn flow_cloud_verify(&self, flow_id: &str, proof: &str, password: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/cloud/verify",
            Some(json!({ "flowId": flow_id, "proof": proof, "password": password })),
        )
        .await
    }

    pub async fn flow_device_verify(&self, flow_id: &str, proof: &str, code: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/device/verify",
            Some(json!({ "flowId": flow_id, "proof": proof, "code": code })),
        )
        .await
    }

    pub async fn flow_device_request_email(&self, flow_id: &str, proof: &str) -> Result<Value, ApiError> {
        self.request(
            Method::POST,
            "/auth/flow/device/request-email",
            Some(json!({ "flowId": flow_id, "proof": proof, "device": "Busya TUI" })),
        )
        .await
    }

    pub async fn me(&self) -> Result<Value, ApiError> {
        self.request(Method::GET, "/auth/flow/web/me", None).await
    }

    pub async fn logout(&self) {
        let _ = self
            .request(Method::POST, "/auth/flow/web/logout", Some(json!({})))
            .await;
        self.clear_tokens();
    }

    pub async fn get_chats(&self, user_id: &str) -> Result<Vec<Chat>, ApiError> {
        let raw = self
            .request(Method::GET, &format!("/chats/{}", urlencoding::encode(user_id)), None)
            .await?;
        let arr = raw
            .as_array()
            .or_else(|| raw.get("chats").and_then(|v| v.as_array()))
            .cloned()
            .unwrap_or_default();

        let mut meta_map: HashMap<String, Value> = HashMap::new();
        if let Ok(meta) = self.request(Method::GET, "/auth/flow/studio/chat-list", None).await {
            if let Some(items) = meta.get("items").and_then(|v| v.as_array()) {
                for item in items {
                    if let Some(cid) = item.get("chatId").and_then(|v| v.as_str()) {
                        meta_map.insert(cid.to_string(), item.clone());
                    }
                }
            }
        }

        let mut chats = Vec::new();
        for item in &arr {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let chat = normalize_chat(item, meta_map.get(id));
            if !chat.hidden {
                chats.push(chat);
            }
        }
        Ok(chats)
    }

    pub async fn get_messages(
        &self,
        chat_id: &str,
        user_id: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Message>, ApiError> {
        let path = format!(
            "/messages/{}?userId={}&limit={limit}&offset={offset}",
            urlencoding::encode(chat_id),
            urlencoding::encode(user_id),
        );
        let data = self.request(Method::GET, &path, None).await?;
        let arr = data
            .as_array()
            .or_else(|| data.get("messages").and_then(|v| v.as_array()))
            .cloned()
            .unwrap_or_default();
        Ok(arr.iter().map(|v| parse_message(v, chat_id)).collect())
    }

    pub async fn send_message(
        &self,
        chat_id: &str,
        user_id: &str,
        content: &str,
        reply_to_id: Option<&str>,
    ) -> Result<Message, ApiError> {
        let mut body = json!({
            "chatId": chat_id,
            "senderId": user_id,
            "type": "TEXT",
            "content": content,
            "clientMessageId": Uuid::new_v4().to_string(),
        });
        if let Some(rid) = reply_to_id {
            body["replyToId"] = json!(rid);
        }
        let saved = self.request(Method::POST, "/messages", Some(body)).await?;
        Ok(parse_message(&saved, chat_id))
    }

    pub async fn edit_message(&self, msg_id: &str, user_id: &str, content: &str) -> Result<(), ApiError> {
        self.request(
            Method::PUT,
            &format!("/messages/{}", urlencoding::encode(msg_id)),
            Some(json!({ "userId": user_id, "content": content })),
        )
        .await?;
        Ok(())
    }

    pub async fn delete_message(&self, msg_id: &str, user_id: &str, mode: &str) -> Result<(), ApiError> {
        self.request(
            Method::POST,
            "/messages/action/delete",
            Some(json!({ "id": msg_id, "userId": user_id, "type": mode })),
        )
        .await?;
        Ok(())
    }

    pub async fn mark_read(&self, chat_id: &str, user_id: &str) {
        let _ = self
            .request(
                Method::POST,
                "/messages/read",
                Some(json!({ "chatId": chat_id, "userId": user_id, "shareReceipts": true })),
            )
            .await;
    }
}
