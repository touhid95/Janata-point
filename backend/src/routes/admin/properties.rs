//! UC-27 to UC-29: the admin's buildings and their floors/units, monthly tenants with the
//! month-by-month rent roll, and rooms rented per day. UC-30 (the daily vacancy post) reads
//! these tables; see services/vacancy.rs.

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::AdminUser,
    error::{AppError, AppResult},
    models::{PropertyType, RentBasis, SettlementMethod, TenantType, UnitStatus},
    services::{audit, vacancy::today_dhaka},
    state::AppState,
    util::{is_en, non_empty, required},
};

pub const MAX_PHOTOS: usize = 10;

/// `month=2026-12` -> 2026-12-01; missing -> this month (Dhaka).
pub fn month_start(m: Option<&str>) -> AppResult<NaiveDate> {
    match m.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d")
            .map_err(|_| AppError::bad("VALIDATION_ERROR", "month must look like 2026-12")),
        None => Ok(today_dhaka().with_day(1).expect("day 1 exists")),
    }
}

fn check_rents(basis: RentBasis, monthly: Option<Decimal>, daily: Option<Decimal>, advance: Option<Decimal>) -> AppResult<()> {
    let positive = |d: Option<Decimal>| d.map(|v| v > Decimal::ZERO).unwrap_or(false);
    if basis != RentBasis::Daily && !positive(monthly) {
        return Err(AppError::bad("VALIDATION_ERROR", "Give the monthly rent"));
    }
    if basis != RentBasis::Monthly && !positive(daily) {
        return Err(AppError::bad("VALIDATION_ERROR", "Give the rent per day"));
    }
    if monthly.map(|v| v <= Decimal::ZERO).unwrap_or(false) || daily.map(|v| v <= Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Rent must be more than 0"));
    }
    if advance.map(|v| v < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Advance cannot be negative"));
    }
    Ok(())
}

fn check_photos(p: &Option<Vec<String>>) -> AppResult<Vec<String>> {
    let v: Vec<String> = p.clone().unwrap_or_default().into_iter().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).collect();
    if v.len() > MAX_PHOTOS {
        return Err(AppError::bad("VALIDATION_ERROR", format!("At most {MAX_PHOTOS} photos")));
    }
    Ok(v)
}

// ---------- Buildings ----------

/// `$1` = month start, `$2` = English?
const PROPERTY_COLS: &str = "p.id, p.name, p.area_id, CASE WHEN $2 THEN a.name_en ELSE a.name_bn END AS area_name, \
    p.address, p.floors, p.contact_phone, p.description, p.photo_urls, p.active, p.created_at, p.updated_at, \
    (SELECT COUNT(*) FROM property_units u WHERE u.property_id = p.id) AS units, \
    (SELECT COUNT(*) FROM property_units u WHERE u.property_id = p.id AND u.status = 'vacant') AS vacant, \
    (SELECT COUNT(*) FROM property_units u WHERE u.property_id = p.id AND u.status = 'occupied') AS occupied, \
    (SELECT COUNT(*) FROM property_units u WHERE u.property_id = p.id AND u.status = 'maintenance') AS maintenance, \
    (SELECT COUNT(*) FROM tenancies t JOIN property_units u ON u.id = t.unit_id \
       LEFT JOIN rent_payments rp ON rp.tenancy_id = t.id AND rp.period_month = $1 \
       WHERE u.property_id = p.id AND t.start_date < ($1::date + interval '1 month') \
         AND (t.end_date IS NULL OR t.end_date > $1) \
         AND COALESCE(rp.amount_paid, 0) < COALESCE(rp.amount_due, t.monthly_rent)) AS unpaid";
const PROPERTY_FROM: &str = "FROM properties p LEFT JOIN areas a ON a.id = p.area_id";

#[derive(Serialize, FromRow)]
pub struct PropertyOut {
    pub id: Uuid,
    pub name: String,
    pub area_id: Option<Uuid>,
    pub area_name: Option<String>,
    pub address: String,
    pub floors: i16,
    pub contact_phone: String,
    pub description: Option<String>,
    pub photo_urls: Vec<String>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub units: i64,
    pub vacant: i64,
    pub occupied: i64,
    pub maintenance: i64,
    /// Tenants who have not paid this month's rent in full.
    pub unpaid: i64,
}

async fn fetch_property(st: &AppState, en: bool, month: NaiveDate, id: Uuid) -> AppResult<PropertyOut> {
    let sql = format!("SELECT {PROPERTY_COLS} {PROPERTY_FROM} WHERE p.id = $3");
    sqlx::query_as(&sql)
        .bind(month)
        .bind(en)
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(AppError::not_found)
}

