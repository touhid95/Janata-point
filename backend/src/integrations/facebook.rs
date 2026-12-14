//! Facebook Page integration: Messenger + Page comments (Meta Graph API).
//!
//! Env: `FB_VERIFY_TOKEN` (webhook handshake), `FB_APP_SECRET` (signature check),
//! `FB_PAGE_ACCESS_TOKEN` (sending), `FB_PAGE_ID` (ignore our own comments).
//! Webhook URL: GET/POST https://<your-domain>/v1/webhooks/facebook
//! Subscribe the Page to: `messages`, `messaging_postbacks`, `message_echoes`, `feed`.
//! Without a page token everything is logged instead of sent (dry run).

use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;

use crate::{
    config::Config,
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Debug, Deserialize)]
pub struct HubVerifyQuery {
    #[serde(rename = "hub.mode")]
    pub mode: Option<String>,
    #[serde(rename = "hub.verify_token")]
    pub verify_token: Option<String>,
    #[serde(rename = "hub.challenge")]
    pub challenge: Option<String>,
}

pub fn verify_webhook(cfg: &Config, q: &HubVerifyQuery) -> AppResult<String> {
    let mode = q.mode.as_deref().unwrap_or("");
    let token = q.verify_token.as_deref().unwrap_or("");
    if mode == "subscribe" && !cfg.fb_verify_token.is_empty() && token == cfg.fb_verify_token {
        Ok(q.challenge.clone().unwrap_or_else(|| "OK".to_string()))
    } else {
        Err(AppError::forbidden("INVALID_VERIFY_TOKEN", "Facebook webhook verification token mismatch"))
    }
}

/// Checks `X-Hub-Signature-256: sha256=<hex>` against FB_APP_SECRET.
/// Without a secret configured (development) every payload is accepted, with a warning.
pub fn signature_ok(cfg: &Config, header: Option<&str>, body: &[u8]) -> bool {
    if cfg.fb_app_secret.is_empty() {
        tracing::warn!("FB_APP_SECRET not set: Facebook webhook signature NOT checked (development only)");
        return true;
    }
    let Some(sig) = header.and_then(|h| h.strip_prefix("sha256=")) else { return false };
    let Ok(expected) = hex::decode(sig) else { return false };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(cfg.fb_app_secret.as_bytes()) else { return false };
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

/// What the webhook told us, normalised.
#[derive(Debug, Clone)]
pub enum FbEvent {
    /// A customer wrote (or tapped a button) in Messenger.
    Message {
        psid: String,
        mid: String,
        text: String,
        image_urls: Vec<String>,
        /// Button payload (quick reply / postback), e.g. "WANT:<service id>".
        payload: Option<String>,
        /// The message this one replies to.
        reply_to_mid: Option<String>,
    },
    /// Something the Page sent (from our API or from Business Suite by a staff member).
    Echo { psid: String, mid: String, text: String },
    /// A new comment on a Page post.
    Comment {
        comment_id: String,
        post_id: String,
        parent_id: Option<String>,
        from_id: String,
        from_name: String,
        text: String,
    },
}

pub fn parse_events(payload: &Value) -> Vec<FbEvent> {
    let mut out = Vec::new();
    let Some(entries) = payload.get("entry").and_then(Value::as_array) else { return out };
    for entry in entries {
        for ev in entry.get("messaging").and_then(Value::as_array).into_iter().flatten() {
            let s = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or("").to_string();
            if let Some(pb) = ev.get("postback") {
                let psid = s(ev.pointer("/sender/id"));
                if psid.is_empty() {
                    continue;
                }
                out.push(FbEvent::Message {
                    psid,
                    mid: s(pb.get("mid")),
                    text: s(pb.get("title")),
                    image_urls: vec![],
                    payload: pb.get("payload").and_then(Value::as_str).map(str::to_string),
                    reply_to_mid: None,
                });
                continue;
            }
            let Some(msg) = ev.get("message") else { continue };
            let mid = s(msg.get("mid"));
            let text = s(msg.get("text")).trim().to_string();
            if msg.get("is_echo").and_then(Value::as_bool).unwrap_or(false) {
                let psid = s(ev.pointer("/recipient/id"));
                if !psid.is_empty() && !mid.is_empty() {
                    out.push(FbEvent::Echo { psid, mid, text });
                }
                continue;
            }
            let psid = s(ev.pointer("/sender/id"));
            let image_urls: Vec<String> = msg
                .get("attachments")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|a| a.get("type").and_then(Value::as_str) == Some("image"))
                .filter_map(|a| a.pointer("/payload/url").and_then(Value::as_str).map(str::to_string))
                .collect();
            if psid.is_empty() || mid.is_empty() || (text.is_empty() && image_urls.is_empty()) {
                continue;
            }
            out.push(FbEvent::Message {
                psid,
                mid,
                text,
                image_urls,
                payload: msg.pointer("/quick_reply/payload").and_then(Value::as_str).map(str::to_string),
                reply_to_mid: msg.pointer("/reply_to/mid").and_then(Value::as_str).map(str::to_string),
            });
        }
        for ch in entry.get("changes").and_then(Value::as_array).into_iter().flatten() {
            if ch.get("field").and_then(Value::as_str) != Some("feed") {
                continue;
            }
            let Some(v) = ch.get("value") else { continue };
            if v.get("item").and_then(Value::as_str) != Some("comment") || v.get("verb").and_then(Value::as_str) != Some("add") {
                continue;
            }
            let g = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            let comment_id = g("comment_id");
            let from_id = v.pointer("/from/id").and_then(Value::as_str).unwrap_or("").to_string();
            let text = g("message").trim().to_string();
            if comment_id.is_empty() || from_id.is_empty() || text.is_empty() {
                continue;
            }
            let parent = g("parent_id");
            let post = g("post_id");
            out.push(FbEvent::Comment {
                comment_id,
                parent_id: (!parent.is_empty() && parent != post).then_some(parent),
                post_id: post,
                from_id,
                from_name: v.pointer("/from/name").and_then(Value::as_str).unwrap_or("").to_string(),
                text,
            });
        }
    }
    out
}

