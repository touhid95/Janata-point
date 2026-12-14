//! All HTTP routes, mounted under `/v1`. See docs/03-api.md.

pub mod admin;
pub mod auth;
pub mod bookings;
pub mod catalog;
pub mod inbox;
pub mod knowledge;
pub mod messages;
pub mod notifications;
pub mod posts;
pub mod rentals;
pub mod uploads;
pub mod worker;

use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderValue, Method},
    routing::{get, patch, post, put},
    Json, Router,
};
use serde_json::{json, Value};
use tower::ServiceBuilder;
use tower_http::{
    cors::{AllowOrigin, Any, CorsLayer},
    services::ServeDir,
    set_header::SetResponseHeaderLayer,
    trace::TraceLayer,
};

use crate::{error::AppResult, state::AppState};

async fn healthz(State(st): State<AppState>) -> AppResult<Json<Value>> {
    sqlx::query("SELECT 1").execute(&st.db).await?;
    Ok(Json(json!({ "status": "ok" })))
}

fn api() -> Router<AppState> {
    Router::new()
        // Auth & profile
        .route("/auth/otp/request", post(auth::request_otp))
        .route("/auth/otp/verify", post(auth::verify_otp))
        .route("/auth/refresh", post(auth::refresh))
        .route("/auth/logout", post(auth::logout))
        .route("/auth/dev-login", post(auth::dev_login))
        .route("/meta", get(auth::meta))
        .route("/me", get(auth::me).patch(auth::update_me))
        .route("/me/device-token", put(auth::put_device_token))
        // Public catalog
        .route("/areas", get(catalog::areas))
        .route("/categories", get(catalog::categories))
        .route("/services", get(catalog::services))
        .route("/services/:id", get(catalog::service))
        .route("/services/:id/reviews", get(catalog::service_reviews))
        // Customer bookings
        .route("/bookings", post(bookings::create).get(bookings::list))
        .route("/bookings/:id", get(bookings::get_one))
        .route("/bookings/:id/cancel", post(bookings::cancel))
        .route("/bookings/:id/tracking", get(bookings::tracking))
        .route("/bookings/:id/review", post(bookings::create_review).patch(bookings::update_review))
        .route("/bookings/:id/complaints", post(bookings::create_complaint))
        // Worker
        .route("/worker/jobs", get(worker::jobs))
        .route("/worker/jobs/:id", get(worker::job))
        .route("/worker/jobs/:id/status", post(worker::set_status))
        .route("/worker/jobs/:id/complete", post(worker::complete))
        .route("/worker/location", post(worker::location))
        .route("/worker/availability", patch(worker::availability))
        .route("/worker/earnings", get(worker::earnings))
        // Photos
        .route(
            "/uploads",
            post(uploads::upload).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD_BYTES + 64 * 1024)),
        )
        // Home rent
        .route("/rentals", get(rentals::browse).post(rentals::create))
        .route("/rentals/:id", get(rentals::get_one))
        .route("/rentals/:id/enquiries", post(rentals::enquire))
        .route("/me/rentals", get(rentals::mine))
        .route("/me/rentals/:id", patch(rentals::update).delete(rentals::remove))
        .route("/me/rentals/:id/mark-rented", post(rentals::mark_rented))
        .route("/me/rentals/:id/enquiries", get(rentals::enquiries))
        .route("/admin/rentals", get(admin::rentals::list))
        .route("/admin/rentals/:id/approve", post(admin::rentals::approve))
        .route("/admin/rentals/:id/reject", post(admin::rentals::reject))
        .route("/admin/reports/:name", get(admin::reports::report))
        // Buildings, units, tenants, rent roll and day stays (UC-27 to UC-29)
        .route("/admin/properties", get(admin::properties::list).post(admin::properties::create))
        .route("/admin/properties/:id", get(admin::properties::get_one).patch(admin::properties::update))
        .route("/admin/properties/:id/units", post(admin::properties::create_unit))
        .route("/admin/properties/:id/units/bulk", post(admin::properties::bulk_units))
        .route(
            "/admin/units/:id",
            get(admin::properties::get_unit).patch(admin::properties::update_unit).delete(admin::properties::delete_unit),
        )
        .route("/admin/units/:id/status", post(admin::properties::set_status))
        .route("/admin/units/:id/tenancy", post(admin::properties::add_tenancy))
        .route("/admin/units/:id/stays", get(admin::properties::list_stays).post(admin::properties::add_stay))
        .route("/admin/tenancies/:id", patch(admin::properties::update_tenancy))
        .route("/admin/tenancies/:id/end", post(admin::properties::end_tenancy))
        .route("/admin/tenancies/:id/payments/:month", put(admin::properties::record_payment))
        .route("/admin/rent-roll", get(admin::properties::rent_roll))
        .route("/admin/stays/:id", patch(admin::properties::update_stay))
        // Daily vacancy post: Facebook Page + one-tap group sharing (UC-30)
        .route("/admin/vacancy/settings", get(admin::vacancy::get_settings).patch(admin::vacancy::update_settings))
        .route("/admin/vacancy/preview", get(admin::vacancy::preview))
        .route("/admin/vacancy/run", post(admin::vacancy::run_now))
        .route("/admin/vacancy/posts", get(admin::vacancy::list_posts))
        .route("/admin/vacancy/shares/:id", post(admin::vacancy::update_share))
        .route("/admin/fb-groups", get(admin::vacancy::list_groups).post(admin::vacancy::add_group))
        .route("/admin/fb-groups/:id", patch(admin::vacancy::update_group).delete(admin::vacancy::delete_group))
        // "Log in with Facebook" to connect the Page for to-let posts (UC-30)
        .route(
            "/admin/facebook/connection",
            get(admin::facebook_connect::get_connection).delete(admin::facebook_connect::disconnect),
        )
        .route("/admin/facebook/oauth/start", post(admin::facebook_connect::start))
        .route("/admin/facebook/pages/:page_id/connect", post(admin::facebook_connect::choose))
        .route("/facebook/oauth/callback", get(admin::facebook_connect::callback))
        // Notifications
        .route("/notifications/unread-count", get(notifications::unread_count))
        .route("/notifications", get(notifications::list))
        .route("/notifications/read-all", post(notifications::read_all))
        .route("/notifications/:id/read", post(notifications::read))
        // Message orders, live order chat & Facebook Page webhooks
        .route("/message-orders", post(messages::create_message_order).get(messages::list_message_orders))
        .route("/admin/message-orders/:id", patch(messages::admin_update_message_order))
        .route("/chat/:thread_type/:thread_id", get(messages::list_chat).post(messages::send_chat))
        // Unified inbox + AI agent (Facebook webhook: Messenger, echoes, Page comments)
        .route("/webhooks/facebook", get(inbox::facebook_verify).post(inbox::facebook_webhook))
        .route("/me/inbox", get(inbox::my_inbox))
        .route("/me/inbox/messages", post(inbox::my_send))
        .route("/admin/inbox", get(inbox::list))
        .route("/admin/inbox/counts", get(inbox::counts))
        .route("/admin/inbox/:id", get(inbox::get_one).patch(inbox::update))
        .route("/admin/inbox/:id/messages", post(inbox::staff_send))
        .route("/admin/inbox/:id/notes", post(inbox::add_note))
        .route("/admin/inbox/:id/handler", post(inbox::set_handler))
        .route("/admin/inbox/:id/assist", post(inbox::assist))
        .route("/admin/contacts/:id", patch(inbox::update_contact))
        .route("/admin/tickets", get(inbox::tickets))
        .route("/admin/tickets/:id", patch(inbox::update_ticket))
        .route("/admin/agent/settings", get(inbox::get_settings).patch(inbox::update_settings))
        .route("/admin/agent/knowledge", get(knowledge::list).post(knowledge::add))
        .route("/admin/agent/knowledge/export", get(knowledge::export))
        .route("/admin/agent/knowledge/import", post(knowledge::import))
        .route("/admin/agent/knowledge/:id", patch(knowledge::update).delete(knowledge::remove))
        .route("/admin/agent/unanswered", get(inbox::unanswered))
        .route("/admin/agent/unanswered/:id/resolve", post(inbox::resolve_unanswered))
        .route("/admin/agent/usage", get(inbox::usage))
        .route("/admin/agent/test", post(inbox::test_chat))
        .route("/admin/agent/test/:id/messages", post(inbox::test_send))
        .route("/admin/facebook/status", get(inbox::facebook_status))
        .route("/admin/facebook/subscribe", post(inbox::facebook_subscribe))
        // Management Facebook Page Post Suggestions & Publishing
        .route("/admin/post-suggestions", get(posts::suggestions))
        .route("/admin/posts", get(posts::list_posts).post(posts::create_post))
        .route("/admin/posts/:id", patch(posts::update_post))
        .route("/admin/posts/:id/publish", post(posts::publish_post))
        // Admin
        .route("/admin/categories", get(admin::catalog::list_categories).post(admin::catalog::create_category))
        .route("/admin/categories/:id", patch(admin::catalog::update_category))
        .route("/admin/services", get(admin::catalog::list_services).post(admin::catalog::create_service))
        .route("/admin/services/:id", patch(admin::catalog::update_service))
        .route("/admin/areas", get(admin::catalog::list_areas).post(admin::catalog::create_area))
        .route("/admin/areas/:id", patch(admin::catalog::update_area))
        .route("/admin/workers", get(admin::workers::list).post(admin::workers::create))
        .route("/admin/workers/:id", get(admin::workers::get_one).patch(admin::workers::update))
        .route("/admin/workers/:id/balance", get(admin::workers::balance))
        .route("/admin/workers/:id/settlements", post(admin::workers::add_settlement))
        .route("/admin/bookings", get(admin::bookings::list))
        .route("/admin/bookings/:id", get(admin::bookings::get_one))
        .route("/admin/bookings/:id/suggested-workers", get(admin::bookings::suggested_workers))
        .route("/admin/bookings/:id/assign", post(admin::bookings::assign))
        .route("/admin/bookings/:id/status", post(admin::bookings::set_status))
        .route("/admin/bookings/:id/payment", patch(admin::bookings::payment))
        .route("/admin/complaints", get(admin::support::list_complaints))
        .route("/admin/complaints/:id", patch(admin::support::update_complaint))
        .route("/admin/reviews/:id", patch(admin::support::update_review))
        .route("/admin/users", get(admin::support::list_users))
        .route("/admin/users/:id", patch(admin::support::update_user))
}

pub fn router(state: AppState) -> Router {
    let cors = if state.cfg.cors_origins.is_empty() {
        CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any)
    } else {
        let origins: Vec<HeaderValue> = state.cfg.cors_origins.iter().filter_map(|o| o.parse().ok()).collect();
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(origins))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
            .allow_headers(Any)
    };
    // Uploaded photos. File names are random UUIDs, so they cannot be guessed.
    let files = ServiceBuilder::new()
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        ))
        .service(ServeDir::new(&state.cfg.upload_dir));
    Router::new()
        .route("/healthz", get(healthz))
        .nest_service("/v1/files", files)
        .nest("/v1", api())
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}
