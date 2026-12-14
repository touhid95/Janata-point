# REST API Specification
**Base URL:** `https://api.janataservice.example/v1`  **Format:** JSON (UTF-8)  **Auth:** `Authorization: Bearer <access_token>`

## 1. Conventions
- **Language:** send `Accept-Language: bn` or `en`. Bilingual fields come back already resolved (`name`), and admin endpoints also return the raw `name_bn` / `name_en`.
- **Pagination:** `?page=1&per_page=20` → `{ "data": [...], "page": 1, "per_page": 20, "total": 134 }`.
- **Money:** returned as strings (`"450.00"`) so no decimal precision is lost.
- **Time:** ISO-8601 UTC. **Location:** `{ "lat": 23.81, "lng": 90.41 }`.
- **Errors:**
```json
{ "error": { "code": "BOOKING_INVALID_TRANSITION", "message": "Cannot move from completed to on_the_way" } }
```
| HTTP | When |
|------|------|
| 400 | Validation failed (`VALIDATION_ERROR`, with a `fields` map) |
| 401 | Missing or expired token |
| 403 | Wrong role or not the owner of the resource |
| 404 | Not found (also returned for resources the caller may not see) |
| 409 | State conflict (invalid transition, duplicate review) |
| 429 | Rate limited |

- **Roles:** C = customer, W = worker, A = admin, P = public (no token).
- **Uploads:** `POST /uploads` (any logged-in user; multipart field `file`; JPEG, PNG or WebP; 5 MB max) → `201 { "url": "/v1/files/<uuid>.jpg" }`. The server resizes the image to 1280 px or less and re-encodes it as JPEG, which strips EXIF and GPS. Files are served publicly at `GET /v1/files/<name>` (random names, cached for a year). Put the returned URL into `photo_url`, `image_url`, `nid_photo_url` or `photo_urls[]` of other requests. Errors: `FILE_TOO_LARGE`, `INVALID_IMAGE`.

---

## 2. Auth
| Method | Path | Role | Body → Response |
|--------|------|------|-----------------|
| POST | `/auth/otp/request` | P | `{ phone }` → `204`. Limit 3 per 15 min per phone. **Development only:** with `SMS_PROVIDER=log` it returns `200 { dev_code }` instead, because no SMS is sent |
| POST | `/auth/otp/verify` | P | `{ phone, code, device?: { fcm_token, platform } }` → `{ access_token, refresh_token, expires_in, user, is_new }` |
| GET | `/meta` | P | → `{ dev_login, sms_test_mode }`. Tells the app which development helpers are on |
| POST | `/auth/dev-login` | P | **Development only** (`DEV_LOGIN=true`, which needs `SMS_PROVIDER=log`): `{ role }` → same response as OTP verify, with no code needed. Logs in as the first `ADMIN_PHONES` admin, demo worker `+8801800000001` (given every active service as a skill) or demo customer `+8801900000001`. Returns 404 when off |
| POST | `/auth/refresh` | P | `{ refresh_token }` → new token pair (old refresh token is revoked) |
| POST | `/auth/logout` | C W A | `{ refresh_token }` → `204` |
| GET | `/me` | C W A | → `user` (+ `worker` profile when role = worker) |
| PATCH | `/me` | C W A | `{ name?, language?, photo_url? }` |
| PUT | `/me/device-token` | C W A | `{ fcm_token, platform }` |

`user` object:
```json
{ "id": "uuid", "phone": "+8801711000000", "name": "Rahim", "role": "customer", "language": "bn", "photo_url": null }
```

## 3. Catalog (public)
| Method | Path | Notes |
|--------|------|-------|
| GET | `/areas` | Active areas |
| GET | `/categories` | Active categories with service counts |
| GET | `/services?category_id=&q=&page=` | Search with `q` matches Bangla and English names |
| GET | `/services/{id}` | Full detail including `included[]`, price and rating |
| GET | `/services/{id}/reviews?page=` | Visible reviews |

`service` object:
```json
{ "id": "uuid", "category_id": "uuid", "name": "Fan Repair", "description": "...",
  "included": ["Inspection", "Minor wiring"], "price_type": "range",
  "price_min": "300.00", "price_max": "800.00", "price_unit": "per visit",
  "image_url": "...", "avg_rating": 4.6, "rating_count": 38 }
```