/// One outgoing Messenger message.
pub enum Outgoing<'a> {
    Text(&'a str),
    /// Text with up to 13 quick-reply buttons.
    Choices { text: &'a str, options: &'a [String] },
    /// Horizontal cards (generic template, max 10).
    Cards(&'a [Card]),
}

pub struct Card {
    pub title: String,
    pub subtitle: String,
    pub image_url: Option<String>,
    /// Postback payload for the "I want this" button.
    pub want_payload: String,
    pub details_url: Option<String>,
}

fn dry_run(cfg: &Config) -> bool {
    cfg.fb_page_access_token.trim().is_empty()
}

async fn post_graph(st: &AppState, path: &str, body: Value) -> Result<Value, String> {
    let cfg = &st.cfg;
    if dry_run(cfg) {
        tracing::info!(path, body = %body, "Facebook (dry run; set FB_PAGE_ACCESS_TOKEN to send)");
        return Ok(json!({ "message_id": format!("dry-{}", uuid::Uuid::new_v4()), "id": format!("dry-{}", uuid::Uuid::new_v4()) }));
    }
    post_graph_with(st, cfg.fb_page_access_token.as_str(), path, body).await
}

/// POST to the Graph API with a given access token (a Page token from "Log in with Facebook").
async fn post_graph_with(st: &AppState, token: &str, path: &str, body: Value) -> Result<Value, String> {
    let cfg = &st.cfg;
    let url = format!("{}/{}", cfg.fb_graph_base, path.trim_start_matches('/'));
    let resp = st
        .http
        .post(&url)
        .query(&[("access_token", token)])
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("unknown error").to_string();
        tracing::warn!(%status, error = %msg, path, "Facebook API call failed");
        return Err(msg);
    }
    Ok(v)
}

fn message_json(out: &Outgoing) -> Value {
    match out {
        Outgoing::Text(t) => json!({ "text": t }),
        Outgoing::Choices { text, options } => json!({
            "text": text,
            "quick_replies": options.iter().take(13).map(|o| {
                let title: String = o.chars().take(20).collect();
                json!({ "content_type": "text", "title": title, "payload": format!("CHOICE:{o}") })
            }).collect::<Vec<_>>()
        }),
        Outgoing::Cards(cards) => json!({
            "attachment": { "type": "template", "payload": {
                "template_type": "generic",
                "elements": cards.iter().take(10).map(|c| {
                    let mut buttons = vec![json!({ "type": "postback", "title": "এটি নিতে চাই", "payload": c.want_payload })];
                    if let Some(u) = &c.details_url {
                        buttons.push(json!({ "type": "web_url", "title": "বিস্তারিত", "url": u }));
                    }
                    let mut el = json!({
                        "title": c.title.chars().take(80).collect::<String>(),
                        "subtitle": c.subtitle.chars().take(80).collect::<String>(),
                        "buttons": buttons,
                    });
                    if let Some(img) = &c.image_url { el["image_url"] = json!(img); }
                    el
                }).collect::<Vec<_>>()
            }}
        }),
    }
}