#[derive(Deserialize)]
pub struct ListQuery {
    month: Option<String>,
    archived: Option<bool>,
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
    AdminUser(_a): AdminUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<PropertyOut>>> {
    let month = month_start(q.month.as_deref())?;
    let sql = format!("SELECT {PROPERTY_COLS} {PROPERTY_FROM} WHERE ($3 OR p.active) ORDER BY p.active DESC, p.name");
    Ok(Json(
        sqlx::query_as(&sql)
            .bind(month)
            .bind(is_en(&headers))
            .bind(q.archived.unwrap_or(false))
            .fetch_all(&st.db)
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct PropertyIn {
    name: String,
    area_id: Option<Uuid>,
    address: Option<String>,
    floors: Option<i16>,
    contact_phone: Option<String>,
    description: Option<String>,
    photo_urls: Option<Vec<String>>,
    active: Option<bool>,
}

impl PropertyIn {
    fn check(&self) -> AppResult<(String, i16, Vec<String>)> {
        let name = required(&self.name, "name")?;
        let floors = self.floors.unwrap_or(1);
        if !(1..=60).contains(&floors) {
            return Err(AppError::bad("VALIDATION_ERROR", "floors must be 1 to 60"));
        }
        Ok((name, floors, check_photos(&self.photo_urls)?))
    }
}

pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    AdminUser(a): AdminUser,
    Json(b): Json<PropertyIn>,
) -> AppResult<(StatusCode, Json<PropertyOut>)> {
    let (name, floors, photos) = b.check()?;
    let mut tx = st.db.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO properties (name, area_id, address, floors, contact_phone, description, photo_urls) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(&name)
    .bind(b.area_id)
    .bind(b.address.as_deref().unwrap_or("").trim())
    .bind(floors)
    .bind(b.contact_phone.as_deref().unwrap_or("").trim())
    .bind(non_empty(b.description.clone()))
    .bind(photos)
    .fetch_one(&mut *tx)
    .await?;
    audit::log(&mut tx, a.id, "property.created", "property", id, None, Some(json!({ "name": name, "floors": floors }))).await?;
    tx.commit().await?;
    let month = month_start(None)?;
    Ok((StatusCode::CREATED, Json(fetch_property(&st, is_en(&headers), month, id).await?)))
}

/// Full update: send every field (the form sends them all).
pub async fn update(
    State(st): State<AppState>,
    headers: HeaderMap,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PropertyIn>,
) -> AppResult<Json<PropertyOut>> {
    let (name, floors, photos) = b.check()?;
    let top: Option<i16> = sqlx::query_scalar("SELECT MAX(floor) FROM property_units WHERE property_id = $1")
        .bind(id)
        .fetch_one(&st.db)
        .await?;
    if top.map(|f| f > floors).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Some units are on higher floors; move or delete them first"));
    }
    let mut tx = st.db.begin().await?;
    let r = sqlx::query(
        "UPDATE properties SET name = $2, area_id = $3, address = $4, floors = $5, contact_phone = $6, \
         description = $7, photo_urls = $8, active = COALESCE($9, active) WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(b.area_id)
    .bind(b.address.as_deref().unwrap_or("").trim())
    .bind(floors)
    .bind(b.contact_phone.as_deref().unwrap_or("").trim())
    .bind(non_empty(b.description.clone()))
    .bind(photos)
    .bind(b.active)
    .execute(&mut *tx)
    .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    audit::log(&mut tx, a.id, "property.updated", "property", id, None, Some(json!({ "name": name, "active": b.active }))).await?;
    tx.commit().await?;
    let month = month_start(None)?;
    Ok(Json(fetch_property(&st, is_en(&headers), month, id).await?))
}

// ---------- Units (the floor grid) ----------

/// `$1` = property id (list) or unit id (one), `$2` = month start, `$3` = today.
const UNIT_COLS: &str = "u.id, u.property_id, u.floor, u.label, u.unit_type, u.tenant_type, u.bedrooms, u.bathrooms, \
    u.size_sqft, u.rent_basis, u.monthly_rent, u.daily_rent, u.advance_amount, u.status, u.available_from, \
    u.description, u.photo_urls, u.auto_post, \
    t.id AS tenancy_id, t.tenant_name, t.tenant_phone, t.start_date AS tenant_since, t.end_date AS tenant_leaves, \
    t.monthly_rent AS agreed_rent, \
    CASE WHEN t.id IS NULL THEN NULL ELSE COALESCE(rp.amount_due, t.monthly_rent) END AS pay_due, \
    CASE WHEN t.id IS NULL THEN NULL ELSE COALESCE(rp.amount_paid, 0) END AS pay_paid, \
    CASE WHEN t.id IS NULL THEN NULL \
         WHEN COALESCE(rp.amount_paid, 0) >= COALESCE(rp.amount_due, t.monthly_rent) THEN 'paid' \
         WHEN COALESCE(rp.amount_paid, 0) > 0 THEN 'partial' ELSE 'unpaid' END AS pay_status, \
    st.id AS stay_id, st.guest_name AS stay_guest, st.check_out AS stay_until";
const UNIT_FROM: &str = "FROM property_units u \
    LEFT JOIN LATERAL (SELECT * FROM tenancies x WHERE x.unit_id = u.id AND (x.end_date IS NULL OR x.end_date > $3) \
                       ORDER BY x.start_date LIMIT 1) t ON TRUE \
    LEFT JOIN rent_payments rp ON rp.tenancy_id = t.id AND rp.period_month = $2 \
    LEFT JOIN LATERAL (SELECT s.id, s.guest_name, s.check_out FROM daily_stays s WHERE s.unit_id = u.id \
                       AND s.status = 'booked' AND s.check_in <= $3 AND s.check_out > $3 LIMIT 1) st ON TRUE";

#[derive(Serialize, FromRow)]
pub struct UnitOut {
    pub id: Uuid,
    pub property_id: Uuid,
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
    pub status: UnitStatus,
    pub available_from: Option<NaiveDate>,
    pub description: Option<String>,
    pub photo_urls: Vec<String>,
    pub auto_post: bool,
    /// The tenant living there now (or booked to move in).
    pub tenancy_id: Option<Uuid>,
    pub tenant_name: Option<String>,
    pub tenant_phone: Option<String>,
    pub tenant_since: Option<NaiveDate>,
    pub tenant_leaves: Option<NaiveDate>,
    pub agreed_rent: Option<Decimal>,
    /// The chosen month's rent for that tenant: `paid` | `partial` | `unpaid`.
    pub pay_due: Option<Decimal>,
    pub pay_paid: Option<Decimal>,
    pub pay_status: Option<String>,
    /// Day guest staying today, if any.
    pub stay_id: Option<Uuid>,
    pub stay_guest: Option<String>,
    pub stay_until: Option<NaiveDate>,
}

async fn fetch_unit(st: &AppState, id: Uuid, month: NaiveDate) -> AppResult<UnitOut> {
    let sql = format!("SELECT {UNIT_COLS} {UNIT_FROM} WHERE u.id = $1");
    sqlx::query_as(&sql)
        .bind(id)
        .bind(month)
        .bind(today_dhaka())
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(AppError::not_found)
}

#[derive(Serialize)]
pub struct BuildingOut {
    property: PropertyOut,
    month: NaiveDate,
    today: NaiveDate,
    /// Top floor first, then by label.
    units: Vec<UnitOut>,
}

#[derive(Deserialize)]
pub struct MonthQuery {
    month: Option<String>,
}

pub async fn get_one(
    State(st): State<AppState>,
    headers: HeaderMap,
    AdminUser(_a): AdminUser,
    Path(id): Path<Uuid>,
    Query(q): Query<MonthQuery>,
) -> AppResult<Json<BuildingOut>> {
    let month = month_start(q.month.as_deref())?;
    let property = fetch_property(&st, is_en(&headers), month, id).await?;
    let today = today_dhaka();
    let sql = format!("SELECT {UNIT_COLS} {UNIT_FROM} WHERE u.property_id = $1 ORDER BY u.floor DESC, u.label");
    let units: Vec<UnitOut> = sqlx::query_as(&sql).bind(id).bind(month).bind(today).fetch_all(&st.db).await?;
    Ok(Json(BuildingOut { property, month, today, units }))
}

#[derive(Deserialize)]
pub struct UnitIn {
    floor: i16,
    label: String,
    unit_type: Option<PropertyType>,
    tenant_type: Option<TenantType>,
    bedrooms: Option<i16>,
    bathrooms: Option<i16>,
    size_sqft: Option<i32>,
    rent_basis: Option<RentBasis>,
    monthly_rent: Option<Decimal>,
    daily_rent: Option<Decimal>,
    advance_amount: Option<Decimal>,
    available_from: Option<NaiveDate>,
    description: Option<String>,
    photo_urls: Option<Vec<String>>,
    auto_post: Option<bool>,
}

impl UnitIn {
    fn check(&self, floors: i16) -> AppResult<(String, RentBasis, Vec<String>)> {
        let label = required(&self.label, "label")?;
        if label.chars().count() > 30 {
            return Err(AppError::bad("VALIDATION_ERROR", "label is too long (30 characters at most)"));
        }
        if self.floor < 0 || self.floor > floors {
            return Err(AppError::bad("VALIDATION_ERROR", format!("floor must be 0 (ground) to {floors}")));
        }
        if self.bedrooms.unwrap_or(0) < 0 || self.bathrooms.unwrap_or(0) < 0 || self.size_sqft.map(|s| s <= 0).unwrap_or(false) {
            return Err(AppError::bad("VALIDATION_ERROR", "rooms and size cannot be negative"));
        }
        let basis = self.rent_basis.unwrap_or(RentBasis::Monthly);
        check_rents(basis, self.monthly_rent, self.daily_rent, self.advance_amount)?;
        Ok((label, basis, check_photos(&self.photo_urls)?))
    }
}

async fn property_floors(st: &AppState, property_id: Uuid) -> AppResult<i16> {
    sqlx::query_scalar("SELECT floors FROM properties WHERE id = $1")
        .bind(property_id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn create_unit(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(property_id): Path<Uuid>,
    Json(b): Json<UnitIn>,
) -> AppResult<(StatusCode, Json<UnitOut>)> {
    let floors = property_floors(&st, property_id).await?;
    let (label, basis, photos) = b.check(floors)?;
    let mut tx = st.db.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO property_units (property_id, floor, label, unit_type, tenant_type, bedrooms, bathrooms, size_sqft, \
         rent_basis, monthly_rent, daily_rent, advance_amount, available_from, description, photo_urls, auto_post) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16) RETURNING id",
    )
    .bind(property_id)
    .bind(b.floor)
    .bind(&label)
    .bind(b.unit_type.unwrap_or(PropertyType::Flat))
    .bind(b.tenant_type.unwrap_or(TenantType::Any))
    .bind(b.bedrooms.unwrap_or(0))
    .bind(b.bathrooms.unwrap_or(0))
    .bind(b.size_sqft)
    .bind(basis)
    .bind(b.monthly_rent)
    .bind(b.daily_rent)
    .bind(b.advance_amount.unwrap_or(Decimal::ZERO))
    .bind(b.available_from)
    .bind(non_empty(b.description.clone()))
    .bind(photos)
    .bind(b.auto_post.unwrap_or(true))
    .fetch_one(&mut *tx)
    .await?;
    audit::log(&mut tx, a.id, "unit.created", "property_unit", id, None, Some(json!({ "property_id": property_id, "label": label }))).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(fetch_unit(&st, id, month_start(None)?).await?)))
}

#[derive(Deserialize)]
pub struct BulkIn {
    floor_from: i16,
    floor_to: i16,
    per_floor: i16,
    unit_type: Option<PropertyType>,
    tenant_type: Option<TenantType>,
    bedrooms: Option<i16>,
    bathrooms: Option<i16>,
    size_sqft: Option<i32>,
    rent_basis: Option<RentBasis>,
    monthly_rent: Option<Decimal>,
    daily_rent: Option<Decimal>,
    advance_amount: Option<Decimal>,
}

/// Unit labels for quick setup: floor 4 with 3 units -> 4A, 4B, 4C; the ground floor is GA, GB...
pub fn bulk_labels(floor_from: i16, floor_to: i16, per_floor: i16) -> Vec<(i16, String)> {
    let mut out = Vec::new();
    for f in floor_from..=floor_to {
        for i in 0..per_floor {
            let letter = (b'A' + i as u8) as char;
            let prefix = if f == 0 { "G".to_string() } else { f.to_string() };
            out.push((f, format!("{prefix}{letter}")));
        }
    }
    out
}

/// Quick setup: many units with the same details at once. Labels that already exist are skipped.
pub async fn bulk_units(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(property_id): Path<Uuid>,
    Json(b): Json<BulkIn>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let floors = property_floors(&st, property_id).await?;
    if b.floor_from < 0 || b.floor_to > floors || b.floor_from > b.floor_to {
        return Err(AppError::bad("VALIDATION_ERROR", format!("floors must be within 0 (ground) to {floors}")));
    }
    if !(1..=26).contains(&b.per_floor) {
        return Err(AppError::bad("VALIDATION_ERROR", "units per floor must be 1 to 26"));
    }
    let basis = b.rent_basis.unwrap_or(RentBasis::Monthly);
    check_rents(basis, b.monthly_rent, b.daily_rent, b.advance_amount)?;
    let mut tx = st.db.begin().await?;
    let mut created = 0u64;
    for (floor, label) in bulk_labels(b.floor_from, b.floor_to, b.per_floor) {
        let r = sqlx::query(
            "INSERT INTO property_units (property_id, floor, label, unit_type, tenant_type, bedrooms, bathrooms, size_sqft, \
             rent_basis, monthly_rent, daily_rent, advance_amount) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT (property_id, label) DO NOTHING",
        )
        .bind(property_id)
        .bind(floor)
        .bind(&label)
        .bind(b.unit_type.unwrap_or(PropertyType::Flat))
        .bind(b.tenant_type.unwrap_or(TenantType::Any))
        .bind(b.bedrooms.unwrap_or(0).max(0))
        .bind(b.bathrooms.unwrap_or(0).max(0))
        .bind(b.size_sqft.filter(|s| *s > 0))
        .bind(basis)
        .bind(b.monthly_rent)
        .bind(b.daily_rent)
        .bind(b.advance_amount.unwrap_or(Decimal::ZERO))
        .execute(&mut *tx)
        .await?;
        created += r.rows_affected();
    }
    audit::log(&mut tx, a.id, "unit.bulk_created", "property", property_id, None, Some(json!({ "created": created }))).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "created": created }))))
}

