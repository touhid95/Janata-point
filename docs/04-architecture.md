# Architecture

## 1. System overview

```mermaid
flowchart LR
    A[Android app<br/>Customer + Worker modes] -- HTTPS/JSON --> N[Nginx<br/>TLS, gzip]
    W[Admin web panel<br/>React SPA] -- HTTPS/JSON --> N
    N --> API[Rust API<br/>Axum + Tokio]
    API --> DB[(PostgreSQL 16<br/>+ PostGIS)]
    API --> S3[(Object storage<br/>photos)]
    API --> J[Background jobs<br/>Tokio tasks + DB queue]
    J --> FCM[Firebase Cloud Messaging]
    J --> SMS[SMS gateway<br/>e.g. SSL Wireless / BulkSMSBD]
    A -. maps .-> GM[Google Maps SDK]
    W -. maps .-> GM
```

| Component | Technology | Why |
|-----------|-----------|-----|
| API | Rust, **Axum 0.7**, Tokio, Tower | Fast, safe, low memory. Runs cheaply on a small server |
| DB access | **SQLx** (runtime-checked SQL, Postgres) | Plain SQL with typed row mapping. Builds without a live database. PostGIS through raw SQL |
| Database | PostgreSQL 16 + PostGIS 3 | Relational data plus distance queries |
| Auth | Phone OTP + JWT (`jsonwebtoken`), refresh tokens in the database | No passwords. Easy for local users |
| Files | S3-compatible storage (Cloudflare R2, DigitalOcean Spaces or MinIO) | Cheap. Image URLs go to a CDN |
| Push | FCM HTTP v1 API via `reqwest` | Android + web |
| SMS | Bangladeshi SMS gateway over HTTP | OTP codes and key alerts |
| Android | Kotlin, Jetpack Compose (Material 3), Navigation Compose, OkHttp, Coil, OpenStreetMap Compose canvas | Native performance, Light/Dark themes, Compose Previews |
| Admin panel | React + TypeScript (Vite), TanStack Query, a component library (e.g. Ant Design) | Quick to build tables and forms |
| Hosting | One VPS (2 vCPU / 4 GB), Docker Compose, Nginx, Let's Encrypt | Enough for one town. Scale later |
| Media rendering | **ffmpeg 7.1** (Debian trixie package in the API image) driven by `scripts/render-post.sh` | Free, runs on the same VPS, shapes Bangla text with harfbuzz. See §2e |

## 2. Rust backend layout

This is the layout as built. Items marked *(planned)* are not written yet.

```
backend/
├── Cargo.toml
├── Dockerfile                  # multi-stage build → small Debian image
├── docker-compose.yml          # PostGIS + API for local development
├── .env.example                # copy to .env
├── migrations/                 # sqlx migrations, run automatically at startup (source of truth for the schema)
│   ├── 0001_init.sql
│   ├── 0002_worker_balances_scale.sql
│   ├── 0003_message_orders_and_chat.sql
│   ├── 0004_ai_inbox.sql
│   ├── 0005_facebook_posts.sql
│   ├── 0006_knowledge_book_table.sql
│   └── 0007_property_management.sql   # buildings, units, tenancies, rent_payments, daily_stays, fb_groups, vacancy posts (§2f)
├── content/                    # brand DNA for generated posts: brand.env (colours, fonts, names, CTA) + fonts/ (Hind Siliguri, Wix Madefor Display) + default_rent.webp (stock flat photo for vacancy posts)
├── scripts/render-post.sh      # ffmpeg renderer: square.jpg (1080²) + reel.mp4 (1080×1920) from photos + headline (§2e)
├── scripts/render-square.py    # vacancy post picture (1080²) in the same look, Bangla shaped by Pillow + libraqm (§2f)
└── src/
    ├── main.rs                 # config, DB pool, migrations, admin bootstrap, hourly cleanup task, inbox + vacancy-post background loops, server
    ├── config.rs               # env vars: DATABASE_URL, JWT_SECRET, OTP_PEPPER, ADMIN_PHONES, SMS_PROVIDER, CORS_ORIGINS, DEV_LOGIN, UPLOAD_DIR, FB_VERIFY_TOKEN, FB_PAGE_ACCESS_TOKEN
    ├── state.rs                # AppState { db, cfg, sms }
    ├── error.rs                # AppError → { "error": { code, message } } + HTTP status
    ├── models.rs               # Postgres enums ↔ Rust enums, User
    ├── util.rs                 # phone normalising, Accept-Language, pagination, money formatting
    ├── auth/
    │   ├── jwt.rs              # sign/verify, Claims { sub, role, iat, exp }
    │   ├── extractor.rs        # AuthUser + CustomerUser / WorkerUser / AdminUser extractors (403 on wrong role)
    │   └── otp.rs              # code generation, hashing, refresh tokens
    ├── domain/                 # pure business rules, no I/O, unit-tested
    │   ├── booking_state.rs    # allowed transitions per role (SRS §4)
    │   ├── pricing.rs          # validate final_amount, compute commission
    │   └── vacancy.rs          # vacancy post text: Bangla digits, ৳ grouping, floor names, captions, picture headline (UC-30)
    ├── services/               # DB + domain + notifications in one transaction
    │   ├── bookings.rs         # booking reads, transition, complete, assign, payment correction, ratings
    │   ├── notify.rs           # in-app notifications (user's language) + SMS
    │   ├── vacancy.rs          # daily vacancy post: 1-minute loop, frees units on move-out day, builds/renders/publishes posts, group share rows (§2f)
    │   └── audit.rs            # audit_log writer
    ├── integrations/
    │   ├── sms.rs              # `log` provider (development); real BD gateway (planned)
    │   ├── facebook.rs         # Meta Messenger Page webhook verification, inbound message parser & reply hook
    │   ├── fcm.rs              # (planned) push delivery
    │   └── storage.rs          # (planned) S3/object storage; photos are on a local volume for now
    └── routes/                 # Axum handlers, SQL via sqlx runtime queries
        ├── auth.rs  catalog.rs  bookings.rs  worker.rs  notifications.rs
        ├── messages.rs                 # message-based orders, Facebook Page webhook & live order chat
        ├── posts.rs                    # management Facebook Page post suggestions & direct publishing
        ├── rentals.rs                  # home rent: browse, detail, enquire, my listings (UC-13, UC-15)
        ├── uploads.rs                  # photo upload: sniff → decode → resize ≤1280 px → JPEG (EXIF gone) → UPLOAD_DIR
        └── admin/ { catalog.rs workers.rs bookings.rs support.rs rentals.rs reports.rs
                     properties.rs   # buildings, units, tenants, rent roll, day stays (UC-27–UC-29)
                     vacancy.rs }    # vacancy post settings, Facebook groups, post now, share checklist (UC-30)
```