/// Send to a Messenger user (PSID). Long text is split at 1900 characters.
/// Returns the Messenger message ids.
pub async fn send(st: &AppState, psid: &str, out: Outgoing<'_>) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    let parts: Vec<Value> = match &out {
        Outgoing::Text(t) => split_text(t).into_iter().map(|p| json!({ "text": p })).collect(),
        _ => vec![message_json(&out)],
    };
    for m in parts {
        let v = post_graph(
            st,
            "me/messages",
            json!({ "recipient": { "id": psid }, "messaging_type": "RESPONSE", "message": m }),
        )
        .await?;
        if let Some(id) = v.get("message_id").and_then(Value::as_str) {
            ids.push(id.to_string());
        }
    }
    Ok(ids)
}

/// Private reply to a commenter: opens a Messenger thread with them (once per comment, within 7 days).
/// Returns (message id, the commenter's PSID) so the comment and the inbox can be joined.
pub async fn private_reply(st: &AppState, comment_id: &str, text: &str) -> Result<(Option<String>, Option<String>), String> {
    let v = post_graph(
        st,
        "me/messages",
        json!({ "recipient": { "comment_id": comment_id }, "message": { "text": text } }),
    )
    .await?;
    Ok((
        v.get("message_id").and_then(Value::as_str).map(str::to_string),
        v.get("recipient_id").and_then(Value::as_str).map(str::to_string),
    ))
}

/// Public reply under a comment.
pub async fn reply_to_comment(st: &AppState, comment_id: &str, text: &str) -> Result<Option<String>, String> {
    let v = post_graph(st, &format!("{comment_id}/comments"), json!({ "message": text })).await?;
    Ok(v.get("id").and_then(Value::as_str).map(str::to_string))
}

/// "Seen" then "typing…" so the customer sees a human-like reply.
pub async fn sender_action(st: &AppState, psid: &str, action: &str) {
    let _ = post_graph(st, "me/messages", json!({ "recipient": { "id": psid }, "sender_action": action })).await;
}

/// The post's text, for the agent's context when someone comments.
pub async fn post_text(st: &AppState, post_id: &str) -> Option<String> {
    if dry_run(&st.cfg) {
        return None;
    }
    let url = format!("{}/{}", st.cfg.fb_graph_base, post_id);
    let v: Value = st
        .http
        .get(&url)
        .query(&[("fields", "message"), ("access_token", st.cfg.fb_page_access_token.as_str())])
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    v.get("message").and_then(Value::as_str).map(str::to_string)
}

/// The customer's name from their Messenger profile.
pub async fn profile_name(st: &AppState, psid: &str) -> Option<String> {
    if dry_run(&st.cfg) {
        return None;
    }
    let url = format!("{}/{}", st.cfg.fb_graph_base, psid);
    let v: Value = st
        .http
        .get(&url)
        .query(&[("fields", "first_name,last_name"), ("access_token", st.cfg.fb_page_access_token.as_str())])
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let first = v.get("first_name").and_then(Value::as_str).unwrap_or("");
    let last = v.get("last_name").and_then(Value::as_str).unwrap_or("");
    let n = format!("{first} {last}").trim().to_string();
    (!n.is_empty()).then_some(n)
}

/// Legacy/compatibility inbound Messenger message record used by `/v1/webhooks/facebook`.
#[derive(Debug, Clone)]
pub struct InboundFbMessage {
    pub sender_psid: String,
    pub text: String,
    pub raw_event: Value,
}

/// Extract inbound non-echo text messages from Meta Messenger `entry[].messaging[]`.
pub fn extract_messages(payload: &Value) -> Vec<InboundFbMessage> {
    let mut out = Vec::new();
    let Some(entries) = payload.get("entry").and_then(Value::as_array) else {
        return out;
    };
    for entry in entries {
        for ev in entry.get("messaging").and_then(Value::as_array).into_iter().flatten() {
            let Some(msg) = ev.get("message") else { continue };
            if msg.get("is_echo").and_then(Value::as_bool).unwrap_or(false) {
                continue;
            }
            let Some(text) = msg.get("text").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            let Some(psid) = ev.pointer("/sender/id").and_then(Value::as_str) else {
                continue;
            };
            out.push(InboundFbMessage {
                sender_psid: psid.to_string(),
                text: text.to_string(),
                raw_event: ev.clone(),
            });
        }
    }
    out
}