/// Full update of a unit's details (status changes go through `set_status` or tenancies).
pub async fn update_unit(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<UnitIn>,
) -> AppResult<Json<UnitOut>> {
    let property_id: Uuid = sqlx::query_scalar("SELECT property_id FROM property_units WHERE id = $1")
        .bind(id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(AppError::not_found)?;
    let floors = property_floors(&st, property_id).await?;
    let (label, basis, photos) = b.check(floors)?;
    let mut tx = st.db.begin().await?;
    sqlx::query(
        "UPDATE property_units SET floor = $2, label = $3, unit_type = $4, tenant_type = $5, bedrooms = $6, bathrooms = $7, \
         size_sqft = $8, rent_basis = $9, monthly_rent = $10, daily_rent = $11, advance_amount = $12, available_from = $13, \
         description = $14, photo_urls = $15, auto_post = $16 WHERE id = $1",
    )
    .bind(id)
    .bind(b.floor)
    .bind(&label)
    .bind(b.unit_type.unwrap_or(PropertyType::Flat))
    .bind(b.tenant_type.unwrap_or(TenantType::Any))
    .bind(b.bedrooms.unwrap_or(0))
    .bind(b.bathrooms.unwrap_or(0))
    .bind(b.size_sqft)
    .bind(basis)
    .bind(b.monthly_rent)
    .bind(b.daily_rent)
    .bind(b.advance_amount.unwrap_or(Decimal::ZERO))
    .bind(b.available_from)
    .bind(non_empty(b.description.clone()))
    .bind(photos)
    .bind(b.auto_post.unwrap_or(true))
    .execute(&mut *tx)
    .await?;
    audit::log(&mut tx, a.id, "unit.updated", "property_unit", id, None, Some(json!({ "label": label }))).await?;
    tx.commit().await?;
    Ok(Json(fetch_unit(&st, id, month_start(None)?).await?))
}

#[derive(Deserialize)]
pub struct StatusIn {
    status: UnitStatus,
    /// For `occupied` without a tenant record: the day it becomes free again (optional).
    available_from: Option<NaiveDate>,
}

/// One-tap "rented / not rented / repair". A unit with a current tenant cannot be marked vacant:
/// end the tenancy instead (so the history stays right).
pub async fn set_status(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<StatusIn>,
) -> AppResult<Json<UnitOut>> {
    let today = today_dhaka();
    let mut tx = st.db.begin().await?;
    let before: UnitStatus = sqlx::query_scalar("SELECT status FROM property_units WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    if b.status != UnitStatus::Occupied {
        let has_tenant: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tenancies WHERE unit_id = $1 AND start_date <= $2 AND (end_date IS NULL OR end_date > $2))",
        )
        .bind(id)
        .bind(today)
        .fetch_one(&mut *tx)
        .await?;
        if has_tenant {
            return Err(AppError::conflict("UNIT_HAS_TENANT", "A tenant lives here. End the tenancy first."));
        }
    }
    sqlx::query("UPDATE property_units SET status = $2, available_from = $3 WHERE id = $1")
        .bind(id)
        .bind(b.status)
        .bind(b.available_from)
        .execute(&mut *tx)
        .await?;
    audit::log(&mut tx, a.id, "unit.status", "property_unit", id, Some(json!({ "status": before })), Some(json!({ "status": b.status, "available_from": b.available_from }))).await?;
    tx.commit().await?;
    Ok(Json(fetch_unit(&st, id, month_start(None)?).await?))
}