Queries use `sqlx::query` / `query_as` at runtime (not the compile-time `query!` macros), so building does not need a live database.

### Running locally
```
cd backend
cp .env.example .env            # set API_PORT / WEB_PORT if 8080 / 3000 are busy
docker compose up -d --build    # app at http://localhost:$WEB_PORT (3000), API at :$API_PORT, DB at :5433
```
Log in as admin with a phone listed in `ADMIN_PHONES`, or turn on `DEV_LOGIN=true` in `.env` to get one-tap **Developer login** buttons (admin / demo worker / demo customer) on the login screen. The server refuses to start with `DEV_LOGIN=true` unless `SMS_PROVIDER=log`, so it cannot be left on with real SMS. With `SMS_PROVIDER=log` no SMS is sent. The login screen shows the code as "Test mode", and it is also printed in `docker compose logs api`.

## 2b. Web app (`web/`)

One React + TypeScript (Vite) single-page app for all three roles. The screens shown depend on the logged-in user's role.

```
web/
├── Dockerfile, nginx.conf      # build → nginx; /v1/* is proxied to the api container
├── vite.config.ts              # dev server (npm run dev, :5173) proxies /v1 to the API
├── scripts/ui-test.mjs         # Playwright run-through of all 3 roles with OTP login (needs `npm i playwright`)
├── scripts/ui-test-v2.mjs      # dev login, photos, new-job alert, home rent, reports (needs DEV_LOGIN=true + some services)
└── src/
    ├── api.ts                  # fetch wrapper: JWT, auto-refresh, Accept-Language
    ├── auth.tsx  i18n.tsx      # session + Bangla/English (t("English", "বাংলা"))
    ├── MapView.tsx             # Leaflet + OpenStreetMap (free, no API key)
    ├── ui.tsx  styles.css      # shared components, mobile-first styles
    └── pages/
        ├── Login.tsx  Common.tsx           # OTP + developer login, name setup, notifications, profile (with photo)
        ├── Customer.tsx                    # active-booking card, catalog, search, 3-step booking (previous addresses, photos), progress steps, live tracking, cancel, rate, book again, complain
        ├── Rent.tsx                        # homes for rent: filters, cards, detail + gallery, enquire → phone, my listings, post/edit form
        ├── Worker.tsx                      # availability, jobs, step 1/3→3/3 job screen, GPS sharing every 15 s, earnings
        └── admin/ Bookings.tsx Workers.tsx Catalog.tsx Support.tsx Rentals.tsx Reports.tsx (SVG chart, CSV)
    (App.tsx: bottom tab bar for customer/worker, unread badge polled every 20 s, worker new-job check every 15 s with sound + vibration + pop-up; photos.tsx: picker, gallery/lightbox, avatar)
```

