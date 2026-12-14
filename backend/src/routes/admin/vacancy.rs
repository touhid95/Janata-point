//! UC-30: daily vacancy post settings, the Facebook groups list, "post now", today's posts and
//! the one-tap group share checklist. The posting itself is in services/vacancy.rs.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::AdminUser,
    error::{AppError, AppResult},
    services::{
        audit,
        vacancy::{self, now_dhaka, today_dhaka, Draft, Settings, SETTINGS_COLS},
    },
    state::AppState,
    util::non_empty,
};

// ---------- Settings ----------

#[derive(Serialize)]
pub struct SettingsOut {
    #[serde(flatten)]
    settings: Settings,
    /// A Page is connected ("Log in with Facebook" or FB_PAGE_ACCESS_TOKEN), so Page posts really
    /// go out (otherwise they are only logged).
    page_connected: bool,
    /// PUBLIC_BASE_URL is set, so Facebook can fetch the post picture.
    pictures_public: bool,
    active_groups: i64,
}

async fn settings_out(st: &AppState) -> AppResult<SettingsOut> {
    let settings = vacancy::settings(&st.db).await?;
    let active_groups: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM fb_groups WHERE active").fetch_one(&st.db).await?;
    Ok(SettingsOut {
        settings,
        page_connected: crate::integrations::facebook::page_for_posting(st).await.is_some(),
        pictures_public: !st.cfg.public_base_url.is_empty(),
        active_groups,
    })
}

pub async fn get_settings(State(st): State<AppState>, AdminUser(_a): AdminUser) -> AppResult<Json<SettingsOut>> {
    Ok(Json(settings_out(&st).await?))
}

#[derive(Deserialize)]
pub struct SettingsIn {
    enabled: bool,
    /// "09:00" (Asia/Dhaka)
    post_time: String,
    /// `per_unit` | `per_building`
    post_mode: String,
    post_to_page: bool,
    include_daily: bool,
    footer: Option<String>,
    hashtags: Option<String>,
}

pub async fn update_settings(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Json(b): Json<SettingsIn>,
) -> AppResult<Json<SettingsOut>> {
    let time = NaiveTime::parse_from_str(b.post_time.trim(), "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(b.post_time.trim(), "%H:%M:%S"))
        .map_err(|_| AppError::bad("VALIDATION_ERROR", "post_time must look like 09:00"))?;
    if b.post_mode != "per_unit" && b.post_mode != "per_building" {
        return Err(AppError::bad("VALIDATION_ERROR", "post_mode must be per_unit or per_building"));
    }
    let now = now_dhaka();
    let mut tx = st.db.begin().await?;
    // Turning it on after today's time has passed starts tomorrow (no surprise post right now).
    let sql = format!(
        "UPDATE vacancy_post_settings SET \
           last_run_on = CASE WHEN $1 AND NOT enabled AND $2 <= $9 THEN $8 ELSE last_run_on END, \
           enabled = $1, post_time = $2, post_mode = $3, post_to_page = $4, include_daily = $5, \
           footer = $6, hashtags = $7, updated_at = now() \
         WHERE id = 1 RETURNING {SETTINGS_COLS}"
    );
    let saved: Settings = sqlx::query_as(&sql)
        .bind(b.enabled)
        .bind(time)
        .bind(&b.post_mode)
        .bind(b.post_to_page)
        .bind(b.include_daily)
        .bind(b.footer.as_deref().unwrap_or("").trim())
        .bind(b.hashtags.as_deref().unwrap_or("").trim())
        .bind(now.date_naive())
        .bind(now.time())
        .fetch_one(&mut *tx)
        .await?;
    audit::log(&mut tx, a.id, "vacancy.settings", "vacancy_post_settings", 1, None, Some(json!(saved))).await?;
    tx.commit().await?;
    Ok(Json(settings_out(&st).await?))
}

// ---------- Facebook groups ----------

#[derive(Serialize, FromRow)]
pub struct GroupOut {
    pub id: Uuid,
    pub name: String,
    pub url: String,
    pub active: bool,
    pub last_shared_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

const GROUP_COLS: &str = "id, name, url, active, last_shared_at, created_at";

/// Accepts facebook.com / m.facebook.com / web.facebook.com / fb.com group links and returns a
/// clean https link without the query string. None if it is not a Facebook link.
pub fn clean_group_url(raw: &str) -> Option<String> {
    let s = raw.trim();
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let rest = rest.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let ok_host = host == "facebook.com" || host.ends_with(".facebook.com") || host == "fb.com" || host == "www.fb.com";
    if !ok_host || path.is_empty() || path.contains(' ') {
        return None;
    }
    Some(format!("https://{host}/{path}"))
}

/// A readable default name from the link: ".../groups/dhaka.to.let" -> "dhaka.to.let".
fn name_from_url(url: &str) -> String {
    url.trim_end_matches('/').rsplit('/').next().unwrap_or("Facebook group").to_string()
}

pub async fn list_groups(State(st): State<AppState>, AdminUser(_a): AdminUser) -> AppResult<Json<Vec<GroupOut>>> {
    let sql = format!("SELECT {GROUP_COLS} FROM fb_groups ORDER BY active DESC, name");
    Ok(Json(sqlx::query_as(&sql).fetch_all(&st.db).await?))
}

#[derive(Deserialize)]
pub struct GroupIn {
    url: String,
    name: Option<String>,
    active: Option<bool>,
}

pub async fn add_group(State(st): State<AppState>, AdminUser(a): AdminUser, Json(b): Json<GroupIn>) -> AppResult<(StatusCode, Json<GroupOut>)> {
    let url = clean_group_url(&b.url).ok_or_else(|| AppError::bad("INVALID_GROUP_URL", "Paste the group's Facebook link (https://www.facebook.com/groups/...)"))?;
    let name = non_empty(b.name.clone()).unwrap_or_else(|| name_from_url(&url));
    let mut tx = st.db.begin().await?;
    let sql = format!("INSERT INTO fb_groups (name, url, active) VALUES ($1, $2, $3) RETURNING {GROUP_COLS}");
    let g: GroupOut = sqlx::query_as(&sql).bind(&name).bind(&url).bind(b.active.unwrap_or(true)).fetch_one(&mut *tx).await?;
    audit::log(&mut tx, a.id, "fb_group.added", "fb_group", g.id, None, Some(json!({ "url": url }))).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(g)))
}