pub async fn delete_unit(State(st): State<AppState>, AdminUser(a): AdminUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let mut tx = st.db.begin().await?;
    let history: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tenancies WHERE unit_id = $1) OR EXISTS (SELECT 1 FROM daily_stays WHERE unit_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if history {
        return Err(AppError::conflict("UNIT_HAS_HISTORY", "This unit has tenants or stays on record, so it cannot be deleted. Turn off auto-post instead."));
    }
    let r = sqlx::query("DELETE FROM property_units WHERE id = $1").bind(id).execute(&mut *tx).await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    audit::log(&mut tx, a.id, "unit.deleted", "property_unit", id, None, None).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Tenants ----------

#[derive(Serialize, FromRow)]
pub struct TenancyOut {
    pub id: Uuid,
    pub unit_id: Uuid,
    pub tenant_name: String,
    pub tenant_phone: String,
    pub start_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub monthly_rent: Decimal,
    pub advance_paid: Decimal,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

const TENANCY_COLS: &str = "id, unit_id, tenant_name, tenant_phone, start_date, end_date, monthly_rent, advance_paid, note, created_at";

#[derive(Deserialize)]
pub struct TenancyIn {
    tenant_name: String,
    tenant_phone: Option<String>,
    start_date: Option<NaiveDate>,
    monthly_rent: Option<Decimal>,
    advance_paid: Option<Decimal>,
    note: Option<String>,
}

/// UC-28: a tenant moves in. The unit becomes `occupied` and leaves the vacancy post.
pub async fn add_tenancy(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(unit_id): Path<Uuid>,
    Json(b): Json<TenancyIn>,
) -> AppResult<(StatusCode, Json<TenancyOut>)> {
    let name = required(&b.tenant_name, "tenant_name")?;
    let mut tx = st.db.begin().await?;
    let asking: Option<Decimal> = sqlx::query_scalar("SELECT monthly_rent FROM property_units WHERE id = $1 FOR UPDATE")
        .bind(unit_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tenancies WHERE unit_id = $1 AND end_date IS NULL)")
        .bind(unit_id)
        .fetch_one(&mut *tx)
        .await?;
    if open {
        return Err(AppError::conflict("UNIT_HAS_TENANT", "A tenant already lives here. End that tenancy first."));
    }
    let rent = b.monthly_rent.or(asking).filter(|r| *r > Decimal::ZERO).ok_or_else(|| AppError::bad("VALIDATION_ERROR", "Give the monthly rent"))?;
    if b.advance_paid.map(|v| v < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Advance cannot be negative"));
    }
    let sql = format!(
        "INSERT INTO tenancies (unit_id, tenant_name, tenant_phone, start_date, monthly_rent, advance_paid, note) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {TENANCY_COLS}"
    );
    let t: TenancyOut = sqlx::query_as(&sql)
        .bind(unit_id)
        .bind(&name)
        .bind(b.tenant_phone.as_deref().unwrap_or("").trim())
        .bind(b.start_date.unwrap_or_else(today_dhaka))
        .bind(rent)
        .bind(b.advance_paid.unwrap_or(Decimal::ZERO))
        .bind(non_empty(b.note.clone()))
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("UPDATE property_units SET status = 'occupied', available_from = NULL WHERE id = $1")
        .bind(unit_id)
        .execute(&mut *tx)
        .await?;
    audit::log(&mut tx, a.id, "tenancy.started", "tenancy", t.id, None, Some(json!({ "unit_id": unit_id, "tenant": name, "rent": rent }))).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(t)))
}

