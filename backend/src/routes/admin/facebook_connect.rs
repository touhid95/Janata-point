//! UC-30: connect the Facebook Page for the to-let posts by logging in with Facebook from the
//! Auto-post page, so nobody has to paste tokens into the server.
//!
//! 1. Admin → `POST /admin/facebook/oauth/start` → the Facebook login dialog URL (signed `state`).
//! 2. Facebook sends the browser back to `GET /v1/facebook/oauth/callback?code&state`.
//! 3. code → user token → long-lived user token → the Pages the person manages (`/me/accounts`,
//!    each with its own Page token, which does not expire).
//! 4. A single Page is connected at once; with several, the admin picks one on the Auto-post page.
//!
//! Needs FB_APP_ID, FB_APP_SECRET and PUBLIC_BASE_URL. The Meta app must list
//! `<PUBLIC_BASE_URL>/v1/facebook/oauth/callback` as a valid OAuth redirect URI.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Redirect,
    Json,
};
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::{
    auth::AdminUser,
    config::Config,
    error::{AppError, AppResult},
    integrations::facebook,
    services::audit,
    state::AppState,
};

/// What the app asks for: list the person's Pages, publish on them, read their posts.
pub const SCOPES: &str = "pages_show_list,pages_manage_posts,pages_read_engagement";
const STATE_TTL_SECS: i64 = 15 * 60;

pub fn redirect_uri(cfg: &Config) -> String {
    format!("{}/v1/facebook/oauth/callback", cfg.public_base_url)
}

fn app_ready(cfg: &Config) -> bool {
    !cfg.fb_app_id.trim().is_empty() && !cfg.fb_app_secret.trim().is_empty() && !cfg.public_base_url.is_empty()
}

fn mac(secret: &str, msg: &str) -> Hmac<Sha256> {
    let mut m = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC takes any key length");
    m.update(b"fb-oauth:");
    m.update(msg.as_bytes());
    m
}

/// `<admin id>.<expiry unix time>.<hmac>`: ties the login to the admin who started it.
pub fn make_state(secret: &str, admin: Uuid, now: i64) -> String {
    let msg = format!("{admin}.{}", now + STATE_TTL_SECS);
    let sig = hex::encode(mac(secret, &msg).finalize().into_bytes());
    format!("{msg}.{sig}")
}

/// The admin id from a valid, unexpired `state`.
pub fn check_state(secret: &str, state: &str, now: i64) -> Option<Uuid> {
    let (msg, sig) = state.rsplit_once('.')?;
    let (admin, exp) = msg.split_once('.')?;
    mac(secret, msg).verify_slice(&hex::decode(sig).ok()?).ok()?;
    if exp.parse::<i64>().ok()? < now {
        return None;
    }
    Uuid::parse_str(admin).ok()
}

// ---------- Status ----------

#[derive(Serialize, FromRow)]
pub struct PendingPage {
    page_id: String,
    page_name: String,
    fb_user_name: Option<String>,
}

#[derive(Serialize)]
pub struct ConnectionOut {
    /// FB_APP_ID, FB_APP_SECRET and PUBLIC_BASE_URL are set, so "Log in with Facebook" works.
    app_ready: bool,
    redirect_uri: String,
    /// `login` (connected from the app), `env` (FB_PAGE_ACCESS_TOKEN on the server) or `none`.
    source: &'static str,
    page_id: Option<String>,
    page_name: Option<String>,
    fb_user_name: Option<String>,
    connected_at: Option<DateTime<Utc>>,
    /// With `?check=true`: Facebook accepted the Page token just now (None = not checked).
    token_ok: Option<bool>,
    token_error: Option<String>,
    /// Pages from the last login, waiting for the admin to choose one.
    pending_pages: Vec<PendingPage>,
}

async fn connection_out(st: &AppState, check: bool) -> AppResult<ConnectionOut> {
    sqlx::query("DELETE FROM facebook_pages_pending WHERE created_at < now() - interval '1 hour'")
        .execute(&st.db)
        .await?;
    let row: Option<(String, String, Option<String>, DateTime<Utc>)> =
        sqlx::query_as("SELECT page_id, page_name, fb_user_name, connected_at FROM facebook_connection WHERE id = 1")
            .fetch_optional(&st.db)
            .await?;
    let pending_pages: Vec<PendingPage> =
        sqlx::query_as("SELECT page_id, page_name, fb_user_name FROM facebook_pages_pending ORDER BY page_name")
            .fetch_all(&st.db)
            .await?;
    let source = if row.is_some() {
        "login"
    } else if !st.cfg.fb_page_access_token.trim().is_empty() {
        "env"
    } else {
        "none"
    };
    let (mut token_ok, mut token_error) = (None, None);
    if check {
        if let Some((page_id, token)) = facebook::page_for_posting(st).await {
            match facebook::get_graph(st, &page_id, &[("fields", "id,name")], &token).await {
                Ok(_) => token_ok = Some(true),
                Err(e) => {
                    token_ok = Some(false);
                    token_error = Some(e);
                }
            }
        }
    }
    let (page_id, page_name, fb_user_name, connected_at) = match row {
        Some((id, name, user, at)) => (Some(id), Some(name), user, Some(at)),
        None => (None, None, None, None),
    };
    Ok(ConnectionOut {
        app_ready: app_ready(&st.cfg),
        redirect_uri: redirect_uri(&st.cfg),
        source,
        page_id,
        page_name,
        fb_user_name,
        connected_at,
        token_ok,
        token_error,
        pending_pages,
    })
}