- **Maps:** the web app uses Leaflet with OpenStreetMap tiles instead of the Google Maps SDK, so no API key or billing is needed. "Directions" opens Google Maps.
- **Location on phones:** browsers only allow GPS on `https://` or `localhost`. Workers using phones need the site served over HTTPS (production), or location sharing will not work.
- **Worker location** is sent only while the job page is open, not in the background, in the browser and in the Android app. A native foreground service in the Android app is planned to remove this limit.

## 2c. Android app (`android/`)

A full native Kotlin + Jetpack Compose (Material 3) application covering all three roles (Customer, Worker, Admin), leaving `web/` independent.

```
android/app/src/main/
├── res/font/                       # Bundled Hind Siliguri (Regular, Medium, SemiBold, Bold)
└── java/com/janata/servicepoint/
    ├── MainActivity.kt             # Edge-to-edge ComponentActivity + role-aware NavigationBar & NavHost
    ├── data/
    │   ├── ApiClient.kt            # OkHttp JWT client, auto-refresh, photo compression + upload, FileProvider CSV export
    │   ├── Models.kt               # Typed Kotlin models & JSON parsers for all REST endpoints
    │   ├── DeliveryStore.kt        # Local Food delivery catalog, cart, vouchers, favorites & persisted orders
    │   ├── RentStore.kt            # Monthly home & office rent marketplace, 0% platform fee bookings & lease tracking
    │   ├── ServiceWorkStore.kt     # Food-style Home Service works (AC Servicing, etc.), add-ins, prep checklist & job orders
    │   ├── ChatAndMessageStore.kt  # Message order text box (`POST/GET /message-orders`) & live rider/worker chat (`GET/POST /chat/...`)
    │   ├── SmartOrderParser.kt     # Bilingual (EN/BN) shop, dish, quantity, service & rent message parser for automatic ordering
    │   ├── AppEventHub.kt          # Cross-app reactive event bus: live banners, automatic rider/worker assignment, Orders & Chat badges
    │   ├── PostSuggestionStore.kt  # Management Facebook Page post suggestions, drafts & publishing
    │   └── AppSession.kt           # Reactive session, Bangla/English, Dark/Light mode, unread badge, worker new-job chime + vibration
    └── ui/
        ├── theme/                  # Minimal dark look (default) in Janata emerald: brand header block, near-black canvas; Barlow Condensed headlines + Instrument Sans body (English), Hind Siliguri (Bangla); Stitch tokens and photos
        ├── components/             # HeroMeshCard, BookingStepper, Shimmer, OsmMapCard, OrderChatBox, FloatingMessageOverlay, PhotoComponents + Lightbox
        ├── screens/                # auth/, common/, customer/, rent/, delivery/, worker/, admin/ (including interactive Canvas DailyChart)
        └── preview/AppPreviews.kt  # 11 Android Studio @Preview configurations (Light, Dark, Bangla, English, Works + Add-Ins, Food, Monthly Rent, all roles)
```