pub async fn update_tenancy(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<TenancyIn>,
) -> AppResult<Json<TenancyOut>> {
    let name = required(&b.tenant_name, "tenant_name")?;
    if b.monthly_rent.map(|r| r <= Decimal::ZERO).unwrap_or(false) || b.advance_paid.map(|v| v < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Rent must be more than 0 and advance cannot be negative"));
    }
    let mut tx = st.db.begin().await?;
    let sql = format!(
        "UPDATE tenancies SET tenant_name = $2, tenant_phone = $3, start_date = COALESCE($4, start_date), \
         monthly_rent = COALESCE($5, monthly_rent), advance_paid = COALESCE($6, advance_paid), note = $7 \
         WHERE id = $1 RETURNING {TENANCY_COLS}"
    );
    let t: TenancyOut = sqlx::query_as(&sql)
        .bind(id)
        .bind(&name)
        .bind(b.tenant_phone.as_deref().unwrap_or("").trim())
        .bind(b.start_date)
        .bind(b.monthly_rent)
        .bind(b.advance_paid)
        .bind(non_empty(b.note.clone()))
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    audit::log(&mut tx, a.id, "tenancy.updated", "tenancy", id, None, Some(json!({ "tenant": name }))).await?;
    tx.commit().await?;
    Ok(Json(t))
}

#[derive(Deserialize)]
pub struct EndIn {
    /// The move-out day (default today). A future day keeps the unit occupied until then.
    end_date: Option<NaiveDate>,
}

