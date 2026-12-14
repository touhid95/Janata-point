# Janata Service Point — Documentation

A local service app for one town. Customers book home services or browse rental homes. The admin assigns local workers to each job.

| # | Document | For |
|---|----------|-----|
| 1 | [01-SRS.md](01-SRS.md): requirements and use cases | Everyone |
| 2 | [02-database.md](02-database.md): ER diagram and tables | Backend developers |
| 3 | [backend/migrations/](../backend/migrations/): PostgreSQL + PostGIS schema (runs automatically) | Backend developers |
| 4 | [03-api.md](03-api.md): REST API spec | Backend, Android and admin-panel developers |
| 5 | [04-architecture.md](04-architecture.md): system design, Rust project layout, deployment | Developers / DevOps |
| 6 | [05-user-guides.md](05-user-guides.md): how to use the app (customer, worker, admin) | End users, support staff |
| 7 | [CHANGELOG.md](CHANGELOG.md): dated log of every documentation change | Everyone |

## Build status (2026-12-12)

| Part | Status |
|------|--------|
| Rust API: login, catalog, bookings, worker jobs, live tracking, reviews, complaints, settlements, admin | ✅ Built and tested (13 unit tests, 41 end-to-end checks) |
| Web app (`web/`): customer, worker and admin screens in one mobile-friendly site, Bangla/English | ✅ Built. Tested in a real browser across all 3 roles (15-step flow) |
| Home rent, photo uploads, admin reports (chart + CSV), unread alert badge, worker new-job alert, booking shortcuts (previous addresses, book again, progress steps) | ✅ Built. 67 API checks and a 13-step browser test pass |
| **AI chat agent + unified inbox** (app chat, Messenger, Page comments; Claude Opus 5.5; bookings, cards, buttons, photos, takeover with ".", hand-off + tickets, team AI helper, knowledge book, cost per reply) — backend + web screens | ✅ Built. 18 unit tests, 42 agent checks with a mock Claude, 12-step browser test. **Not yet run against the real Claude API or a real Facebook Page** (needs `ANTHROPIC_API_KEY`, Page token). Android screens for the inbox/chat ⏳ |
| **Buildings & daily to-let post** (UC-27–UC-30): buildings → floors → flats/rooms grid (vacant/rented/repair), tenants, month-by-month rent paid/unpaid, rooms rented per day, rent roll; every morning vacant flats posted to the Facebook Page with a generated picture, and a one-tap share checklist for Facebook groups — backend + web admin screens | ✅ Built and tested on Docker Desktop (Windows): 33 unit tests (incl. `oauth_state`), 41 end-to-end checks (`backend/scripts/e2e-property.mjs`), web typecheck + build. Post pictures render with correct Bangla (`render-square.py`). Facebook Page connection via **Log in with Facebook** (Auto-post page) implemented; **not yet connected to a live Meta app / production host**. Android admin screens ⏳ |
| FCM push to phones, real SMS gateway | ⏳ Next |
| **Content generator** (Pomelli-style): brand DNA file + ffmpeg script that renders an on-brand square post image and a ~10 s vertical video with Bangla text ([04-architecture.md §2e](04-architecture.md)) | ✅ Script works by hand (ffmpeg on the dev PC and in the API image). In-app flow (UC-26) ⏳ waits on the open decisions below |
| Android app (`android/`): native Kotlin + Jetpack Compose (Material 3) app for all 3 roles + Food-style Home Service Works (with Add-Ins & Technician Preparation Checklist) + Food delivery + Monthly Home & Office Renting (0% platform fee). Light & Dark themes, bundled Hind Siliguri Bangla/English typography, interactive OpenStreetMap canvas, native photo picker + lightbox, live worker & rider radar tracking, interactive Canvas reports chart + native CSV share, and Android Studio `@Preview` gallery | ✅ `JanataServicePoint.apk` built (debug-signed test build with 1-tap Developer login and automatic `10.0.2.2` emulator detection). Rebuild with `android\build-apk.ps1` |
| Developer login: one tap as admin / worker / customer (`DEV_LOGIN=true`, development only) | ✅ |