/// Compatibility dry-run/log helper when responding to `message_orders` without `AppState`.
pub async fn send_page_reply(cfg: &Config, recipient_psid: &str, text: &str) {
    let payload = json!({
        "recipient": { "id": recipient_psid },
        "messaging_type": "RESPONSE",
        "message": { "text": text }
    });
    if dry_run(cfg) {
        tracing::info!(psid = recipient_psid, %payload, "Facebook Page reply (dry-run; set FB_PAGE_ACCESS_TOKEN to dispatch live)");
    } else {
        tracing::info!(psid = recipient_psid, %payload, "Facebook Page reply prepared");
    }
}

/// The Page that posts go to and its Page token: the Page the admin connected with "Log in with
/// Facebook" (table `facebook_connection`, UC-30), else `FB_PAGE_ID` + `FB_PAGE_ACCESS_TOKEN`.
/// None = no Page, so posts are only logged (dry run).
pub async fn page_for_posting(st: &AppState) -> Option<(String, String)> {
    let connected: Option<(String, String)> = sqlx::query_as("SELECT page_id, page_token FROM facebook_connection WHERE id = 1")
        .fetch_optional(&st.db)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read facebook_connection");
            None
        });
    if connected.is_some() {
        return connected;
    }
    let token = st.cfg.fb_page_access_token.trim();
    if token.is_empty() {
        None
    } else {
        Some((page_ref(&st.cfg).to_string(), token.to_string()))
    }
}

/// Publish a post to the Facebook Page (`{page}/photos` with a picture, else `{page}/feed`).
/// Without a Page (see `page_for_posting`) it is only logged and a `dry-…` id is returned.
pub async fn publish_page_post(st: &AppState, message: &str, image_url: Option<&str>) -> Result<String, String> {
    let Some((page_id, token)) = page_for_posting(st).await else {
        tracing::info!(message, image_url, "Facebook post (dry run; connect a Page in Auto-post or set FB_PAGE_ACCESS_TOKEN)");
        return Ok(format!("dry-{}", uuid::Uuid::new_v4()));
    };
    let page_id = page_id.as_str();
    let abs_img = image_url
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| {
            if u.starts_with("http://") || u.starts_with("https://") {
                u.to_string()
            } else if !st.cfg.public_base_url.is_empty() {
                format!("{}{}", st.cfg.public_base_url, if u.starts_with('/') { u.to_string() } else { format!("/{u}") })
            } else {
                u.to_string()
            }
        });

    let (path, body) = match abs_img {
        Some(url) if url.starts_with("http") => (
            format!("{page_id}/photos"),
            json!({ "url": url, "caption": message }),
        ),
        _ => (
            format!("{page_id}/feed"),
            json!({ "message": message }),
        ),
    };

    let v = post_graph_with(st, &token, &path, body).await?;
    let id = v
        .get("post_id")
        .or_else(|| v.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("fb-{}", uuid::Uuid::new_v4()));
    Ok(id)
}

// ---------- Connection check (Meta's "use case" app setup) ----------

/// Permissions the chat agent needs, by the Meta use case that grants them:
/// "Engage with customers on Messenger from Meta" and "Manage everything on your Page".
pub const REQUIRED_PERMISSIONS: &[(&str, &str, &str)] = &[
    ("pages_messaging", "Messenger", "Send and receive Messenger messages"),
    ("pages_manage_metadata", "Messenger", "Connect the Page to the webhook"),
    ("pages_show_list", "Messenger", "Find your Page"),
    ("pages_read_engagement", "Page", "Read your posts and their comments"),
    ("pages_read_user_content", "Page", "Read what people comment on your Page"),
    ("pages_manage_engagement", "Page", "Reply to comments"),
    ("pages_manage_posts", "Page", "Publish posts (Post suggestions)"),
];

/// Webhook fields the agent listens to.
pub const WEBHOOK_FIELDS: &str = "messages,messaging_postbacks,message_echoes,feed";