/// UC-28: the tenant leaves (today, or on a future day). From the move-out day the unit is
/// vacant and goes into the next morning's vacancy post.
pub async fn end_tenancy(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<EndIn>,
) -> AppResult<Json<UnitOut>> {
    let today = today_dhaka();
    let mut tx = st.db.begin().await?;
    let (unit_id, start): (Uuid, NaiveDate) = sqlx::query_as("SELECT unit_id, start_date FROM tenancies WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    let end = b.end_date.unwrap_or(today);
    if end < start {
        return Err(AppError::bad("VALIDATION_ERROR", "The move-out day is before the move-in day"));
    }
    sqlx::query("UPDATE tenancies SET end_date = $2 WHERE id = $1").bind(id).bind(end).execute(&mut *tx).await?;
    if end <= today {
        sqlx::query(
            "UPDATE property_units u SET status = 'vacant', available_from = NULL WHERE u.id = $1 \
             AND NOT EXISTS (SELECT 1 FROM tenancies t WHERE t.unit_id = u.id AND t.id <> $2 \
                             AND (t.end_date IS NULL OR t.end_date > $3))",
        )
        .bind(unit_id)
        .bind(id)
        .bind(today)
        .execute(&mut *tx)
        .await?;
    } else {
        // Still living there; services::vacancy::release_moved_out frees the unit on `end`.
        sqlx::query("UPDATE property_units SET available_from = $2 WHERE id = $1").bind(unit_id).bind(end).execute(&mut *tx).await?;
    }
    audit::log(&mut tx, a.id, "tenancy.ended", "tenancy", id, None, Some(json!({ "end_date": end }))).await?;
    tx.commit().await?;
    Ok(Json(fetch_unit(&st, unit_id, month_start(None)?).await?))
}

// ---------- Rent roll (who paid this month) ----------

#[derive(Serialize, FromRow)]
pub struct RollRow {
    pub tenancy_id: Uuid,
    pub unit_id: Uuid,
    pub property_id: Uuid,
    pub property_name: String,
    pub floor: i16,
    pub label: String,
    pub tenant_name: String,
    pub tenant_phone: String,
    pub amount_due: Decimal,
    pub amount_paid: Decimal,
    pub paid_on: Option<NaiveDate>,
    pub method: Option<SettlementMethod>,
    pub note: Option<String>,
    /// `paid` | `partial` | `unpaid`
    pub status: String,
}

#[derive(Serialize, FromRow)]
pub struct StayRow {
    pub id: Uuid,
    pub unit_id: Uuid,
    pub property_name: String,
    pub floor: i16,
    pub label: String,
    pub guest_name: String,
    pub guest_phone: String,
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
    pub daily_rate: Decimal,
    pub total_amount: Decimal,
    pub amount_paid: Decimal,
    pub paid_on: Option<NaiveDate>,
    pub method: Option<SettlementMethod>,
    pub status: String,
    pub note: Option<String>,
}

#[derive(Serialize)]
pub struct RollOut {
    month: NaiveDate,
    rows: Vec<RollRow>,
    total_due: Decimal,
    total_paid: Decimal,
    paid: usize,
    partial: usize,
    unpaid: usize,
    /// Day stays that start in this month (not cancelled).
    stays: Vec<StayRow>,
    stays_total: Decimal,
    stays_paid: Decimal,
}

#[derive(Deserialize)]
pub struct RollQuery {
    month: Option<String>,
    property_id: Option<Uuid>,
}

pub async fn rent_roll(State(st): State<AppState>, AdminUser(_a): AdminUser, Query(q): Query<RollQuery>) -> AppResult<Json<RollOut>> {
    let month = month_start(q.month.as_deref())?;
    let rows: Vec<RollRow> = sqlx::query_as(
        "SELECT t.id AS tenancy_id, u.id AS unit_id, p.id AS property_id, p.name AS property_name, u.floor, u.label, \
         t.tenant_name, t.tenant_phone, COALESCE(rp.amount_due, t.monthly_rent) AS amount_due, \
         COALESCE(rp.amount_paid, 0) AS amount_paid, rp.paid_on, rp.method, rp.note, \
         CASE WHEN COALESCE(rp.amount_paid, 0) >= COALESCE(rp.amount_due, t.monthly_rent) THEN 'paid' \
              WHEN COALESCE(rp.amount_paid, 0) > 0 THEN 'partial' ELSE 'unpaid' END AS status \
         FROM tenancies t JOIN property_units u ON u.id = t.unit_id JOIN properties p ON p.id = u.property_id \
         LEFT JOIN rent_payments rp ON rp.tenancy_id = t.id AND rp.period_month = $1 \
         WHERE t.start_date < ($1::date + interval '1 month') AND (t.end_date IS NULL OR t.end_date > $1) \
           AND ($2::uuid IS NULL OR p.id = $2) \
         ORDER BY p.name, u.floor, u.label",
    )
    .bind(month)
    .bind(q.property_id)
    .fetch_all(&st.db)
    .await?;
    let stays: Vec<StayRow> = sqlx::query_as(
        "SELECT s.id, s.unit_id, p.name AS property_name, u.floor, u.label, s.guest_name, s.guest_phone, s.check_in, \
         s.check_out, s.daily_rate, s.total_amount, s.amount_paid, s.paid_on, s.method, s.status, s.note \
         FROM daily_stays s JOIN property_units u ON u.id = s.unit_id JOIN properties p ON p.id = u.property_id \
         WHERE s.status = 'booked' AND s.check_in >= $1 AND s.check_in < ($1::date + interval '1 month') \
           AND ($2::uuid IS NULL OR p.id = $2) \
         ORDER BY s.check_in, p.name, u.label",
    )
    .bind(month)
    .bind(q.property_id)
    .fetch_all(&st.db)
    .await?;
    let count = |s: &str| rows.iter().filter(|r| r.status == s).count();
    let out = RollOut {
        month,
        total_due: rows.iter().map(|r| r.amount_due).sum(),
        total_paid: rows.iter().map(|r| r.amount_paid).sum(),
        paid: count("paid"),
        partial: count("partial"),
        unpaid: count("unpaid"),
        stays_total: stays.iter().map(|s| s.total_amount).sum(),
        stays_paid: stays.iter().map(|s| s.amount_paid).sum(),
        rows,
        stays,
    };
    Ok(Json(out))
}

#[derive(Serialize, FromRow)]
pub struct PaymentOut {
    pub id: Uuid,
    pub tenancy_id: Uuid,
    pub period_month: NaiveDate,
    pub amount_due: Decimal,
    pub amount_paid: Decimal,
    pub paid_on: Option<NaiveDate>,
    pub method: Option<SettlementMethod>,
    pub note: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct PaymentIn {
    amount_paid: Decimal,
    /// Override this month's amount due (default: the tenancy's monthly rent).
    amount_due: Option<Decimal>,
    paid_on: Option<NaiveDate>,
    method: Option<SettlementMethod>,
    note: Option<String>,
}

/// Record (or correct) what a tenant paid for one month. `amount_paid = 0` marks it unpaid again.
pub async fn record_payment(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path((tenancy_id, month)): Path<(Uuid, String)>,
    Json(b): Json<PaymentIn>,
) -> AppResult<Json<PaymentOut>> {
    let period = month_start(Some(month.as_str()))?;
    if b.amount_paid < Decimal::ZERO || b.amount_due.map(|d| d < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Amounts cannot be negative"));
    }
    let today = today_dhaka();
    let mut tx = st.db.begin().await?;
    let p: PaymentOut = sqlx::query_as(
        "INSERT INTO rent_payments (tenancy_id, period_month, amount_due, amount_paid, paid_on, method, note, recorded_by) \
         SELECT t.id, $2, COALESCE($3, t.monthly_rent), $4, CASE WHEN $4 > 0 THEN COALESCE($5, $9) END, \
                CASE WHEN $4 > 0 THEN $6 END, $7, $8 \
         FROM tenancies t WHERE t.id = $1 \
         ON CONFLICT (tenancy_id, period_month) DO UPDATE SET amount_due = COALESCE($3, rent_payments.amount_due), \
           amount_paid = EXCLUDED.amount_paid, paid_on = EXCLUDED.paid_on, method = EXCLUDED.method, \
           note = EXCLUDED.note, recorded_by = EXCLUDED.recorded_by \
         RETURNING id, tenancy_id, period_month, amount_due, amount_paid, paid_on, method, note, updated_at",
    )
    .bind(tenancy_id)
    .bind(period)
    .bind(b.amount_due)
    .bind(b.amount_paid)
    .bind(b.paid_on)
    .bind(b.method)
    .bind(non_empty(b.note.clone()))
    .bind(a.id)
    .bind(today)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::not_found)?;
    audit::log(&mut tx, a.id, "rent.payment", "tenancy", tenancy_id, None, Some(json!({ "month": period, "paid": b.amount_paid }))).await?;
    tx.commit().await?;
    Ok(Json(p))
}

// ---------- Day-by-day stays ----------

#[derive(Serialize, FromRow)]
pub struct StayOut {
    pub id: Uuid,
    pub unit_id: Uuid,
    pub guest_name: String,
    pub guest_phone: String,
    pub check_in: NaiveDate,
    pub check_out: NaiveDate,
    pub daily_rate: Decimal,
    pub total_amount: Decimal,
    pub amount_paid: Decimal,
    pub paid_on: Option<NaiveDate>,
    pub method: Option<SettlementMethod>,
    pub status: String,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

const STAY_COLS: &str = "id, unit_id, guest_name, guest_phone, check_in, check_out, daily_rate, total_amount, amount_paid, \
    paid_on, method, status, note, created_at";

#[derive(Deserialize)]
pub struct StaysQuery {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
}

/// Stays of one unit that touch `from..to` (default: 30 days back to 90 days ahead).
pub async fn list_stays(
    State(st): State<AppState>,
    AdminUser(_a): AdminUser,
    Path(unit_id): Path<Uuid>,
    Query(q): Query<StaysQuery>,
) -> AppResult<Json<Vec<StayOut>>> {
    let today = today_dhaka();
    let from = q.from.unwrap_or(today - Duration::days(30));
    let to = q.to.unwrap_or(today + Duration::days(90));
    let sql = format!(
        "SELECT {STAY_COLS} FROM daily_stays WHERE unit_id = $1 AND check_out > $2 AND check_in < $3 ORDER BY check_in"
    );
    Ok(Json(sqlx::query_as(&sql).bind(unit_id).bind(from).bind(to).fetch_all(&st.db).await?))
}

#[derive(Deserialize)]
pub struct StayIn {
    guest_name: String,
    guest_phone: Option<String>,
    check_in: NaiveDate,
    /// The day they leave. Give this or `days` (default 1 day).
    check_out: Option<NaiveDate>,
    days: Option<i64>,
    daily_rate: Option<Decimal>,
    amount_paid: Option<Decimal>,
    method: Option<SettlementMethod>,
    note: Option<String>,
}

/// UC-29: book a room for some days. The bill is days × rate.
pub async fn add_stay(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(unit_id): Path<Uuid>,
    Json(b): Json<StayIn>,
) -> AppResult<(StatusCode, Json<StayOut>)> {
    let name = required(&b.guest_name, "guest_name")?;
    let days_in = b.days.unwrap_or(1);
    if b.check_out.is_none() && !(1..=365).contains(&days_in) {
        return Err(AppError::bad("VALIDATION_ERROR", "A stay is 1 to 365 days"));
    }
    let check_out = b.check_out.unwrap_or(b.check_in + Duration::days(days_in));
    let days = (check_out - b.check_in).num_days();
    if !(1..=365).contains(&days) {
        return Err(AppError::bad("VALIDATION_ERROR", "A stay is 1 to 365 days (check-out must be after check-in)"));
    }
    if b.amount_paid.map(|v| v < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Amount paid cannot be negative"));
    }
    let mut tx = st.db.begin().await?;
    let (basis, unit_rate): (RentBasis, Option<Decimal>) =
        sqlx::query_as("SELECT rent_basis, daily_rent FROM property_units WHERE id = $1 FOR UPDATE")
            .bind(unit_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::not_found)?;
    if basis == RentBasis::Monthly {
        return Err(AppError::bad("NOT_DAILY_UNIT", "This unit is rented by the month. Set its rent type to daily or both first."));
    }
    let rate = b.daily_rate.or(unit_rate).filter(|r| *r > Decimal::ZERO).ok_or_else(|| AppError::bad("VALIDATION_ERROR", "Give the rent per day"))?;
    let clash: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM daily_stays WHERE unit_id = $1 AND status = 'booked' AND check_in < $3 AND check_out > $2)",
    )
    .bind(unit_id)
    .bind(b.check_in)
    .bind(check_out)
    .fetch_one(&mut *tx)
    .await?;
    if clash {
        return Err(AppError::conflict("STAY_OVERLAP", "This room is already booked on some of these days"));
    }
    let paid = b.amount_paid.unwrap_or(Decimal::ZERO);
    let sql = format!(
        "INSERT INTO daily_stays (unit_id, guest_name, guest_phone, check_in, check_out, daily_rate, total_amount, amount_paid, paid_on, method, note) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING {STAY_COLS}"
    );
    let s: StayOut = sqlx::query_as(&sql)
        .bind(unit_id)
        .bind(&name)
        .bind(b.guest_phone.as_deref().unwrap_or("").trim())
        .bind(b.check_in)
        .bind(check_out)
        .bind(rate)
        .bind(rate * Decimal::from(days))
        .bind(paid)
        .bind(if paid > Decimal::ZERO { Some(today_dhaka()) } else { None })
        .bind(if paid > Decimal::ZERO { b.method } else { None })
        .bind(non_empty(b.note.clone()))
        .fetch_one(&mut *tx)
        .await?;
    audit::log(&mut tx, a.id, "stay.booked", "daily_stay", s.id, None, Some(json!({ "unit_id": unit_id, "check_in": b.check_in, "check_out": check_out }))).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(s)))
}