pub async fn update_group(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<GroupIn>,
) -> AppResult<Json<GroupOut>> {
    let url = clean_group_url(&b.url).ok_or_else(|| AppError::bad("INVALID_GROUP_URL", "Paste the group's Facebook link (https://www.facebook.com/groups/...)"))?;
    let name = non_empty(b.name.clone()).unwrap_or_else(|| name_from_url(&url));
    let mut tx = st.db.begin().await?;
    let sql = format!("UPDATE fb_groups SET name = $2, url = $3, active = COALESCE($4, active) WHERE id = $1 RETURNING {GROUP_COLS}");
    let g: GroupOut = sqlx::query_as(&sql)
        .bind(id)
        .bind(&name)
        .bind(&url)
        .bind(b.active)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    audit::log(&mut tx, a.id, "fb_group.updated", "fb_group", id, None, Some(json!({ "url": url, "active": g.active }))).await?;
    tx.commit().await?;
    Ok(Json(g))
}

pub async fn delete_group(State(st): State<AppState>, AdminUser(a): AdminUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    let r = sqlx::query("DELETE FROM fb_groups WHERE id = $1").bind(id).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    audit::log(&mut tx, a.id, "fb_group.deleted", "fb_group", id, None, None).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Posts ----------

/// What today's run would post right now (captions only; nothing is saved or sent).
pub async fn preview(State(st): State<AppState>, AdminUser(_a): AdminUser) -> AppResult<Json<Vec<Draft>>> {
    Ok(Json(vacancy::preview(&st.db).await?))
}

#[derive(Serialize, FromRow)]
pub struct PostOut {
    pub id: Uuid,
    pub run_date: NaiveDate,
    pub source: String,
    pub property_id: Option<Uuid>,
    pub property_name: Option<String>,
    pub unit_ids: Vec<Uuid>,
    pub caption: String,
    pub image_url: Option<String>,
    /// `pending` | `published` | `dry_run` | `failed` | `skipped`
    pub page_status: String,
    pub fb_post_id: Option<String>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    /// `[{ id, group_id, group_name, group_url, status, shared_at }]`
    pub shares: Value,
}

const POSTS_SQL: &str = "SELECT vp.id, vp.run_date, vp.source, vp.property_id, p.name AS property_name, vp.unit_ids, \
    vp.caption, vp.image_url, vp.page_status, vp.fb_post_id, vp.error, vp.created_at, \
    COALESCE((SELECT json_agg(json_build_object('id', s.id, 'group_id', g.id, 'group_name', g.name, 'group_url', g.url, \
                                                'status', s.status, 'shared_at', s.shared_at) ORDER BY g.name) \
              FROM vacancy_post_shares s JOIN fb_groups g ON g.id = s.group_id WHERE s.post_id = vp.id), '[]'::json) AS shares \
    FROM vacancy_posts vp LEFT JOIN properties p ON p.id = vp.property_id \
    WHERE vp.run_date = $1 ORDER BY vp.created_at";

#[derive(Serialize)]
pub struct PostsOut {
    date: NaiveDate,
    posts: Vec<PostOut>,
    /// Recent days that have posts, newest first (for the date picker).
    days: Vec<NaiveDate>,
}

async fn posts_on(st: &AppState, date: NaiveDate) -> AppResult<PostsOut> {
    let posts: Vec<PostOut> = sqlx::query_as(POSTS_SQL).bind(date).fetch_all(&st.db).await?;
    let days: Vec<NaiveDate> = sqlx::query_scalar("SELECT DISTINCT run_date FROM vacancy_posts ORDER BY run_date DESC LIMIT 30")
        .fetch_all(&st.db)
        .await?;
    Ok(PostsOut { date, posts, days })
}

#[derive(Deserialize)]
pub struct PostsQuery {
    date: Option<NaiveDate>,
}

pub async fn list_posts(State(st): State<AppState>, AdminUser(_a): AdminUser, Query(q): Query<PostsQuery>) -> AppResult<Json<PostsOut>> {
    Ok(Json(posts_on(&st, q.date.unwrap_or_else(today_dhaka)).await?))
}

/// "Post now": make today's posts immediately (also when the daily switch is off).
pub async fn run_now(State(st): State<AppState>, AdminUser(a): AdminUser) -> AppResult<Json<PostsOut>> {
    let made = vacancy::run(&st, "manual").await?;
    let mut conn = st.db.acquire().await?;
    audit::log(&mut conn, a.id, "vacancy.run", "vacancy_posts", today_dhaka(), None, Some(json!({ "posts": made }))).await?;
    drop(conn);
    if made == 0 {
        return Err(AppError::conflict("NOTHING_VACANT", "No vacant unit has auto-post on, so there is nothing to post"));
    }
    Ok(Json(posts_on(&st, today_dhaka()).await?))
}

#[derive(Deserialize)]
pub struct ShareIn {
    /// `shared` | `skipped` | `pending`
    status: String,
}

/// Tick a group off after sharing (or skip it).
pub async fn update_share(
    State(st): State<AppState>,
    AdminUser(_a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ShareIn>,
) -> AppResult<Json<Value>> {
    if !matches!(b.status.as_str(), "shared" | "skipped" | "pending") {
        return Err(AppError::bad("VALIDATION_ERROR", "status must be shared, skipped or pending"));
    }
    let mut tx = st.db.begin().await?;
    let group_id: Uuid = sqlx::query_scalar(
        "UPDATE vacancy_post_shares SET status = $2, shared_at = CASE WHEN $2 = 'shared' THEN now() END \
         WHERE id = $1 RETURNING group_id",
    )
    .bind(id)
    .bind(&b.status)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::not_found)?;
    if b.status == "shared" {
        sqlx::query("UPDATE fb_groups SET last_shared_at = now() WHERE id = $1").bind(group_id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "status": b.status })))
}

#[cfg(test)]
mod tests {
    use super::clean_group_url;

    #[test]
    fn group_links() {
        assert_eq!(
            clean_group_url(" https://www.facebook.com/groups/dhaka.to.let/?ref=share ").as_deref(),
            Some("https://www.facebook.com/groups/dhaka.to.let")
        );
        assert_eq!(clean_group_url("m.facebook.com/groups/123456").as_deref(), Some("https://m.facebook.com/groups/123456"));
        assert_eq!(clean_group_url("https://facebook.com/share/g/abc123/").as_deref(), Some("https://facebook.com/share/g/abc123"));
        assert_eq!(clean_group_url("https://evil.com/groups/x"), None);
        assert_eq!(clean_group_url("https://notfacebook.com/groups/x"), None);
        assert_eq!(clean_group_url("https://www.facebook.com/"), None);
        assert_eq!(clean_group_url("hello"), None);
    }
}