#[derive(Deserialize)]
pub struct CheckQuery {
    check: Option<bool>,
}

pub async fn get_connection(State(st): State<AppState>, AdminUser(_a): AdminUser, Query(q): Query<CheckQuery>) -> AppResult<Json<ConnectionOut>> {
    Ok(Json(connection_out(&st, q.check.unwrap_or(false)).await?))
}

// ---------- Login ----------

pub async fn start(State(st): State<AppState>, AdminUser(a): AdminUser) -> AppResult<Json<Value>> {
    if !app_ready(&st.cfg) {
        return Err(AppError::bad(
            "FB_APP_NOT_READY",
            "Facebook login is not set up on the server yet (FB_APP_ID, FB_APP_SECRET, PUBLIC_BASE_URL)",
        ));
    }
    let version = st.cfg.fb_graph_base.trim_end_matches('/').rsplit('/').next().filter(|v| v.starts_with('v')).unwrap_or("v21.0");
    let state = make_state(&st.cfg.jwt_secret, a.id, Utc::now().timestamp());
    let ru = redirect_uri(&st.cfg);
    let url = reqwest::Url::parse_with_params(
        &format!("https://www.facebook.com/{version}/dialog/oauth"),
        &[
            ("client_id", st.cfg.fb_app_id.trim()),
            ("redirect_uri", ru.as_str()),
            ("state", state.as_str()),
            ("scope", SCOPES),
            ("response_type", "code"),
        ],
    )
    .map_err(|e| AppError::Other(e.into()))?;
    Ok(Json(json!({ "url": url.to_string() })))
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Facebook sends the browser here after the login. Always answers with a redirect back to the
/// Auto-post page: `?fb=connected`, `?fb=choose` (several Pages) or `?fb=error&msg=…`.
pub async fn callback(State(st): State<AppState>, Query(q): Query<CallbackQuery>) -> Redirect {
    let (result, msg) = match finish(&st, q).await {
        Ok(1) => ("connected", String::new()),
        Ok(0) => ("error", "No Facebook Page found that this account can post on".to_string()),
        Ok(_) => ("choose", String::new()),
        Err(m) => {
            tracing::warn!(error = %m, "Facebook login failed");
            ("error", m)
        }
    };
    let target = format!("{}/autopost", st.cfg.public_base_url);
    match reqwest::Url::parse_with_params(&target, &[("fb", result), ("msg", msg.as_str())]) {
        Ok(u) => Redirect::to(u.as_str()),
        Err(_) => Redirect::to(&format!("/autopost?fb={result}")),
    }
}

async fn get_json(st: &AppState, url: &str, query: &[(&str, &str)]) -> Result<Value, String> {
    let resp = st.http.get(url).query(query).send().await.map_err(|e| e.to_string())?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    if !ok {
        return Err(v.pointer("/error/message").and_then(Value::as_str).unwrap_or("Facebook error").to_string());
    }
    Ok(v)
}

/// Swaps the code for Page tokens and stores them. Returns how many Pages were found.
async fn finish(st: &AppState, q: CallbackQuery) -> Result<usize, String> {
    if let Some(e) = q.error {
        return Err(q.error_description.unwrap_or(e));
    }
    let code = q.code.ok_or("Facebook sent no login code")?;
    let admin = check_state(&st.cfg.jwt_secret, q.state.as_deref().unwrap_or(""), Utc::now().timestamp())
        .ok_or("The login link expired. Try again.")?;
    let cfg = &st.cfg;
    let token_url = format!("{}/oauth/access_token", cfg.fb_graph_base);
    let ru = redirect_uri(cfg);
    let short = get_json(
        st,
        &token_url,
        &[
            ("client_id", cfg.fb_app_id.trim()),
            ("client_secret", cfg.fb_app_secret.trim()),
            ("redirect_uri", ru.as_str()),
            ("code", code.as_str()),
        ],
    )
    .await?;
    let short_token = short["access_token"].as_str().ok_or("Facebook gave no token")?.to_string();
    // A long-lived user token makes the Page tokens below never expire.
    let long = get_json(
        st,
        &token_url,
        &[
            ("grant_type", "fb_exchange_token"),
            ("client_id", cfg.fb_app_id.trim()),
            ("client_secret", cfg.fb_app_secret.trim()),
            ("fb_exchange_token", short_token.as_str()),
        ],
    )
    .await?;
    let user_token = long["access_token"].as_str().unwrap_or(&short_token).to_string();
    let me = facebook::get_graph(st, "me", &[("fields", "name")], &user_token).await?;
    let fb_user = me["name"].as_str().map(str::to_string);
    let pages = facebook::get_graph(st, "me/accounts", &[("fields", "id,name,access_token,tasks"), ("limit", "100")], &user_token).await?;
    let list: Vec<(String, String, String)> = pages["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| {
            p["tasks"]
                .as_array()
                .map(|t| t.iter().any(|x| x.as_str() == Some("CREATE_CONTENT")))
                .unwrap_or(true)
        })
        .filter_map(|p| Some((p["id"].as_str()?.to_string(), p["name"].as_str()?.to_string(), p["access_token"].as_str()?.to_string())))
        .collect();

    let mut tx = st.db.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM facebook_pages_pending").execute(&mut *tx).await.map_err(|e| e.to_string())?;
    if let [(id, name, token)] = list.as_slice() {
        connect(&mut tx, admin, id, name, token, fb_user.as_deref()).await.map_err(|e| format!("{e:?}"))?;
    } else {
        for (id, name, token) in &list {
            sqlx::query("INSERT INTO facebook_pages_pending (page_id, page_name, page_token, fb_user_name, created_by) VALUES ($1, $2, $3, $4, $5)")
                .bind(id)
                .bind(name)
                .bind(token)
                .bind(&fb_user)
                .bind(admin)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(list.len())
}

async fn connect(conn: &mut PgConnection, admin: Uuid, page_id: &str, page_name: &str, token: &str, fb_user: Option<&str>) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO facebook_connection (id, page_id, page_name, page_token, fb_user_name, connected_by, connected_at) \
         VALUES (1, $1, $2, $3, $4, $5, now()) \
         ON CONFLICT (id) DO UPDATE SET page_id = EXCLUDED.page_id, page_name = EXCLUDED.page_name, \
           page_token = EXCLUDED.page_token, fb_user_name = EXCLUDED.fb_user_name, connected_by = EXCLUDED.connected_by, \
           connected_at = now()",
    )
    .bind(page_id)
    .bind(page_name)
    .bind(token)
    .bind(fb_user)
    .bind(admin)
    .execute(&mut *conn)
    .await?;
    audit::log(conn, admin, "facebook.connected", "facebook_connection", page_id, None, Some(json!({ "page_name": page_name, "fb_user": fb_user }))).await
}