#[derive(Deserialize)]
pub struct StayPatch {
    amount_paid: Option<Decimal>,
    paid_on: Option<NaiveDate>,
    method: Option<SettlementMethod>,
    note: Option<String>,
    /// `booked` | `cancelled`
    status: Option<String>,
}

pub async fn update_stay(
    State(st): State<AppState>,
    AdminUser(a): AdminUser,
    Path(id): Path<Uuid>,
    Json(b): Json<StayPatch>,
) -> AppResult<Json<StayOut>> {
    if let Some(s) = &b.status {
        if s != "booked" && s != "cancelled" {
            return Err(AppError::bad("VALIDATION_ERROR", "status must be booked or cancelled"));
        }
    }
    if b.amount_paid.map(|v| v < Decimal::ZERO).unwrap_or(false) {
        return Err(AppError::bad("VALIDATION_ERROR", "Amount paid cannot be negative"));
    }
    let mut tx = st.db.begin().await?;
    let sql = format!(
        "UPDATE daily_stays SET amount_paid = COALESCE($2, amount_paid), \
         paid_on = CASE WHEN $2 IS NULL THEN COALESCE($3, paid_on) WHEN $2 > 0 THEN COALESCE($3, paid_on, $7) END, \
         method = COALESCE($4, method), note = COALESCE($5, note), status = COALESCE($6, status) \
         WHERE id = $1 RETURNING {STAY_COLS}"
    );
    let s: StayOut = sqlx::query_as(&sql)
        .bind(id)
        .bind(b.amount_paid)
        .bind(b.paid_on)
        .bind(b.method)
        .bind(non_empty(b.note.clone()))
        .bind(b.status.clone())
        .bind(today_dhaka())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(AppError::not_found)?;
    audit::log(&mut tx, a.id, "stay.updated", "daily_stay", id, None, Some(json!({ "status": b.status, "amount_paid": b.amount_paid }))).await?;
    tx.commit().await?;
    Ok(Json(s))
}