## 4. Bookings: customer
| Method | Path | Notes |
|--------|------|-------|
| POST | `/bookings` | Create (see below) → `201 booking` |
| GET | `/bookings?status=&page=` | My bookings |
| GET | `/bookings/{id}` | Detail + status history + worker card (once assigned) |
| POST | `/bookings/{id}/cancel` | `{ reason }`. Allowed only while `requested` or `assigned` |
| GET | `/bookings/{id}/tracking` | `{ status, worker_location: { lat, lng, updated_at } \| null }`. Only while `on_the_way` or `in_progress` |
| POST | `/bookings/{id}/review` | `{ rating, comment? }`. Only when `completed`. `409` if a review exists |
| PATCH | `/bookings/{id}/review` | Edit within 7 days |
| POST | `/bookings/{id}/complaints` | `{ type, description, photo_urls[] }` |

Create request:
```json
{ "service_id": "uuid", "area_id": "uuid", "address": "House 12, Road 3, near mosque",
  "location": { "lat": 24.01, "lng": 90.42 }, "scheduled_for": null,
  "note": "Fan makes noise", "photo_urls": [] }
```
`booking` object:
```json
{ "id": "uuid", "code": "JSP-10023", "status": "assigned",
  "service": { "id": "uuid", "name": "Fan Repair" },
  "worker": { "id": "uuid", "name": "Karim", "phone": "+8801...", "photo_url": "...", "avg_rating": 4.8 },
  "address": "...", "location": { "lat": 24.01, "lng": 90.42 }, "scheduled_for": null,
  "price": { "type": "range", "min": "300.00", "max": "800.00" },
  "final_amount": null, "payment_status": "unpaid",
  "history": [ { "to": "requested", "at": "..." }, { "to": "assigned", "at": "..." } ],
  "created_at": "..." }
```
The worker's phone appears only while the job is active (`assigned` through `in_progress`).

## 5. Worker
| Method | Path | Notes |
|--------|------|-------|
| GET | `/worker/jobs?status=active\|completed&page=` | Bookings assigned to me |
| GET | `/worker/jobs/{id}` | Includes the customer's name, phone (while active), address and location |
| POST | `/worker/jobs/{id}/status` | `{ "to": "on_the_way" \| "in_progress" }` |
| POST | `/worker/jobs/{id}/complete` | `{ final_amount }`. Validated against price type, sets `paid`, calculates commission |
| POST | `/worker/location` | `{ lat, lng, accuracy_m }`. Accepted only while the worker has a job `on_the_way` or `in_progress`. At most 1 every 10 s |
| PATCH | `/worker/availability` | `{ is_available }` |
| GET | `/worker/earnings?from=&to=` | `{ jobs, gross_collected, commission, net, due, settlements[] }` |

## 6. Rent listings
| Method | Path | Role | Notes |
|--------|------|------|-------|
| GET | `/rentals?area_id=&type=&tenant_type=&min_rent=&max_rent=&bedrooms=&lat=&lng=&radius_m=&page=` | P | Approved listings only, newest first. `tenant_type=family` also matches listings for `any`, and `bedrooms` means "at least". `radius_m` defaults to 5000 when `lat`/`lng` are given |
| GET | `/rentals/{id}` | P | Approved listings for everyone. The owner and admins also see other statuses. `contact_phone` is included only for the owner, an admin, or someone who has enquired. A view by anyone else adds 1 to `view_count` |
| POST | `/rentals` | C | Create → status `pending`; admins are notified. Body below |
| GET | `/me/rentals` | C | My listings (all except `archived`), with `enquiry_count` and `view_count` |
| PATCH | `/me/rentals/{id}` | C | Full update (same body as create). Any edit, including a `rejected` one, goes back to `pending`. `LISTING_NOT_EDITABLE` if rented or archived |
| POST | `/me/rentals/{id}/mark-rented` | C | → `rented` |
| DELETE | `/me/rentals/{id}` | C | Status changes to `archived` → `204` |
| GET | `/me/rentals/{id}/enquiries` | C | Owner sees enquirers' names, phones and messages |
| POST | `/rentals/{id}/enquiries` | C | `{ message? }` → `201 { contact_phone }`. Repeat enquiries update the message. The owner is notified. `OWN_LISTING` on your own listing |