/// Pick one of the Pages found at the last login.
pub async fn choose(State(st): State<AppState>, AdminUser(a): AdminUser, Path(page_id): Path<String>) -> AppResult<Json<ConnectionOut>> {
    let mut tx = st.db.begin().await?;
    let (name, token, fb_user): (String, String, Option<String>) =
        sqlx::query_as("SELECT page_name, page_token, fb_user_name FROM facebook_pages_pending WHERE page_id = $1")
            .bind(&page_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::not_found)?;
    connect(&mut tx, a.id, &page_id, &name, &token, fb_user.as_deref()).await?;
    sqlx::query("DELETE FROM facebook_pages_pending").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(connection_out(&st, true).await?))
}

pub async fn disconnect(State(st): State<AppState>, AdminUser(a): AdminUser) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    sqlx::query("DELETE FROM facebook_connection").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM facebook_pages_pending").execute(&mut *tx).await?;
    audit::log(&mut tx, a.id, "facebook.disconnected", "facebook_connection", 1, None, None).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::{check_state, make_state};
    use uuid::Uuid;

    #[test]
    fn oauth_state() {
        let admin = Uuid::new_v4();
        let s = make_state("secret-1", admin, 1_000);
        assert_eq!(check_state("secret-1", &s, 1_000), Some(admin));
        assert_eq!(check_state("secret-1", &s, 1_000 + 15 * 60), Some(admin));
        assert_eq!(check_state("secret-1", &s, 1_000 + 15 * 60 + 1), None, "expired");
        assert_eq!(check_state("other-secret", &s, 1_000), None, "wrong key");
        let tampered = s.replacen(&admin.to_string(), &Uuid::new_v4().to_string(), 1);
        assert_eq!(check_state("secret-1", &tampered, 1_000), None, "tampered");
        assert_eq!(check_state("secret-1", "garbage", 1_000), None);
    }
}