// ---------- One unit with its history ----------

#[derive(Serialize)]
pub struct UnitDetail {
    unit: UnitOut,
    property_name: String,
    tenancies: Vec<TenancyOut>,
    /// The last 24 months recorded for this unit's tenants, newest first.
    payments: Vec<PaymentOut>,
    stays: Vec<StayOut>,
}

pub async fn get_unit(
    State(st): State<AppState>,
    AdminUser(_a): AdminUser,
    Path(id): Path<Uuid>,
    Query(q): Query<MonthQuery>,
) -> AppResult<Json<UnitDetail>> {
    let unit = fetch_unit(&st, id, month_start(q.month.as_deref())?).await?;
    let property_name: String = sqlx::query_scalar("SELECT name FROM properties WHERE id = $1").bind(unit.property_id).fetch_one(&st.db).await?;
    let tenancies: Vec<TenancyOut> = sqlx::query_as(&format!("SELECT {TENANCY_COLS} FROM tenancies WHERE unit_id = $1 ORDER BY start_date DESC"))
        .bind(id)
        .fetch_all(&st.db)
        .await?;
    let payments: Vec<PaymentOut> = sqlx::query_as(
        "SELECT rp.id, rp.tenancy_id, rp.period_month, rp.amount_due, rp.amount_paid, rp.paid_on, rp.method, rp.note, rp.updated_at \
         FROM rent_payments rp JOIN tenancies t ON t.id = rp.tenancy_id WHERE t.unit_id = $1 \
         ORDER BY rp.period_month DESC LIMIT 24",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let today = today_dhaka();
    let stays: Vec<StayOut> = sqlx::query_as(&format!(
        "SELECT {STAY_COLS} FROM daily_stays WHERE unit_id = $1 AND check_out > $2 ORDER BY check_in LIMIT 100"
    ))
    .bind(id)
    .bind(today - Duration::days(60))
    .fetch_all(&st.db)
    .await?;
    Ok(Json(UnitDetail { unit, property_name, tenancies, payments, stays }))
}

#[cfg(test)]
mod tests {
    use super::bulk_labels;

    #[test]
    fn labels() {
        assert_eq!(
            bulk_labels(0, 2, 2),
            vec![
                (0, "GA".to_string()),
                (0, "GB".to_string()),
                (1, "1A".to_string()),
                (1, "1B".to_string()),
                (2, "2A".to_string()),
                (2, "2B".to_string()),
            ]
        );
    }
}