Listing body: `{ title, property_type, tenant_type, bedrooms, bathrooms, size_sqft?, rent_amount, advance_amount, available_from, area_id, address, location: {lat, lng}, description?, contact_phone?, photo_urls[] (≤10) }`. `contact_phone` defaults to the owner's phone. The listing object also has `id, owner_id, owner_name, area_name, lat, lng, status, rejection_reason, photos[], enquiry_count, has_enquired, view_count, created_at, updated_at`.

## 7. Notifications
| Method | Path | Notes |
|--------|------|-------|
| GET | `/notifications?page=` | C W A |
| GET | `/notifications/unread-count` | → `{ count }`. Polled by the app for the alert badge |
| POST | `/notifications/{id}/read` | |
| POST | `/notifications/read-all` | |

## 8. Admin (`/admin/*`, role A only)
**Workers**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/workers?q=&service_id=&area_id=&active=` | |
| POST | `/admin/workers` | `{ phone, name, photo_url, nid_number, nid_photo_url?, address, home_area_id, service_ids[], notes? }` |
| GET / PATCH | `/admin/workers/{id}` | Edit profile, skills, `is_active` |
| GET | `/admin/workers/{id}/balance` | From the `worker_balances` view |
| POST | `/admin/workers/{id}/settlements` | `{ amount, method, reference?, note? }` |

**Bookings**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/bookings?status=&service_id=&worker_id=&from=&to=&q=` | `q` searches code and customer phone |
| GET | `/admin/bookings/{id}` | Full detail + audit trail |
| GET | `/admin/bookings/{id}/suggested-workers` | Skill match, distance, rating, open jobs |
| POST | `/admin/bookings/{id}/assign` | `{ worker_id }`. Works for `requested` (assign) or `assigned` / `on_the_way` (reassign) |
| POST | `/admin/bookings/{id}/status` | `{ to, note, final_amount? }`. Admin override (e.g. complete or cancel). `final_amount` is required when `to` = `completed`, and the admin may go outside the price range |
| PATCH | `/admin/bookings/{id}/payment` | `{ final_amount?, payment_status? }`. Commission recalculated and audit-logged |

**Catalog:** `GET/POST /admin/categories`, `PATCH /admin/categories/{id}`; `GET/POST /admin/services`, `PATCH /admin/services/{id}`; `GET/POST /admin/areas`, `PATCH /admin/areas/{id}`. Areas take an optional `boundary` (a GeoJSON Polygon in lng/lat). Bookings whose pin falls outside it get `OUT_OF_SERVICE_AREA`. Send `"clear_boundary": true` in the PATCH body to remove it.

**Rentals:** `GET /admin/rentals?status=` (pending first; admins see `contact_phone`), `POST /admin/rentals/{id}/approve`, `POST /admin/rentals/{id}/reject { reason }` (reason required). Only `pending` listings can be reviewed (`LISTING_NOT_PENDING`). The owner is notified either way, and the action is audit-logged.

**Complaints:** `GET /admin/complaints?status=`, `PATCH /admin/complaints/{id} { status, resolution_note }`.

**Reviews:** `PATCH /admin/reviews/{id} { is_hidden }`.

**Users:** `GET /admin/users?q=&role=`, `PATCH /admin/users/{id} { status }` (block or unblock).

**Reports**
| Method | Path | Response |
|--------|------|----------|
| GET | `/admin/reports/summary?from=&to=` | `{ from, to, bookings, requested, assigned, on_the_way, in_progress, completed, cancelled, gross, commission, outstanding_dues, new_customers, open_complaints, pending_listings, avg_rating }` |
| GET | `/admin/reports/daily?from=&to=` | One row per day: `{ day, bookings, completed, gross, commission }` |
| GET | `/admin/reports/services?from=&to=` | Per service: `bookings, completed, cancelled, gross, commission, avg_rating` |
| GET | `/admin/reports/workers?from=&to=` | Per worker: `jobs_completed, gross, commission, due` (current), `avg_rating, is_active` |
| GET | `/admin/reports/cancellations?from=&to=` | `{ cancelled_by (role), reason, count }` |
| GET | `/admin/reports/{name}.csv?...` | CSV download of any report above (UTF-8 with BOM so Excel shows Bangla; the summary comes as `metric,value` rows) |

Dates are `YYYY-MM-DD`, `to` is inclusive, and the default is the last 30 days. Bookings are counted by creation date. Completed and cancelled counts and money are counted by the date they completed or were cancelled. `outstanding_dues`, `open_complaints` and `pending_listings` are current totals.