fn page_ref(cfg: &Config) -> &str {
    let p = cfg.fb_page_id.trim();
    if p.is_empty() { "me" } else { p }
}

pub(crate) async fn get_graph(st: &AppState, path: &str, query: &[(&str, &str)], token: &str) -> Result<Value, String> {
    let url = format!("{}/{}", st.cfg.fb_graph_base, path.trim_start_matches('/'));
    let mut q: Vec<(&str, &str)> = query.to_vec();
    q.push(("access_token", token));
    let resp = st.http.get(&url).query(&q).send().await.map_err(|e| e.to_string())?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(v.pointer("/error/message").and_then(Value::as_str).unwrap_or("Facebook API error").to_string());
    }
    Ok(v)
}

/// What is connected and what is missing, for the admin's "Facebook" panel.
pub async fn connection_status(st: &AppState) -> Value {
    let cfg = &st.cfg;
    let token = cfg.fb_page_access_token.trim();
    let mut problems: Vec<String> = Vec::new();
    if token.is_empty() {
        problems.push("FB_PAGE_ACCESS_TOKEN is empty: messages are only logged (dry run).".into());
    }
    if cfg.fb_app_secret.is_empty() {
        problems.push("FB_APP_SECRET is empty: webhook signatures are not checked (unsafe in production).".into());
    }
    if cfg.fb_page_id.trim().is_empty() || cfg.fb_page_id.trim() == "me" {
        problems.push("FB_PAGE_ID is not set: set the Page's numeric id.".into());
    }
    let mut page = Value::Null;
    let mut granted: Option<Vec<String>> = None;
    let mut token_info = Value::Null;
    let mut subscribed: Option<Vec<String>> = None;

    if !token.is_empty() {
        match get_graph(st, page_ref(cfg), &[("fields", "id,name")], token).await {
            Ok(v) => page = v,
            Err(e) => problems.push(format!("The Page token does not work: {e}")),
        }
        if !cfg.fb_app_id.is_empty() && !cfg.fb_app_secret.is_empty() {
            let app_token = format!("{}|{}", cfg.fb_app_id, cfg.fb_app_secret);
            match get_graph(st, "debug_token", &[("input_token", token)], &app_token).await {
                Ok(v) => {
                    let d = v.get("data").cloned().unwrap_or(Value::Null);
                    granted = Some(d.get("scopes").and_then(Value::as_array).into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect());
                    if d.get("type").and_then(Value::as_str) != Some("PAGE") {
                        problems.push("FB_PAGE_ACCESS_TOKEN is not a Page token. Generate it for the Page (Messenger API settings → Access tokens).".into());
                    }
                    if d.get("is_valid").and_then(Value::as_bool) == Some(false) {
                        problems.push("The Page token has expired or was revoked.".into());
                    }
                    token_info = json!({
                        "type": d.get("type"), "is_valid": d.get("is_valid"),
                        "expires_at": d.get("expires_at"), "app_id": d.get("app_id"),
                    });
                }
                Err(e) => problems.push(format!("Could not check the token's permissions: {e}")),
            }
        } else {
            problems.push("Set FB_APP_ID (with FB_APP_SECRET) so the app can check the token's permissions.".into());
        }
        match get_graph(st, &format!("{}/subscribed_apps", page_ref(cfg)), &[], token).await {
            Ok(v) => {
                let apps = v.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
                let mine = apps
                    .iter()
                    .find(|a| cfg.fb_app_id.is_empty() || a.get("id").and_then(Value::as_str) == Some(cfg.fb_app_id.as_str()))
                    .cloned();
                subscribed = Some(
                    mine.and_then(|a| a.get("subscribed_fields").and_then(Value::as_array).cloned())
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|f| f.as_str().map(str::to_string))
                        .collect(),
                );
            }
            Err(e) => problems.push(format!("Could not read the Page's webhook subscription: {e}")),
        }
    }

    let permissions: Vec<Value> = REQUIRED_PERMISSIONS
        .iter()
        .map(|(p, use_case, why)| {
            json!({ "permission": p, "use_case": use_case, "why": why,
                    "granted": granted.as_ref().map(|g| g.iter().any(|x| x == p)) })
        })
        .collect();
    if let Some(g) = &granted {
        let missing: Vec<&str> = REQUIRED_PERMISSIONS.iter().map(|r| r.0).filter(|p| !g.iter().any(|x| x == p)).collect();
        if !missing.is_empty() {
            problems.push(format!("Missing permissions: {}. Add them in the app's use cases, then generate a new Page token.", missing.join(", ")));
        }
    }
    let fields: Vec<Value> = WEBHOOK_FIELDS
        .split(',')
        .map(|f| json!({ "field": f, "subscribed": subscribed.as_ref().map(|s| s.iter().any(|x| x == f)) }))
        .collect();
    if let Some(s) = &subscribed {
        let missing: Vec<&str> = WEBHOOK_FIELDS.split(',').filter(|f| !s.iter().any(|x| x == f)).collect();
        if !missing.is_empty() {
            problems.push(format!("The Page is not subscribed to: {}. Press \"Connect Page\".", missing.join(", ")));
        }
    }
    json!({
        "connected": !token.is_empty() && page.get("id").is_some(),
        "page": page,
        "token": token_info,
        "signature_check": !cfg.fb_app_secret.is_empty(),
        "permissions": permissions,
        "webhook_fields": fields,
        "webhook_path": "/v1/webhooks/facebook",
        "problems": problems,
    })
}

