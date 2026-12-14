//! UC-30: the daily vacancy post.
//!
//! `daily_loop` wakes every minute. It (1) marks a unit vacant once its tenant's move-out day has
//! come, and (2) once a day, at the admin's chosen Dhaka time, builds one post per vacant unit (or
//! one per building), renders its picture with `scripts/render-square.py`, publishes it to the
//! Facebook Page and adds a share-checklist row for every active Facebook group. Meta removed the
//! Groups API in April 2024, so the admin shares group posts with one tap (routes/admin/vacancy.rs).

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveTime, Utc};
use rust_decimal::{prelude::ToPrimitive, Decimal};
use serde::Serialize;
use serde_json::json;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    domain::vacancy::{self as text, BuildingInfo, PostOptions, UnitInfo},
    error::AppResult,
    integrations::facebook,
    models::{PropertyType, RentBasis, TenantType},
    services::notify::{self, Msg},
    state::AppState,
};

pub fn dhaka() -> FixedOffset {
    FixedOffset::east_opt(6 * 3600).expect("valid offset")
}

pub fn now_dhaka() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&dhaka())
}

pub fn today_dhaka() -> NaiveDate {
    now_dhaka().date_naive()
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Settings {
    pub enabled: bool,
    pub post_time: NaiveTime,
    pub post_mode: String,
    pub post_to_page: bool,
    pub include_daily: bool,
    pub footer: String,
    pub hashtags: String,
    pub last_run_on: Option<NaiveDate>,
    pub updated_at: DateTime<Utc>,
}

pub const SETTINGS_COLS: &str = "enabled, post_time, post_mode, post_to_page, include_daily, footer, hashtags, last_run_on, updated_at";

pub async fn settings(db: &PgPool) -> AppResult<Settings> {
    let sql = format!("SELECT {SETTINGS_COLS} FROM vacancy_post_settings WHERE id = 1");
    Ok(sqlx::query_as(&sql).fetch_one(db).await?)
}

/// A vacant unit with its building, as a post needs it.
#[derive(Debug, Clone, FromRow)]
pub struct VacantUnit {
    pub id: Uuid,
    pub property_id: Uuid,
    pub property_name: String,
    pub address: String,
    pub area_name: Option<String>,
    pub contact_phone: String,
    pub property_photos: Vec<String>,
    pub floor: i16,
    pub label: String,
    pub unit_type: PropertyType,
    pub tenant_type: TenantType,
    pub bedrooms: i16,
    pub bathrooms: i16,
    pub size_sqft: Option<i32>,
    pub rent_basis: RentBasis,
    pub monthly_rent: Option<Decimal>,
    pub daily_rent: Option<Decimal>,
    pub advance_amount: Decimal,
    pub available_from: Option<NaiveDate>,
    pub description: Option<String>,
    pub photo_urls: Vec<String>,
}

/// Vacant, auto-post units of active buildings that no day guest is using today.
/// `$1` = today (Dhaka), `$2` = include rooms rented only per day.
const VACANT_SQL: &str = "SELECT u.id, u.property_id, p.name AS property_name, p.address, a.name_bn AS area_name, \
    p.contact_phone, p.photo_urls AS property_photos, u.floor, u.label, u.unit_type, u.tenant_type, u.bedrooms, \
    u.bathrooms, u.size_sqft, u.rent_basis, u.monthly_rent, u.daily_rent, u.advance_amount, u.available_from, \
    u.description, u.photo_urls \
    FROM property_units u JOIN properties p ON p.id = u.property_id LEFT JOIN areas a ON a.id = p.area_id \
    WHERE p.active AND u.auto_post AND u.status = 'vacant' \
      AND ($2 OR u.rent_basis <> 'daily') \
      AND NOT EXISTS (SELECT 1 FROM daily_stays s WHERE s.unit_id = u.id AND s.status = 'booked' \
                      AND s.check_in <= $1 AND s.check_out > $1) \
    ORDER BY p.name, p.id, u.floor, u.label";

pub async fn vacant_units(db: &PgPool, today: NaiveDate, include_daily: bool) -> AppResult<Vec<VacantUnit>> {
    Ok(sqlx::query_as(VACANT_SQL).bind(today).bind(include_daily).fetch_all(db).await?)
}

/// One post before it is rendered and published.
#[derive(Debug, Clone, Serialize)]
pub struct Draft {
    pub property_id: Uuid,
    pub property_name: String,
    pub unit_ids: Vec<Uuid>,
    pub caption: String,
    pub photo: Option<String>,
    #[serde(skip)]
    pub badge: String,
    #[serde(skip)]
    pub headline_bn: String,
    #[serde(skip)]
    pub headline_en: String,
    #[serde(skip)]
    pub cta_bn: String,
}

fn type_key(t: PropertyType) -> &'static str {
    match t {
        PropertyType::Flat => "flat",
        PropertyType::House => "house",
        PropertyType::Room => "room",
        PropertyType::Sublet => "sublet",
        PropertyType::Shop => "shop",
        PropertyType::Office => "office",
    }
}