- **Server:** API calls go to the server address shown on the login screen pill. Emulators automatically default to `http://10.0.2.2:3000` (reaching the host PC's Docker stack with zero setup), while physical phones default to the build-time LAN IP (`BuildConfig.DEFAULT_API_BASE`). Users can switch presets or enter any custom URL on the login screen.
- **Maps:** `OsmMapCard` renders OpenStreetMap tiles on a native Compose `Canvas` with touch pan/zoom, tap-to-place pins, live pulsing worker radar, GPS lookup, and a stylized vector street-grid fallback for offline use and Android Studio `@Preview`s.
- **Native integrations:** Android Photo Picker (`PickVisualMedia`) with on-device JPEG downscaling (≤1400 px) before upload, fullscreen swipeable `HorizontalPager` lightbox, `ToneGenerator` + `Vibrator` + animated banner for newly assigned worker jobs, 15-second GPS location sharing during active jobs, `FileProvider` CSV report sharing, `tel:` dialer hand-off, and Google Maps directions.
- **Food delivery & Monthly Rent (Android):** `DeliveryStore` provides the restaurant catalog, cart with live floating bar, promo vouchers (`JANATA25`, `FREEDEL`), and Cash on Delivery checkout. `RentStore` provides monthly-bookable flats, offices, shops, houses, and rooms with **0% platform fee (`৳0`)**, owner rent-out posting, and lease tracking (`SharedPreferences` JSON). Backend endpoints can plug into the same UI later.
- **Build:** `powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 [-Server https://your-domain] [-NoDevLogin]` runs Gradle with Android Studio's `jbr`, SDK (compileSdk 36, targetSdk 35, minSdk 26) and Gradle 9 (AGP 9.2.1 + Compose compiler plugin) and writes `JanataServicePoint.apk` at the repo root. Gradle writes stay on D: under `android/.gradle-home` while reusing Android Studio's dependency cache read-only.

### Main crates
In use: `axum` 0.7 (`multipart`), `tokio`, `tower` 0.4, `tower-http` (cors, trace, fs, set-header), `image` 0.25 (jpeg, png, webp), `sqlx` 0.8 (`postgres`, `runtime-tokio`, `tls-rustls`, `uuid`, `chrono`, `rust_decimal`, `json`, `migrate`), `serde`, `serde_json`, `jsonwebtoken`, `sha2`, `hex`, `rand`, `rust_decimal`, `chrono`, `uuid`, `anyhow`, `tracing` + `tracing-subscriber`, `dotenvy`.

Planned: `reqwest` (FCM + SMS gateway), `aws-sdk-s3` or `rust-s3` (move photos to object storage), `utoipa` (OpenAPI), `tower_governor` (per-IP rate limits).

PostGIS columns: read and write them with `ST_MakePoint($lng,$lat)::geography` and `ST_Y(location::geometry) AS lat, ST_X(location::geometry) AS lng` in SQL rather than mapping geometry types in Rust.

### Request flow example: worker completes a job
1. `POST /worker/jobs/{id}/complete`. The `WorkerUser` extractor checks the JWT and the role.
2. The handler calls `services::bookings::complete(state, booking_id, actor, amount)`.
3. The service opens a transaction and runs `SELECT … FOR UPDATE` on the booking. Then:
   - The ownership check returns 404 unless the job is assigned to this worker.
   - `domain::booking_state` checks the transition `in_progress → completed`.
   - `domain::pricing` validates the amount and computes the commission from the category's rule, which is snapshotted onto the booking.
   - The booking is updated, a status-history row is inserted, the worker's `completed_jobs` counter is incremented, and the customer's in-app notification is inserted.
4. The transaction commits, then the SMS receipt is sent. An SMS failure is logged and does not undo the job. A job queue with retries and FCM push is planned.

## 2d. AI agent & unified inbox

```
Messenger / Page comments ──► POST /v1/webhooks/facebook (signature check, 200 at once)
App chat (/me/inbox), app message-orders ─┐                │
                                          ▼                ▼
                         services::inbox::record_inbound  (one conversation per contact)
                                          │  wait AI_DEBOUNCE_MS; only the newest message's task runs;
                                          ▼  one run per conversation at a time (agent_busy)
                         services::agent::respond ── skip if: AI off / practice mode / team handling / AI off for contact
                                          │
          Claude Messages API (integrations::claude, raw HTTP; Rust has no official SDK)
          model AI_MODEL (default claude-opus-5-5), effort AI_EFFORT (default low), adaptive thinking (default),
          fallbacks "default" + beta server-side-fallback-2026-07-01 (a refused turn is retried on a fallback model)
                                          │  manual tool loop, ≤ 8 calls per run, Claude's turn appended unchanged
                                          ▼
          12 strict tools ─► DB (bookings via services::bookings::create_booking/transition, contacts, tickets, KB)
                         └─► services::inbox::deliver ─► app (stored) or Messenger / comment private reply (Graph API)
```

- **Prompt layout (for caching):** `tools` (fixed order) → `system` = [core rules (constant), business data: catalog with service_ids, areas with area_ids, knowledge book, owner's instructions — marked `cache_control` 1 h] → `messages` = last 40 chat messages (customer = user, AI/team = assistant; newest 3 customer photos as base64 images; last block marked `cache_control`) → one `role: "system"` message with `<context>` (time, channel, customer file, bookings with worker/rider status and live distance, the worker's/rider's order-chat messages, tickets, notes) → top-level automatic `cache_control` for the tool-loop tail. The context is sent as a system-role message, so text inside customer messages cannot pose as operator instructions.
- **Cost:** each run is written to `ai_runs` with exact tokens; cost uses the model's price table (Opus 5.5: $4 / $20 per million input/output tokens, cache reads $0.20, cache writes 1.25× (5 min) / 2× (1 h)). Estimates on Opus 5.5 (not yet measured on real traffic — check **AI agent → Cost & stats** after the first days): a simple reply reads ~5–8 k cached tokens + ~1 k new + ~200–400 output tokens ≈ $0.01 ≈ ৳1–1.5; a turn that uses tools (cards, booking) makes 2–3 calls ≈ ৳3–4; the first request after an idle hour writes the cache once (≈ ৳6). Thinking tokens (effort `low`) come on top. Cheaper: set `AI_MODEL=claude-sonnet-5-5` (about half) or `claude-haiku-5-5` (about 1/20), at some cost in quality — measure on real chats before switching.
- **Messenger:** typing indicator before replies; text split at 1,900 characters; cards = generic template with an "এটি নিতে চাই" postback; choices = quick replies; our own sent mids are recognised in echoes; other echoes = a staff member typing in Business Suite (`.` toggles the AI). Without `FB_PAGE_ACCESS_TOKEN` everything is logged (dry run).
- **Background (every 30 s):** snoozed chats reopen and notify; expired takeovers return to the AI; due comment follow-ups post one reminder.
- **Tests:** `backend/scripts/e2e-inbox.mjs` runs a **mock Claude server** (no API cost) and checks every request the backend sends — headers, `fallbacks`, effort, the 1-hour system cache marker, strict tools, the context message, cached history, no forced `tool_choice` — plus 40 behaviour checks (practice mode, cards, buttons, booking + bill, photos, Messenger, duplicates, takeover, Business Suite echo, comments, hand-off + ticket, assist, notes, snooze, assign, AI off, knowledge, unanswered, usage). `web/scripts/ui-test-inbox.mjs` is the 12-step browser test of the chat screens.

## 2e. Content generator (ffmpeg, Pomelli-style)

The idea follows Google Labs' **Pomelli**: (1) learn the business's **brand DNA** once, (2) suggest **campaign ideas**, (3) produce **ready-made on-brand creatives** the owner edits and posts. Here, step 2 already exists (Post Suggestions, API §10), and ffmpeg does step 3 with no per-image AI cost.

| Pomelli step | Janata Service Point | Status |
|---|---|---|
| Brand DNA (colours, fonts, voice, images) | `backend/content/brand.env`: Stitch colours (forest `#082B0E`, emerald `#006B2C`, lime `#C8F30A`, mint `#C2EABE`), Hind Siliguri (Bangla) + Wix Madefor Display (English), Bangla/English name, default CTA ("অ্যাপ থেকে অর্ডার করুন"). Photos: service images, uploads and the bundled Stitch photos | ✅ file. Tagline and contact line empty until decided |
| Campaign ideas | Post Suggestions from live signals (today's orders, Page activity, deals, promo, occasions, notice) | ✅ built (API §10) |
| Creatives | `scripts/render-post.sh` → `square.jpg` 1080×1080 (photo, lime badge, forest text block, Bangla + English headline, lime CTA, brand name) and `reel.mp4` 1080×1920, 9–12 s (1–4 photos with Ken Burns zoom and cross-fades, headline fading in, slide-up end card with name + CTA; H.264/AAC, `+faststart`; optional music, otherwise a silent track) | ✅ prototype script, run by hand |
| Edit, schedule, publish | Generate from a suggestion/draft in **Post Ideas**, preview, save the files to `uploads`, publish photo or Reel to the Page; `facebook_posts.status` already has `scheduled` | ⏳ proposed, not built |

**Run it by hand** (Git Bash on Windows, or inside the `api` container):
```
bash backend/scripts/render-post.sh --photo a.jpg --photo b.jpg --badge "নতুন ডিল" --headline-bn "গরমে স্বস্তি! এসি সার্ভিসিং|সাথে ডিপ ফোম ক্লিনিং" --headline-en "AC servicing + deep foam wash" --out-dir out/      # "|" = new line
```
Options: `--cta-bn/--cta-en` (override the brand CTA), `--music file.mp3`, `--formats square,reel`. `FFMPEG` and `CONTENT_DIR` env vars override the binary and the brand folder. A 3-photo reel renders in ~10 s on a laptop.

- **ffmpeg requirements:** `libfreetype` + `libharfbuzz` (Bangla conjuncts are shaped only by ffmpeg ≥ 7 drawtext; Debian bookworm's 5.1 breaks them, hence the trixie runtime image) and `libx264`.
- **Developer machine (Windows):** the gyan.dev *essentials* build (ffmpeg 9.0.2, SHA-256 checked) in `D:\tools\ffmpeg\bin`, added to the user `PATH`. `winget install Gyan.FFmpeg` failed (broken manifest), so it was installed by hand.
- **Docker:** the API image installs `ffmpeg`, `python3-pil` and `libraqm0` and carries `/opt/janata/content` + `/opt/janata/scripts/render-post.sh` + `render-square.py` (`CONTENT_DIR` is set). The Dockerfile strips CR from the script and `brand.env`, and `.gitattributes` keeps `*.sh`, `*.py` and `content/*.env` in LF, because a Windows (CRLF) checkout breaks bash (`set: pipefail: invalid option name`).
- **Checked 2026-12-12:** in this image (Debian trixie, ffmpeg 7.1) drawtext still places Bangla vowel signs wrongly (নিচ comes out as নচি, টু-লেট as টু-লটে). The vacancy post picture is therefore drawn by `scripts/render-square.py` (Pillow + libraqm). `render-post.sh` has the same problem and needs the same fix before UC-26 is built.

**Open decisions before wiring it into the app** (also README "Default assumptions" item 7):
1. Brand tagline and contact line for the end card.
2. Music: none is bundled. Use only royalty-free tracks the owner supplies.
3. Captions/hooks written by Claude in the brand voice (small cost per post) or only the existing template captions.
4. Rendering: synchronous request vs a background job (a reel takes several seconds of CPU on the 2-vCPU VPS), and how long rendered videos are kept on the `uploads` volume.
5. Video publishing needs the Page Reels/video Graph API (`/{page-id}/video_reels`), which the current `publish_page_post` (`/feed`, `/photos`) does not cover.

## 2f. Property management & daily vacancy post (UC-27 to UC-30)

Admin-only. Tables in [02-database.md §9](02-database.md), endpoints in [03-api.md §12](03-api.md), web screens **Buildings** (`/buildings`, `/buildings/:id`), **Rent roll** (`/rent-roll`) and **Auto-post** (`/autopost`) in `web/src/pages/admin/Properties.tsx` and `AutoPost.tsx`.

**Daily loop** (`services::vacancy::daily_loop`, every 60 s):
1. `release_moved_out`: a unit marked `occupied` with `available_from` ≤ today and no current tenancy becomes `vacant` (the tenant's move-out day has come).
2. Claim today's run with one `UPDATE vacancy_post_settings SET last_run_on = today WHERE enabled AND post_time <= now AND last_run_on < today RETURNING …` (Asia/Dhaka), so a restart or a second API process never posts twice. Late servers post the same day when they come back.
3. `run`: vacant units → drafts (one per unit or per building, `post_mode`) → caption from `domain::vacancy` → picture by `python3 scripts/render-square.py` (render-post.sh's square look, Bangla shaped by Pillow + libraqm; photo = unit's first, else building's, else `content/default_rent.webp`; badge "টু-লেট"/"দৈনিক ভাড়া", headline "৪ তলায় ফ্ল্যাট খালি|৳১৫,০০০/মাস", CTA "কল করুন <phone>") saved to `UPLOAD_DIR` → `vacancy_posts` row → one `vacancy_post_shares` row per active group → `facebook::publish_page_post` (3 s apart; `dry_run` without a Page token) → admins notified.

If rendering fails the post uses the unit's photo (or goes without a picture); the Page gets the picture only when `PUBLIC_BASE_URL` is set (Facebook fetches it by URL). `RENDER_SQUARE` and `CONTENT_DIR` override the script and brand folder; the Docker image has both in `/opt/janata`, `cargo run` from `backend/` uses the repo copies.

**Connecting the Page ("Log in with Facebook", `routes/admin/facebook_connect.rs`):** `POST /admin/facebook/oauth/start` returns the Facebook login dialog URL with an HMAC-signed `state` (admin id + 15-minute expiry, keyed with `JWT_SECRET`); Facebook sends the browser to `/v1/facebook/oauth/callback`, which swaps the code for a user token, then a long-lived one (`grant_type=fb_exchange_token`), reads `/me/accounts` and stores the Page token (it does not expire) in `facebook_connection`. `facebook::page_for_posting` prefers that Page over `FB_PAGE_ID`/`FB_PAGE_ACCESS_TOKEN`. Meta app needed (free): Business type, use case **Manage everything on your Page** (permissions `pages_show_list`, `pages_manage_posts`, `pages_read_engagement`) with Facebook Login for Business, valid OAuth redirect URI `<PUBLIC_BASE_URL>/v1/facebook/oauth/callback`, App ID / App Secret in `FB_APP_ID` / `FB_APP_SECRET`. In Development mode it works for people with a role on the app (the owner), which is enough for posting on your own Page.

**Why groups are not automatic:** Meta deprecated the Facebook Groups API in Graph API v19 (January 2024) and removed it from all versions on 22 April 2024, including `publish_to_groups`. No app, scheduler or official API can post into a group any more. Options weighed (2026-12-12): (1) Page automatic + groups by one-tap share — **chosen**; (2) a headless-browser bot logged in to a personal account — fully automatic but against Facebook's terms, risks checkpoints/bans and breaks when Facebook changes its pages; (3) Page only. The web Share button copies the caption and opens the phone's share sheet with the picture (`navigator.share({ files })`; Facebook drops pre-filled text, hence the copy), or opens the group link on a computer.

## 3. Security
- TLS everywhere. HSTS on Nginx.
- Facebook webhooks are accepted only with a valid `X-Hub-Signature-256` (HMAC-SHA256 with `FB_APP_SECRET`); without the secret (development) they are accepted with a warning — always set it in production. The page token and the Anthropic API key live only in `.env`.
- The AI agent can only act through its tools, which re-check the rules (booking ownership, status transitions, price validation); it cannot cancel after the worker is on the way, and it hands complaints, refunds and disputes to the team. Practice mode is on by default so nothing reaches real customers before the owner has tested it.
- JWT access tokens last 15 minutes and are signed HS256 with a 32-byte or longer secret. Refresh tokens are random 256-bit values stored hashed and rotated on every use.
- OTPs are 6 digits, stored as SHA-256(code + pepper), expire after 5 minutes and allow 5 attempts. Requests are limited to 3 per phone per 15 minutes (per-IP limits are planned).
- Authorization lives in extractors plus repo queries that always filter by owner (`WHERE customer_id = $me`).
- Uploads: login required; images only (content sniffing: JPEG/PNG/WebP), 5 MB maximum (axum body limit, nginx `client_max_body_size 6m`), decoded with size limits, resized to ≤1280 px and re-encoded as JPEG, which removes EXIF and GPS. Stored on the `uploads` Docker volume (`UPLOAD_DIR`) under random UUID names and served without login at `/v1/files/`, so anyone with the exact link can open a photo. NID photos are protected only by that unguessable name; move them behind admin-only access before going live.
- Admin panel: same OTP login with role `admin`, CORS locked to the panel's domain, and every admin action written to the audit log.
- Secrets come from environment variables and are never committed. Commit `.env.example` only.

## 4. Live tracking design (version 1)
- While a job is `on_the_way` or `in_progress`, the worker app runs a foreground service that sends `POST /worker/location` every 15 seconds.
- The API upserts `worker_locations` and appends to `location_pings`.
- The customer app polls `GET /bookings/{id}/tracking` every 10 seconds while the map screen is open.
- Later upgrade: a WebSocket at `/ws/bookings/{id}` using Postgres `LISTEN/NOTIFY` to push updates.

## 5. Deployment

```
VPS (Ubuntu 24.04)
└── docker compose
    ├── nginx      (80/443, TLS, serves the admin SPA build, proxies /v1 to the API)
    ├── api        (Rust release binary on debian:trixie-slim + ffmpeg for the content generator)
    ├── postgres   (postgis/postgis:16-3.4, volume, not exposed publicly)
    └── backup     (nightly pg_dump → object storage, 14-day retention)
```
- **CI (GitHub Actions):**
  1. `cargo fmt --check`, `cargo clippy -D warnings`, and `cargo test` against a Postgres service container.
  2. Build the Docker image and push it to a registry.
  3. SSH to the server, then run `docker compose pull && docker compose up -d`. Migrations run automatically on startup with `sqlx::migrate!()`.
- **Environments:** `dev` (local docker compose with a mock SMS sender that logs OTPs), `staging`, `prod`.
- **Monitoring:** JSON logs from `tracing`, a `/healthz` endpoint, an uptime monitor, and an alert when the SMS gateway balance runs low.

### Hetzner (recommended host)
The agent is part of the API, so it is deployed with the rest of the stack; the AI itself runs at Anthropic (no GPU needed).
1. Create a Hetzner Cloud server: **CPX21** (3 vCPU, 4 GB) or larger, Ubuntu 24.04, location Singapore or a nearby region; add the firewall rule for ports 22, 80, 443 only.
2. Install Docker (`curl -fsSL https://get.docker.com | sh`), copy the project, then `cd backend && cp .env.example .env` and set: strong `JWT_SECRET` / `OTP_PEPPER`, `ADMIN_PHONES`, a real `SMS_PROVIDER`, `DEV_LOGIN=false`, `CORS_ORIGINS`, `PUBLIC_BASE_URL=https://your-domain`, `ANTHROPIC_API_KEY`, `FB_PAGE_ACCESS_TOKEN`, `FB_APP_SECRET`, `FB_VERIFY_TOKEN`, `FB_PAGE_ID`.
3. Point your domain's A record to the server, put Caddy or Nginx + Let's Encrypt in front of port 3000 (web) — the web container already proxies `/v1` to the API — then `docker compose up -d --build`.
4. **Meta app (use-case setup):** at developers.facebook.com create an app, type Business, linked to your Business Portfolio, and choose exactly two use cases (no Marketing/Ads, Facebook Login, Instagram or WhatsApp ones are needed):
   - **Engage with customers on Messenger from Meta** → permissions `pages_messaging`, `pages_manage_metadata`, `pages_show_list`. In its **Messenger API settings**: connect your Page, **Generate** the Page access token (→ `FB_PAGE_ACCESS_TOKEN`), and set the webhook callback `https://your-domain/v1/webhooks/facebook` with verify token = `FB_VERIFY_TOKEN`; webhook fields `messages`, `messaging_postbacks`, `message_echoes`.
   - **Manage everything on your Page** → permissions `pages_read_engagement`, `pages_read_user_content`, `pages_manage_engagement` (reply to comments), `pages_manage_posts` (Post suggestions); add the Page webhook field `feed` (comments).
   - Add the permissions first, then generate the Page token, so the token carries them. Copy App ID and App Secret (App settings → Basic) into `FB_APP_ID` / `FB_APP_SECRET`, and the Page's numeric id into `FB_PAGE_ID`.
   - Restart the API, open **AI agent → Facebook**: it shows each permission ✅/❌, the token type and expiry, the webhook fields and any problem; press **Connect Page** to subscribe the Page (`POST /{page}/subscribed_apps`).
   - While the app is in **Development** mode only people with a role on the app (admins, developers, testers) get replies. To go live: complete **Business verification**, request **Advanced access** for the permissions in App Review (with a screen recording of the inbox), then switch the app to **Live**.
   - Meta limits: Messenger replies only within **24 h** of the customer's last message (later sends fail and show an error on the message); one private reply per comment, within **7 days**.
5. Open **AI agent → Test chat**, try real questions, add instructions and knowledge, then switch **Practice mode** off.
6. Back up the `pgdata` and `uploads` volumes nightly (e.g. `pg_dump` to a Hetzner Storage Box).

### Self-hosted Docker deployment template (`deploy/hetzner/`)
Reference scripts for running the Docker stack (`db`, `api`, `web`) behind Caddy on a Linux VPS:
- `deploy/hetzner/janata-deploy.sh` + `docker-compose.prod.yml`: Docker stack `janata` in `/srv/janata` (`web` on `127.0.0.1:3100`), secrets created once in `/etc/janata/janata.env` and `db.env` (random `JWT_SECRET`, `OTP_PEPPER`, DB password; `PUBLIC_BASE_URL`, `CORS_ORIGINS`), and `/etc/caddy/sites/janata.caddy` for HTTPS with Caddy basic auth in front of everything except `/v1/files/*`, `/v1/webhooks/*`, and `/v1/facebook/oauth/callback`.

Google Colab is not suitable for running it: notebooks stop after idle time or ~12 hours, have no fixed public address for the Facebook webhook, and lose the database when they stop.

## 6. Testing strategy
| Level | What |
|-------|------|
| Unit | `domain::*`: every state transition × role, pricing rules, commission maths, vacancy post text (Bangla digits, ৳ grouping, floors, captions, picture headline; also runs without cargo: `rustc --edition 2021 --test src/domain/vacancy.rs`), quick-setup labels, Facebook group link cleaning. Also phone normalising, OTP, OAuth state HMAC signing/verification (`oauth_state`), Facebook webhook parsing and message splitting, Claude usage/cost maths, agent tool schemas (all strict) and time parsing. **Done: 33 tests (`cargo test`)** |
| AI agent | `backend/scripts/e2e-inbox.mjs` with a mock Claude server: **42 checks pass**, repeatable. Run the API with `ANTHROPIC_API_KEY=test-key`, `ANTHROPIC_BASE_URL=http://host.docker.internal:9999`, `AI_DEBOUNCE_MS=600`, `DEV_LOGIN=true`, then `node backend/scripts/e2e-inbox.mjs http://localhost:<API_PORT>` |
| Integration | End-to-end API run against the Docker stack: book → assign → track → complete → review → settlement → complaint, then photo upload, home rent (post → review → browse → enquire → edit → reject → rented), reports, CSV and the unread count, plus refusal cases. **Done: 67 checks pass.** Run with `node backend/scripts/e2e.mjs http://localhost:3000 backend` while the stack is running. Planned: move it into `sqlx::test`, with a fresh database per test, so CI can run it |
| Buildings & vacancy post | `backend/scripts/e2e-property.mjs` (needs `DEV_LOGIN=true`): building, quick setup, day room, tenant, part/full rent, rent roll, stays and overlap, groups, preview per flat / per building, post now (picture + share checklist), move-out, delete rules; archives its own test building. **41 checks pass** (2026-12-14, Docker Desktop on Windows), including the Facebook connection status and refusal without an app. Run `node backend/scripts/e2e-property.mjs http://localhost:<API_PORT>` |
| Authorization | For each endpoint: wrong role gets 403, and another user's resource gets 404 |
| Browser UI | Playwright: `web/scripts/ui-test.mjs` (15-step OTP flow) and `web/scripts/ui-test-v2.mjs` (13 steps: dev login for all roles, bottom tab bar, booking with photo and previous address, new-job pop-up, alert badge, home rent post → approve → browse, reports chart). **Both pass with no console errors**, also with no internet: the web font loads in the background, so the app never waits for it |
| Android | Planned: run the APK on an emulator or phone (photo picker, GPS prompt, dialer hand-off) |
| Manual UAT | Run the acceptance criteria in SRS §8 on real phones in Bangla |

## 7. Suggested build order (milestones)
Status as of 2026-12-03: ✅ backend done · ⏳ not started

1. **M1 Foundation:** repository, Docker, migrations, OTP auth, `/me`, admin login. ✅ backend (real SMS gateway ⏳)
2. **M2 Catalog:** areas, categories and services CRUD; public catalog; Android browsing. ✅ backend · Android ⏳
3. **M3 Bookings core:** create, admin assign, worker status updates, complete and cash, notifications. ✅ backend (in-app notifications; FCM push ⏳)
4. **M4 Tracking + reviews + complaints.** ✅ backend
5. **M5 Home rent:** listings, approval, enquiries. ✅ backend + app
6. **M6 Money + reports:** settlements, balances, dashboard, CSV. ✅ backend + app (photos ✅ too)
7. **M7 Hardening:** rate limits, backups, Bangla text review, user acceptance testing, Play Store release.