## 9. Business-rule error codes
| Code | Meaning |
|------|---------|
| `OTP_INVALID` / `OTP_EXPIRED` / `OTP_TOO_MANY_ATTEMPTS` | Login problems |
| `USER_BLOCKED` | Account blocked |
| `OUT_OF_SERVICE_AREA` | Booking location is outside the town |
| `TOO_MANY_OPEN_BOOKINGS` | More than 5 open bookings |
| `BOOKING_INVALID_TRANSITION` | Status change not allowed |
| `CANCEL_NOT_ALLOWED` | The customer tried to cancel after `assigned` |
| `AMOUNT_OUT_OF_RANGE` | `final_amount` violates the price rule |
| `WORKER_NOT_ELIGIBLE` | Inactive, or lacks the skill |
| `REVIEW_EXISTS` / `REVIEW_WINDOW_CLOSED` | |
| `LISTING_NOT_EDITABLE` | Listing is rented or archived |
| `INVALID_PHONE` | Not a valid Bangladeshi mobile number (accepts `01…`, `8801…`, `+8801…`) |
| `OTP_RATE_LIMITED` | More than 3 codes requested in 15 minutes (HTTP 429) |
| `WRONG_ROLE` | Logged in, but the endpoint is for another role (HTTP 403) |
| `SERVICE_UNAVAILABLE` / `INVALID_AREA` | Booking refers to an inactive service or unknown area |
| `ALREADY_ASSIGNED` | Admin assigned the worker who already has the job |
| `BOOKING_NOT_COMPLETED` | Review or payment correction before completion |
| `NO_ACTIVE_JOB` | Worker sent a location without a job `on_the_way` / `in_progress` |
| `LOCATION_RATE_LIMITED` | Location sent less than 10 s after the previous one (HTTP 429) |
| `PHONE_IN_USE` | Admin tried to register a worker with a phone that already has an account |
| `DUPLICATE` / `INVALID_REFERENCE` / `VALIDATION_ERROR` | Database unique, foreign-key or check constraint failed |
| `FILE_TOO_LARGE` / `INVALID_IMAGE` | Upload over 5 MB, or not a JPEG/PNG/WebP image |
| `OWN_LISTING` | Enquiry on your own rent listing |
| `LISTING_NOT_PENDING` | Admin tried to approve or reject a listing that is not `pending` |
| `UNIT_HAS_TENANT` | Unit has a current tenant: cannot set it vacant/repair or add a second tenant (§12) |
| `UNIT_HAS_HISTORY` | Unit has tenants or day stays on record and cannot be deleted (§12) |
| `STAY_OVERLAP` / `OVERLAP` | The room is already booked on some of those days (`OVERLAP` = the database no-overlap rule, HTTP 409) (§12) |
| `NOT_DAILY_UNIT` | Day stay on a unit rented only `monthly` (§12) |
| `INVALID_GROUP_URL` | Not a Facebook group link (§12) |
| `NOTHING_VACANT` | "Post now" found no vacant unit with auto-post on (HTTP 409) (§12) |
| `FB_APP_NOT_READY` | "Log in with Facebook" started but `FB_APP_ID`, `FB_APP_SECRET` or `PUBLIC_BASE_URL` is not set on the server (§12) |

**Status:** All sections are implemented in `backend/`.

**Profile photo:** `PATCH /me { photo_url }`. Leave it out to keep the current photo, or send `""` to remove it.

---

## 9. Message Orders, Facebook Page Webhook & Live Order Chat

| Method & Path | Auth | Purpose |
|---------------|------|---------|
| `POST /v1/message-orders` | Any user (`AuthUser`) | Submit a free-text order message from the app (`{ category?, message_text, sender_name?, sender_phone? }`). Returns `201 Created` with generated code `MSG-XXXXXX`. For customers the request is also posted into their inbox chat (`[Order request MSG-… · category] text`), so the AI agent / team follows up (§11). |
| `GET /v1/message-orders` | Any user (`AuthUser`) | List message orders (`?source=app\|facebook_page&status=...`). Customers see their own; Admins see all sources including Facebook Page orders. |
| `PATCH /v1/admin/message-orders/:id` | Admin | Update status (`new\|reviewing\|converted\|closed`) and/or `admin_reply`. For `source = 'facebook_page'`, the reply is sent to Messenger (`integrations::facebook::send`). |
| `GET/POST /v1/webhooks/facebook` | Public | Moved to the unified inbox — see §11 (Messenger messages, button taps, echoes and Page comments now go to the inbox and the AI agent, not to `message_orders`). |
| `GET /v1/chat/:thread_type/:thread_id` | Any user (`AuthUser`) | List live conversation messages for `booking`, `food_delivery`, `service_work`, or `message_order` threads. Booking threads: only the booking's customer, its assigned worker (`bookings.worker_id`) and admins. |
| `POST /v1/chat/:thread_type/:thread_id` | Any user (`AuthUser`) | Send a live message (`{ body, sender_role?, sender_name? }`) to the assigned rider/worker/customer. |