fn tenant_key(t: TenantType) -> &'static str {
    match t {
        TenantType::Family => "family",
        TenantType::Bachelor => "bachelor",
        TenantType::Any => "any",
    }
}

fn whole(d: Option<Decimal>) -> Option<i64> {
    d.and_then(|v| v.round().to_i64())
}

fn unit_info(u: &VacantUnit, today: NaiveDate) -> UnitInfo<'_> {
    UnitInfo {
        label: &u.label,
        floor: u.floor,
        unit_type: type_key(u.unit_type),
        tenant_type: tenant_key(u.tenant_type),
        bedrooms: u.bedrooms,
        bathrooms: u.bathrooms,
        size_sqft: u.size_sqft,
        monthly_rent: if u.rent_basis == RentBasis::Daily { None } else { whole(u.monthly_rent) },
        daily_rent: if u.rent_basis == RentBasis::Monthly { None } else { whole(u.daily_rent) },
        advance: whole(Some(u.advance_amount)).unwrap_or(0),
        available_from: u.available_from.filter(|d| *d > today).map(|d| (d.day(), d.month())),
        description: u.description.as_deref(),
    }
}

/// Today's posts: one per unit, or one per building (`post_mode = per_building`).
/// `units` must be sorted by building (VACANT_SQL does that).
pub fn drafts(s: &Settings, units: &[VacantUnit], today: NaiveDate) -> Vec<Draft> {
    let opt = PostOptions { footer: &s.footer, hashtags: &s.hashtags, include_daily: s.include_daily };
    let mut batches: Vec<Vec<&VacantUnit>> = Vec::new();
    for u in units {
        let same_building =
            s.post_mode == "per_building" && batches.last().map(|l| l[0].property_id == u.property_id).unwrap_or(false);
        if same_building {
            batches.last_mut().expect("checked above").push(u);
        } else {
            batches.push(vec![u]);
        }
    }
    batches
        .into_iter()
        .map(|batch| {
            let first = batch[0];
            let b = BuildingInfo {
                name: &first.property_name,
                address: &first.address,
                area: first.area_name.as_deref(),
                contact_phone: &first.contact_phone,
            };
            let infos: Vec<UnitInfo> = batch.iter().map(|u| unit_info(u, today)).collect();
            let caption = if infos.len() == 1 {
                text::unit_caption(&b, &infos[0], &opt)
            } else {
                text::building_caption(&b, &infos, &opt)
            };
            let (badge, headline_bn, headline_en) = text::image_text(&infos, &opt);
            let phone = first.contact_phone.trim();
            Draft {
                property_id: first.property_id,
                property_name: first.property_name.clone(),
                unit_ids: batch.iter().map(|u| u.id).collect(),
                caption,
                photo: batch
                    .iter()
                    .find_map(|u| u.photo_urls.first().cloned())
                    .or_else(|| first.property_photos.first().cloned()),
                badge,
                headline_bn,
                headline_en,
                cta_bn: if phone.is_empty() { "ইনবক্স করুন".to_string() } else { format!("কল করুন {}", text::bn_digits(phone)) },
            }
        })
        .collect()
}