/// Subscribe the Page to this app's webhook (`POST /{page}/subscribed_apps`).
pub async fn subscribe_page(st: &AppState) -> Result<Value, String> {
    if dry_run(&st.cfg) {
        return Err("Set FB_PAGE_ACCESS_TOKEN first".into());
    }
    post_graph(st, &format!("{}/subscribed_apps", page_ref(&st.cfg)), json!({ "subscribed_fields": WEBHOOK_FIELDS })).await
}

fn split_text(t: &str) -> Vec<String> {
    const MAX: usize = 1900;
    let mut parts = Vec::new();
    let mut cur = String::new();
    for para in t.split("\n\n") {
        if cur.chars().count() + para.chars().count() + 2 > MAX && !cur.is_empty() {
            parts.push(std::mem::take(&mut cur));
        }
        if para.chars().count() > MAX {
            let chars: Vec<char> = para.chars().collect();
            for chunk in chars.chunks(MAX) {
                parts.push(chunk.iter().collect());
            }
            continue;
        }
        if !cur.is_empty() {
            cur.push_str("\n\n");
        }
        cur.push_str(para);
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    if parts.is_empty() {
        parts.push(String::new());
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_message_image_postback_echo_and_comment() {
        let p = json!({ "entry": [{
            "id": "PAGE",
            "messaging": [
                { "sender": {"id": "U1"}, "recipient": {"id": "PAGE"}, "message": { "mid": "m1", "text": " hi ", "quick_reply": {"payload": "CHOICE:Yes"} } },
                { "sender": {"id": "U1"}, "message": { "mid": "m2", "attachments": [{ "type": "image", "payload": { "url": "https://x/y.jpg" } }] } },
                { "sender": {"id": "U1"}, "postback": { "mid": "m3", "title": "এটি নিতে চাই", "payload": "WANT:abc" } },
                { "sender": {"id": "PAGE"}, "recipient": {"id": "U1"}, "message": { "mid": "m4", "text": ".", "is_echo": true } }
            ],
            "changes": [{ "field": "feed", "value": { "item": "comment", "verb": "add", "comment_id": "c1", "post_id": "p1", "parent_id": "p1", "from": {"id": "F1", "name": "Rahim"}, "message": "price?" } }]
        }]});
        let ev = parse_events(&p);
        assert_eq!(ev.len(), 5);
        assert!(matches!(&ev[0], FbEvent::Message { text, payload: Some(pl), .. } if text == "hi" && pl == "CHOICE:Yes"));
        assert!(matches!(&ev[1], FbEvent::Message { image_urls, .. } if image_urls.len() == 1));
        assert!(matches!(&ev[2], FbEvent::Message { payload: Some(pl), .. } if pl == "WANT:abc"));
        assert!(matches!(&ev[3], FbEvent::Echo { psid, text, .. } if psid == "U1" && text == "."));
        assert!(matches!(&ev[4], FbEvent::Comment { parent_id: None, from_name, .. } if from_name == "Rahim"));
    }

    #[test]
    fn splits_long_text() {
        let long = "a".repeat(4000);
        let parts = split_text(&long);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.chars().count() <= 1900));
        assert_eq!(split_text("hello"), vec!["hello".to_string()]);
    }
}