---

## 10. Management Post Suggestions & Facebook Page Publishing

| Method & Path | Auth | Purpose |
|---------------|------|---------|
| `GET /v1/admin/post-suggestions` | Admin | Computes live town signals (`todays_orders`, `fb_messages_7d`, `total_messages_7d`, `active_workers`) and generates 10 bilingual suggestions (`todays_order`, `page_activity`, `new_deal`, `current_deal`, `promo`, `special_occasion` (`new_joining`, `customer_response`, `group_response`), `notice`, `custom`). |
| `GET /v1/admin/posts` | Admin | Lists saved drafts and published Facebook Page posts (`?status=&category=`). |
| `POST /v1/admin/posts` | Admin | Creates a draft post or publishes immediately (`publish_now: true`) via Meta Graph API (`{page_id}/feed` or `/photos`; dry-run when `FB_PAGE_ACCESS_TOKEN` is empty). |
| `PATCH /v1/admin/posts/:id` | Admin | Updates caption, category, hashtags, photo, or status and optionally publishes (`publish_now: true`). |
| `POST /v1/admin/posts/:id/publish` | Admin | Publishes an existing draft post to the connected Facebook Page. |

*Planned (UC-26, not built):* endpoints to render a post's square image and short video with ffmpeg and to publish a video/Reel. No API exists yet; the renderer is a script ([04-architecture.md §2e](04-architecture.md)).

---

## 11. Unified inbox & AI agent

