//! Minimal, rock-solid Engine.IO v4 / Socket.IO v4 WebSocket client.

use std::collections::HashSet;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tokio_tungstenite::connect_async;

use crate::api::ORIGIN_URL;

#[derive(Debug, Clone)]
pub enum RealtimeCmd {
    JoinRooms(Vec<String>),
    Typing { chat_id: String, user_id: String, is_typing: bool },
    ToggleReaction { chat_id: String, message_id: String, emoji: String },
    Disconnect,
}

#[derive(Debug, Clone)]
pub enum RealtimeEvent {
    Connection(bool),
    Event { name: String, data: Value },
}

pub fn spawn_realtime(
    user_id: String,
    token: String,
    cookie_header: String,
    mut cmd_rx: mpsc::UnboundedReceiver<RealtimeCmd>,
    evt_tx: mpsc::UnboundedSender<RealtimeEvent>,
) {
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(1);
        let mut rooms: HashSet<String> = HashSet::new();

        loop {
            let ws_url = format!(
                "wss://busyamessenger.ru/socket.io/?EIO=4&transport=websocket&userId={}",
                urlencoding::encode(&user_id)
            );
            let req = match ws_url.into_client_request() {
                Ok(mut r) => {
                    let headers = r.headers_mut();
                    let _ = headers.insert("Origin", ORIGIN_URL.parse().unwrap());
                    let _ = headers.insert("User-Agent", "BusyaTUI-RS/1.0".parse().unwrap());
                    if !cookie_header.is_empty() {
                        if let Ok(hv) = cookie_header.parse() {
                            headers.insert("Cookie", hv);
                        }
                    }
                    r
                }
                Err(_) => {
                    let _ = evt_tx.send(RealtimeEvent::Connection(false));
                    tokio::time::sleep(backoff).await;
                    continue;
                }
            };

            let ws_stream = match connect_async(req).await {
                Ok((stream, _)) => stream,
                Err(_) => {
                    let _ = evt_tx.send(RealtimeEvent::Connection(false));
                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        cmd = cmd_rx.recv() => match cmd {
                            Some(RealtimeCmd::JoinRooms(list)) => { for id in list { rooms.insert(id); } }
                            Some(RealtimeCmd::Disconnect) | None => return,
                            _ => {}
                        }
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(15));
                    continue;
                }
            };

            backoff = Duration::from_secs(1);
            let (mut write, mut read) = ws_stream.split();
            let mut namespace_ready = false;

            loop {
                tokio::select! {
                    msg = read.next() => {
                        match msg {
                            Some(Ok(WsMsg::Text(txt))) => {
                                let s = txt.as_str();
                                if s.starts_with('0') {
                                    // Engine.IO open -> send Socket.IO connect with token
                                    let auth = format!("40{}", json!({ "token": token }));
                                    if write.send(WsMsg::Text(auth.into())).await.is_err() {
                                        break;
                                    }
                                } else if s == "2" {
                                    // Engine.IO ping -> pong
                                    if write.send(WsMsg::Text("3".into())).await.is_err() {
                                        break;
                                    }
                                } else if s.starts_with("40") {
                                    namespace_ready = true;
                                    let _ = evt_tx.send(RealtimeEvent::Connection(true));
                                    for rid in &rooms {
                                        let pkt = format!("42{}", json!(["joinChat", rid]));
                                        let _ = write.send(WsMsg::Text(pkt.into())).await;
                                    }
                                } else if let Some(json_part) = s.strip_prefix("42") {
                                    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(json_part) {
                                        if let Some(name) = arr.first().and_then(|v| v.as_str()) {
                                            let data = arr.get(1).cloned().unwrap_or(Value::Null);
                                            let _ = evt_tx.send(RealtimeEvent::Event {
                                                name: name.to_string(),
                                                data,
                                            });
                                        }
                                    }
                                }
                            }
                            Some(Ok(WsMsg::Ping(payload))) => {
                                let _ = write.send(WsMsg::Pong(payload)).await;
                            }
                            Some(Ok(WsMsg::Close(_))) | Some(Err(_)) | None => break,
                            _ => {}
                        }
                    }
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(RealtimeCmd::JoinRooms(list)) => {
                                for rid in list {
                                    if rid.is_empty() { continue; }
                                    let is_new = rooms.insert(rid.clone());
                                    if is_new && namespace_ready {
                                        let pkt = format!("42{}", json!(["joinChat", rid]));
                                        let _ = write.send(WsMsg::Text(pkt.into())).await;
                                    }
                                }
                            }
                            Some(RealtimeCmd::Typing { chat_id, user_id, is_typing }) => {
                                if namespace_ready {
                                    let pkt = format!("42{}", json!(["typing", { "chatId": chat_id, "userId": user_id, "isTyping": is_typing }]));
                                    let _ = write.send(WsMsg::Text(pkt.into())).await;
                                }
                            }
                            Some(RealtimeCmd::ToggleReaction { chat_id, message_id, emoji }) => {
                                if namespace_ready {
                                    let pkt = format!("42{}", json!(["toggleReaction", { "chatId": chat_id, "messageId": message_id, "emoji": emoji }]));
                                    let _ = write.send(WsMsg::Text(pkt.into())).await;
                                }
                            }
                            Some(RealtimeCmd::Disconnect) | None => {
                                let _ = write.close().await;
                                return;
                            }
                        }
                    }
                }
            }

            let _ = evt_tx.send(RealtimeEvent::Connection(false));
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(15));
        }
    });
}