**Start everything:** `cd backend` → `docker compose up -d --build` → open **http://localhost:3000**. Details are in "Running locally" in [04-architecture.md](04-architecture.md).

## Decisions summary

| Topic | Decision |
|-------|----------|
| Roles | Customer, Worker, Admin (three logins) |
| Login | Phone number + SMS OTP, JWT sessions |
| Services at launch | Home repair, cleaning and domestic help, help with government paperwork, monthly home & office rent listings (0% platform fee), plus local Food delivery in the Android app |
| Assignment | Customer books in the app, and the admin assigns a worker by hand |
| Payment | Cash only, marked paid in the app |
| Revenue | Commission per job, tracked as a balance each worker owes |
| Location | One town, GPS pins, live worker location during a job |
| Property management (2026-12-12) | Only the admin manages buildings (no landlord login). Units can be rented monthly, per day, or both. Vacant units are posted daily to the Facebook Page automatically; Facebook groups get a ready post with one-tap sharing, because Meta removed the Groups API in April 2024. Several vacant units make one post each or one per building (a setting). The Page is connected from the app ("Log in with Facebook"), not by pasting tokens |
| Apps | Web app (`web/`) for browsers, plus a full native Kotlin + Jetpack Compose Material 3 Android app (`android/`). All three roles (customer, worker, admin) work in both |
| Backend | Rust: Axum, SQLx, PostgreSQL 16 + PostGIS, Tokio |
| Languages | Bangla (default) and English |
| Notifications | Push (FCM) at every status change, plus SMS for OTP codes and key events |
| Version 1 extras | Ratings and reviews, reports dashboard, complaints |
| Design source of truth | Android app: minimal dark style from the owner's reference screenshots (solid brand header block with rounded bottom and centred wordmark, near-black body, condensed bold headlines, outlined rectangle tabs, two-column photo grid with "Save X%" ribbons, raised round centre tab, pill buttons) in Janata's emerald brand colour. Stitch project `235160797687054256` still holds the brand colours and photos. The Android app is the source of truth for features, labels, prices and flows |

## Default assumptions (change any of these)

These were open questions. I used the defaults below, and every document follows them.

1. **Country:** Bangladesh (BDT ৳, NID numbers, Bangladeshi SMS gateway).
2. **Worker verification:** no approval workflow. The admin enters each worker's NID number and photo at registration, and only the admin can create a worker.
3. **Pricing:** each service has a price type: `fixed`, `range` (min–max) or `inspection` (visit charge, final price after inspection). The worker enters the final amount when completing the job.
4. **Commission:** set per service category, as a percentage or a flat fee (default 10%). Workers pay the commission they owe to the admin in cash or by bKash, and the admin records each payment as a settlement.
5. **Rent listings:** free to post. Approved listings are public, and the owner's phone number is shown only to logged-in users after they send an enquiry.
6. **Cancellation:** a customer can cancel until the status reaches `on_the_way`. The admin can cancel at any time before `completed`. A worker cannot cancel and must ask the admin.
7. **Content generator open decisions (UC-26):** brand tagline and contact line, background music source, AI-written captions or templates only, background vs on-request rendering and how long videos are kept, Facebook Reels publishing. Until decided, the end card shows only the name and the call to action, and videos have a silent track.
8. **Live tracking:** the worker app sends its GPS location every 15 seconds while a job is `on_the_way` or `in_progress`. The customer app checks for updates every 10 seconds (WebSockets can come later).
9. **Daily to-let post:** off until the admin switches it on; default time 09:00 Bangladesh time; one post per unit by default; a unit used by a day guest today is not posted; a unit's move-out day is the first day the tenant no longer lives there (it becomes vacant that day). Admins get an in-app notification when the posts are ready.