**Customer (role C, app chat)**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/me/inbox?since=` | `{ conversation_id, typing, messages[] }` — the customer's chat with the business (AI + team). Internal notes/events are never returned. Poll every ~3 s with `since` = last `created_at`. |
| POST | `/me/inbox/messages` | `{ text, photo_urls[] (≤3, from /uploads), payload? }`. `payload` = a tapped button: `WANT:<service_id>` (card) or `CHOICE:<label>` (choices). → `201`. The agent replies after `AI_DEBOUNCE_MS`. |

Message object: `{ id, direction (in|out|internal), author (customer|ai|staff|system), author_name, channel (app|messenger|fb_comment|internal), kind (text|cards|choices|bill|comment_reply|event|note), body, attachments[{type,url}], meta, error, created_at }`. `meta.cards[] = { service_id, title, subtitle, image_url, app_image }`; `meta.options[]` for choices; `meta.code` / `booking_id` for bills.

**Team (role A)**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/inbox?status=open|done|snoozed|all&filter=needs_human|mine|ai|human|unassigned&channel=&q=&page=` | Chats; `q` matches name, phone, booking code or any message text. Needs-human first. |
| GET | `/admin/inbox/counts` | `{ open, needs_human, mine, unread, open_tickets, unanswered }` for badges |
| GET | `/admin/inbox/:id?since=` | `{ conversation, contact, typing, messages[], bookings[], tickets[], stats }`; marks it read |
| POST | `/admin/inbox/:id/messages` | `{ text }`: staff reply on the customer's channel; pauses the AI for `human_timeout_minutes`. **`"."` alone toggles the AI** (not sent). → `{ id, handler, human_until }` |
| POST | `/admin/inbox/:id/notes` | `{ text }` internal note |
| POST | `/admin/inbox/:id/handler` | `{ handler: "human", minutes? }` take over (no minutes = until handed back) / `{ handler: "ai" }` hand back (the agent answers a waiting customer at once) |
| PATCH | `/admin/inbox/:id` | `{ status?: open|done|snoozed, snoozed_until?, assigned_to?, unassign?, needs_human? }` |
| POST | `/admin/inbox/:id/assist` | `{ mode: summary|suggest|ask, question? }` → `{ text }` (AI helper; no tools; cost logged as `assist`) |
| PATCH | `/admin/contacts/:id` | `{ name?, phone?, salutation?: sir|madam|none, notes?, ai_enabled?, is_tester? }` |
| GET / PATCH | `/admin/tickets?status=active|open|in_progress|resolved`, `/admin/tickets/:id { status?, assigned_to? }` | Support tickets |
| GET / PATCH | `/admin/agent/settings` | `{ settings: { enabled, practice_mode, instructions, human_timeout_minutes, comment_followup_minutes }, configured, model, effort, facebook_connected, facebook_signature_check }` |
| GET / POST / PATCH / DELETE | `/admin/agent/knowledge`, `/admin/agent/knowledge/:id` | Row: `{ id, category, question, answer, language: bn|en|both, tags: string[], active, source: manual|unanswered|import, updated_at }`. POST needs `question` + `answer` (others optional; language guessed from the script); PATCH changes any of `category, question, answer, language, tags, active`; DELETE → 204. `VALIDATION_ERROR` when empty or too long (question 500, answer 4000, category 60) |
| GET | `/admin/agent/knowledge/export?format=csv|jsonl&rows=all|active` | File download. `csv` (default: all rows) = UTF-8 BOM, columns `id,category,question,answer,language,tags,active,source,updated_at`. `jsonl` (default: active rows) = one `{ messages: [system, user, assistant], metadata: { id, category, language, tags } }` per line for AI fine-tuning |
| POST | `/admin/agent/knowledge/import` | `{ csv, dry_run? }` → `{ added, updated, errors: [{ line, message }], dry_run }`. Needs `question` and `answer` columns; a known `id` updates, otherwise adds (source `import`). Bad rows are skipped and listed. `dry_run: true` only previews. Max 2,000 rows / 2 MB |
| GET | `/admin/agent/unanswered` | Most-asked first |
| POST | `/admin/agent/unanswered/:id/resolve` | `{ answer?, category? }` → teaches it (knowledge-book row, source `unanswered`) or just dismisses |
| GET | `/admin/agent/usage?from=&to=` | Totals (`cost_usd`, `cost_bdt`, `avg_cost_per_reply_bdt`, runs, tokens, hand-offs, errors, customer/AI/team messages, `bookings_by_ai`) + `lines[]` (every run) |
| POST | `/admin/agent/test` | → `{ conversation_id }` of the admin's own test chat (answered even in practice mode) |
| POST | `/admin/agent/test/:conversation_id/messages` | `{ text, photo_urls?, payload? }` — the admin writes **as a customer** |