/// What today's run would post (no pictures, nothing saved).
pub async fn preview(db: &PgPool) -> AppResult<Vec<Draft>> {
    let today = today_dhaka();
    let s = settings(db).await?;
    let units = vacant_units(db, today, s.include_daily).await?;
    Ok(drafts(&s, &units, today))
}

/// Builds, renders and publishes today's posts and lines them up for the groups.
/// `source` is `schedule` or `manual`. Returns how many posts were made.
pub async fn run(st: &AppState, source: &str) -> AppResult<usize> {
    let today = today_dhaka();
    let s = settings(&st.db).await?;
    let units = vacant_units(&st.db, today, s.include_daily).await?;
    let list = drafts(&s, &units, today);
    let groups: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM fb_groups WHERE active ORDER BY created_at")
        .fetch_all(&st.db)
        .await?;
    // A Page connected with "Log in with Facebook" (or FB_PAGE_ACCESS_TOKEN): otherwise a dry run.
    let live = facebook::page_for_posting(st).await.is_some();
    for (i, d) in list.iter().enumerate() {
        let image_url = render_picture(st, d).await;
        let post_id: Uuid = sqlx::query_scalar(
            "INSERT INTO vacancy_posts (run_date, source, property_id, unit_ids, caption, image_url) \
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(today)
        .bind(source)
        .bind(d.property_id)
        .bind(d.unit_ids.clone())
        .bind(&d.caption)
        .bind(image_url.clone())
        .fetch_one(&st.db)
        .await?;
        for g in &groups {
            sqlx::query("INSERT INTO vacancy_post_shares (post_id, group_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                .bind(post_id)
                .bind(*g)
                .execute(&st.db)
                .await?;
        }
        let (status, fb_post_id, error): (&str, Option<String>, Option<String>) = if !s.post_to_page {
            ("skipped", None, None)
        } else {
            if i > 0 {
                // Space the Page posts out a little.
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
            match facebook::publish_page_post(st, &d.caption, image_url.as_deref()).await {
                Ok(id) if !live => ("dry_run", Some(id), None),
                Ok(id) => ("published", Some(id), None),
                Err(e) => ("failed", None, Some(e)),
            }
        };
        sqlx::query("UPDATE vacancy_posts SET page_status = $2, fb_post_id = $3, error = $4 WHERE id = $1")
            .bind(post_id)
            .bind(status)
            .bind(fb_post_id)
            .bind(error)
            .execute(&st.db)
            .await?;
    }
    Ok(list.len())
}

/// render-square.py (Pillow + libraqm: ffmpeg's drawtext in the image does not shape Bangla) and
/// the brand folder: the Docker image ships them in /opt/janata; `cargo run` from `backend/` uses
/// the repo copies. `RENDER_SQUARE` / `CONTENT_DIR` override both.
fn render_paths() -> (PathBuf, PathBuf) {
    let content = std::env::var("CONTENT_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("content"));
    let script = std::env::var("RENDER_SQUARE").map(PathBuf::from).unwrap_or_else(|_| {
        let docker = PathBuf::from("/opt/janata/scripts/render-square.py");
        if docker.exists() {
            docker
        } else {
            PathBuf::from("scripts/render-square.py")
        }
    });
    (script, content)
}

/// The post picture (1080x1080, saved like an upload). Falls back to the unit's own photo if
/// rendering fails, and to no picture if there is none.
async fn render_picture(st: &AppState, d: &Draft) -> Option<String> {
    let (script, content) = render_paths();
    let upload_dir = Path::new(&st.cfg.upload_dir);
    let photo = d
        .photo
        .as_deref()
        .and_then(|u| u.strip_prefix("/v1/files/"))
        .filter(|name| !name.contains('/') && !name.contains(".."))
        .map(|name| upload_dir.join(name))
        .filter(|p| p.exists())
        .unwrap_or_else(|| content.join("default_rent.webp"));
    let out_dir = std::env::temp_dir().join(format!("vacancy-{}", Uuid::new_v4()));
    let result = tokio::process::Command::new("python3")
        .arg(&script)
        .arg("--photo")
        .arg(&photo)
        .args([
            "--badge",
            d.badge.as_str(),
            "--headline-bn",
            d.headline_bn.as_str(),
            "--headline-en",
            d.headline_en.as_str(),
            "--cta-bn",
            d.cta_bn.as_str(),
        ])
        .arg("--content")
        .arg(&content)
        .arg("--out")
        .arg(out_dir.join("square.jpg"))
        .kill_on_drop(true)
        .output()
        .await;
    let rendered = match result {
        Ok(o) if o.status.success() => {
            let name = format!("{}.jpg", Uuid::new_v4());
            let saved = match tokio::fs::create_dir_all(upload_dir).await {
                Ok(()) => tokio::fs::copy(out_dir.join("square.jpg"), upload_dir.join(&name)).await.map(|_| ()),
                Err(e) => Err(e),
            };
            match saved {
                Ok(()) => Some(format!("/v1/files/{name}")),
                Err(e) => {
                    tracing::warn!(error = %e, "vacancy picture: could not save");
                    None
                }
            }
        }
        Ok(o) => {
            tracing::warn!(stderr = %String::from_utf8_lossy(&o.stderr), "vacancy picture: render-square.py failed");
            None
        }
        Err(e) => {
            tracing::warn!(error = %e, "vacancy picture: could not run render-square.py");
            None
        }
    };
    let _ = tokio::fs::remove_dir_all(&out_dir).await;
    rendered.or_else(|| d.photo.clone())
}

/// A unit whose tenant gave a future move-out day (`available_from`) becomes vacant on that day,
/// unless someone else has moved in meanwhile.
pub async fn release_moved_out(db: &PgPool, today: NaiveDate) -> AppResult<u64> {
    let r = sqlx::query(
        "UPDATE property_units u SET status = 'vacant' \
         WHERE u.status = 'occupied' AND u.available_from IS NOT NULL AND u.available_from <= $1 \
           AND NOT EXISTS (SELECT 1 FROM tenancies t WHERE t.unit_id = u.id \
                           AND t.start_date <= $1 AND (t.end_date IS NULL OR t.end_date > $1))",
    )
    .bind(today)
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}

pub async fn daily_loop(st: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tick.tick().await;
        if let Err(e) = tick_once(&st).await {
            tracing::warn!(?e, "vacancy post job failed");
        }
    }
}

async fn tick_once(st: &AppState) -> AppResult<()> {
    let now = now_dhaka();
    let today = now.date_naive();
    release_moved_out(&st.db, today).await?;
    // Claim today's run in one statement, so two API processes never post twice.
    let claimed: Option<bool> = sqlx::query_scalar(
        "UPDATE vacancy_post_settings SET last_run_on = $1 \
         WHERE id = 1 AND enabled AND post_time <= $2 AND (last_run_on IS NULL OR last_run_on < $1) RETURNING enabled",
    )
    .bind(today)
    .bind(now.time())
    .fetch_optional(&st.db)
    .await?;
    if claimed.is_none() {
        return Ok(());
    }
    let made = run(st, "schedule").await?;
    tracing::info!(posts = made, "daily vacancy posts done");
    if made == 0 {
        return Ok(());
    }
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM vacancy_post_shares s JOIN vacancy_posts p ON p.id = s.post_id \
         WHERE p.run_date = $1 AND s.status = 'pending'",
    )
    .bind(today)
    .fetch_one(&st.db)
    .await?;
    let mut conn = st.db.acquire().await?;
    notify::admins(
        &mut conn,
        Uuid::nil(),
        &Msg::new(
            "vacancy.posted",
            "Today's to-let posts are ready",
            format!("{made} post(s) made. {pending} group share(s) waiting: open Auto-post to share them."),
            "আজকের টু-লেট পোস্ট রেডি",
            format!(
                "{}টি পোস্ট তৈরি হয়েছে। {}টি গ্রুপ-শেয়ার বাকি: অটো পোস্ট পেজ খুলে শেয়ার করুন।",
                text::bn_digits(&made.to_string()),
                text::bn_digits(&pending.to_string())
            ),
            json!({ "date": today }),
        ),
    )
    .await?;
    Ok(())
}