**Facebook connection (role A)**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/facebook/status` | `{ connected, page {id,name}, token {type, is_valid, expires_at}, signature_check, permissions[{permission, use_case, why, granted}], webhook_fields[{field, subscribed}], webhook_path, problems[] }`. Permissions are checked with `debug_token` (needs `FB_APP_ID` + `FB_APP_SECRET`); `granted: null` = could not check |
| POST | `/admin/facebook/subscribe` | Subscribes the Page to `messages, messaging_postbacks, message_echoes, feed` (`POST /{FB_PAGE_ID}/subscribed_apps`) and returns the new status. `400 FACEBOOK_ERROR` with Meta's message on failure |

**Facebook webhook (public)**
| Method | Path | Notes |
|--------|------|-------|
| GET | `/webhooks/facebook` | Meta verification (`hub.verify_token` = `FB_VERIFY_TOKEN`) |
| POST | `/webhooks/facebook` | Requires a valid `X-Hub-Signature-256` when `FB_APP_SECRET` is set (`403 BAD_SIGNATURE`). Handles `messaging` (text, images, quick replies, postbacks, reply-to, echoes) and `changes` field `feed` (new comments). Answers `200 { ok, events }` at once; work runs in the background. Subscribe the Page to `messages`, `messaging_postbacks`, `message_echoes`, `feed`. |

Errors: `AI_OFF` (no API key), `AI_ERROR`, `AI_REFUSED` (assist), `NOT_A_TEST_CHAT`, `BAD_SIGNATURE`.

---

## 12. Property management & daily vacancy post (UC-27 to UC-30)

All routes are admin only (role A). Money is sent and returned as decimal strings (`"15000.00"`; numbers are accepted too). `month` is `YYYY-MM` (default: this month in Bangladesh time); dates are `YYYY-MM-DD`.

### Buildings and units

| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/properties?month=&archived=` | Buildings (active first; `archived=true` also lists archived ones). Each: `{ id, name, area_id, area_name, address, floors, contact_phone, description, photo_urls[], active, created_at, updated_at, units, vacant, occupied, maintenance, unpaid }` (`unpaid` = tenants who have not paid that month in full) |
| POST | `/admin/properties` | `{ name, area_id?, address?, floors (1–60, default 1), contact_phone?, description?, photo_urls[] (≤10) }` → 201 building |
| GET | `/admin/properties/:id?month=` | `{ property, month, today, units[] }`; units top floor first. Unit: `{ id, property_id, floor, label, unit_type, tenant_type, bedrooms, bathrooms, size_sqft, rent_basis, monthly_rent, daily_rent, advance_amount, status, available_from, description, photo_urls[], auto_post, tenancy_id, tenant_name, tenant_phone, tenant_since, tenant_leaves, agreed_rent, pay_due, pay_paid, pay_status (paid\|partial\|unpaid, for that month), stay_id, stay_guest, stay_until (day guest today) }` |
| PATCH | `/admin/properties/:id` | Full update: the POST body plus `active`. Floors cannot go below the highest unit's floor |
| POST | `/admin/properties/:id/units` | `{ floor (0 = ground … floors), label (≤30, unique in the building), unit_type?, tenant_type?, bedrooms?, bathrooms?, size_sqft?, rent_basis? (monthly\|daily\|both, default monthly), monthly_rent (unless daily), daily_rent (unless monthly), advance_amount?, available_from?, description?, photo_urls[]?, auto_post? (default true) }` → 201 unit |
| POST | `/admin/properties/:id/units/bulk` | Quick setup `{ floor_from, floor_to, per_floor (1–26), unit_type?, tenant_type?, bedrooms?, bathrooms?, size_sqft?, rent_basis?, monthly_rent?, daily_rent?, advance_amount? }` → 201 `{ created }`. Labels `1A, 1B…`, ground floor `GA, GB…`; existing labels are skipped |
| GET | `/admin/units/:id?month=` | `{ unit, property_name, tenancies[], payments[] (last 24), stays[] (from 60 days ago) }` |
| PATCH | `/admin/units/:id` | Full update with the unit POST body |
| DELETE | `/admin/units/:id` | 204. `UNIT_HAS_HISTORY` if it has tenancies or stays |
| POST | `/admin/units/:id/status` | One-tap `{ status: vacant\|occupied\|maintenance, available_from? }` → unit. `UNIT_HAS_TENANT` when setting vacant/repair while a tenant lives there |

### Tenants and rent

| Method | Path | Notes |
|--------|------|-------|
| POST | `/admin/units/:id/tenancy` | Move in `{ tenant_name, tenant_phone?, start_date? (default today), monthly_rent? (default the unit's), advance_paid?, note? }` → 201 tenancy `{ id, unit_id, tenant_name, tenant_phone, start_date, end_date, monthly_rent, advance_paid, note, created_at }`. Unit becomes `occupied`. `UNIT_HAS_TENANT` if one already lives there |
| PATCH | `/admin/tenancies/:id` | `{ tenant_name, tenant_phone?, start_date?, monthly_rent?, advance_paid?, note? }` → tenancy |
| POST | `/admin/tenancies/:id/end` | Move out `{ end_date? (default today) }` → unit. Today or earlier: the unit is `vacant` now. Later: it stays `occupied` with `available_from = end_date` and is freed on that day by the background job |
| PUT | `/admin/tenancies/:id/payments/:month` | Record a month `{ amount_paid, amount_due?, paid_on? (default today when > 0), method? (cash\|bkash\|nagad\|bank\|adjustment), note? }` → `{ id, tenancy_id, period_month, amount_due, amount_paid, paid_on, method, note, updated_at }`. `amount_paid: 0` marks it unpaid again |
| GET | `/admin/rent-roll?month=&property_id=` | `{ month, rows[], total_due, total_paid, paid, partial, unpaid, stays[], stays_total, stays_paid }`. Row: `{ tenancy_id, unit_id, property_id, property_name, floor, label, tenant_name, tenant_phone, amount_due, amount_paid, paid_on, method, note, status }`; `stays` = booked day stays starting that month |

### Day stays

| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/units/:id/stays?from=&to=` | Stays touching the range (default 30 days back to 90 ahead): `{ id, unit_id, guest_name, guest_phone, check_in, check_out, daily_rate, total_amount, amount_paid, paid_on, method, status, note, created_at }` |
| POST | `/admin/units/:id/stays` | `{ guest_name, guest_phone?, check_in, check_out? or days? (default 1; 1–365), daily_rate? (default the unit's), amount_paid?, method?, note? }` → 201 stay; `total_amount = days × rate`. `NOT_DAILY_UNIT`, `STAY_OVERLAP` |
| PATCH | `/admin/stays/:id` | `{ amount_paid?, paid_on?, method?, note?, status? (booked\|cancelled) }` → stay |

### Daily vacancy post

| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/vacancy/settings` | `{ enabled, post_time ("09:00:00"), post_mode (per_unit\|per_building), post_to_page, include_daily, footer, hashtags, last_run_on, updated_at, page_connected (Page token set), pictures_public (PUBLIC_BASE_URL set), active_groups }` |
| PATCH | `/admin/vacancy/settings` | `{ enabled, post_time ("HH:MM", Asia/Dhaka), post_mode, post_to_page, include_daily, footer?, hashtags? }`. Switching it on after today's time has passed starts tomorrow |
| GET | `/admin/vacancy/preview` | Today's posts without pictures, nothing saved: `[{ property_id, property_name, unit_ids[], caption, photo }]` |
| POST | `/admin/vacancy/run` | Post now (also when switched off) → same shape as `GET /admin/vacancy/posts` for today. `NOTHING_VACANT` if there is nothing to post |
| GET | `/admin/vacancy/posts?date=` | `{ date, days[] (recent days with posts), posts[] }`. Post: `{ id, run_date, source (schedule\|manual), property_id, property_name, unit_ids[], caption, image_url, page_status (pending\|published\|dry_run\|failed\|skipped), fb_post_id, error, created_at, shares[{ id, group_id, group_name, group_url, status, shared_at }] }` |
| POST | `/admin/vacancy/shares/:id` | `{ status: shared\|skipped\|pending }` (tick a group off) |
| GET | `/admin/fb-groups` | `[{ id, name, url, active, last_shared_at, created_at }]` |
| POST | `/admin/fb-groups` | `{ url, name? (default: last part of the link), active? }` → 201. Accepts facebook.com / m. / web. / fb.com links; the query string is removed. `INVALID_GROUP_URL`, `DUPLICATE` |
| PATCH | `/admin/fb-groups/:id` | `{ url, name?, active? }` |
| DELETE | `/admin/fb-groups/:id` | 204 (its share rows go too) |

### Facebook Page connection ("Log in with Facebook")

| Method | Path | Notes |
|--------|------|-------|
| GET | `/admin/facebook/connection?check=` | `{ app_ready, redirect_uri, source (login\|env\|none), page_id, page_name, fb_user_name, connected_at, token_ok, token_error, pending_pages[{ page_id, page_name, fb_user_name }] }`. `check=true` asks Facebook whether the Page token still works |
| POST | `/admin/facebook/oauth/start` | → `{ url }`: the Facebook login dialog (`scope=pages_show_list,pages_manage_posts,pages_read_engagement`, signed `state` valid 15 min). `FB_APP_NOT_READY` |
| GET | `/facebook/oauth/callback?code=&state=` | Public (Facebook sends the browser here). Swaps the code for a long-lived user token, reads `/me/accounts` (Pages with `CREATE_CONTENT`), connects a single Page or keeps several for choosing, then redirects to `/autopost?fb=connected\|choose\|error&msg=` |
| POST | `/admin/facebook/pages/:page_id/connect` | Pick one of the pending Pages → connection |
| DELETE | `/admin/facebook/connection` | 204: disconnect (posts fall back to `FB_PAGE_ACCESS_TOKEN`, else dry run) |

Publishing (here and §10) uses the Page connected above, else `FB_PAGE_ACCESS_TOKEN` + `FB_PAGE_ID` (permission `pages_manage_posts`; the picture is sent as `PUBLIC_BASE_URL` + `/v1/files/…`). There is no endpoint for posting to groups: Meta removed the Groups API (`publish_to_groups`) on 22 April 2024.

