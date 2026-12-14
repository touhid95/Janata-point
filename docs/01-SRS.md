# Software Requirements Specification (SRS)
**Product:** Janata Service Point  **Version:** 1.0 draft  **Date:** 2026-12-12

---

## 1. Introduction

### 1.1 Purpose
This document defines what version 1 of Janata Service Point must do. It is the reference for design, development, testing and acceptance.

### 1.2 Product scope
Janata Service Point connects people in one town with trusted local workers and rental homes:

- **Service catalog (the "local guide"):** every service has a bilingual description, price, what is included and how to book.
- **Service booking:** customers request a service, the admin assigns a registered worker, and the customer tracks the job live and pays cash.
- **Home rent:** any customer can post a house or flat for rent. The admin approves it, and others browse and send enquiries.
- **Operations:** the admin manages workers, jobs, commissions, complaints and reports.
- **Property management:** the admin keeps their buildings floor by floor: which flat or room is rented or vacant, who lives there, whether this month's rent is paid, and rooms rented per day. Every morning the vacant ones are posted to the Facebook Page automatically, and the same posts are made ready for one-tap sharing in Facebook groups.

### 1.3 Definitions
| Term | Meaning |
|------|---------|
| Admin | The business owner (or trusted staff) who uses the web admin panel |
| Customer | Any registered app user who books services or posts or enquires about rentals |
| Worker | A service provider registered by the admin, who uses the app in worker mode |
| Booking / Job | One service request from a customer |
| Listing | A house or flat advertised for rent |
| Commission | The business's share of a completed job's amount |
| Settlement | A payment a worker makes to the admin against the commission they owe |
| OTP | One-time password sent by SMS for login |
| Building | A property the admin manages (`properties`), with a number of floors |
| Unit | One flat, room, shop or office on a floor of a building (`property_units`). Status `vacant`, `occupied` or `maintenance` |
| Tenancy | A monthly tenant living in a unit, from a move-in day to a move-out day |
| Day stay | A guest renting a unit for some days (`daily_stays`) |
| Vacancy post | The daily Facebook post about vacant units (UC-30) |

### 1.4 Out of scope (version 1)
Online payments, automatic worker assignment, iOS app, multiple cities, worker self-registration, in-app chat, staff accounts with limited permissions.

---

## 2. Overall description

### 2.1 User classes
| Role | Interface | Main goals |
|------|-----------|------------|
| Customer | Android app | Find a service, book it, track the worker, rate them, rent or list a home |
| Worker | Android app (worker mode) | Receive jobs, navigate to the customer, update status, record the amount, see earnings |
| Admin | Web admin panel | Register workers, run the catalog, assign jobs, approve listings, settle commissions, handle complaints, view reports, manage their own buildings, tenants and rent, and run the daily vacancy post |

A phone number belongs to exactly one account and one role. A worker who also wants to book services needs a second number. (A future version may allow multiple roles per number.)

### 2.2 Operating environment
- Android 8.0 (API 26) or later. Location services and internet are required.
- Admin panel: the latest Chrome, Edge or Firefox on desktop.
- Backend: Linux server running Rust services, PostgreSQL 16 + PostGIS 3.

### 2.3 Constraints
- Rust backend (Axum + SQLx).
- Bangla is the default language, and all user-facing text must exist in Bangla and English.
- Must work on low-end phones and 3G connections (small payloads, compressed images).
- Phone-number login only. No passwords for customers or workers.

### 2.4 Assumptions
See "Default assumptions" in [README.md](README.md).

---

## 3. Use cases

### 3.1 Actors and use case list

| ID | Use case | Actor |
|----|----------|-------|
| UC-01 | Log in with phone + OTP | All |
| UC-02 | Browse service catalog | Customer (also guests) |
| UC-03 | Book a service | Customer |
| UC-04 | Assign a worker to a booking | Admin |
| UC-05 | Update job status and share location | Worker |
| UC-06 | Track worker live | Customer |
| UC-07 | Complete job and record cash payment | Worker / Admin |
| UC-08 | Cancel a booking | Customer / Admin |
| UC-09 | Rate and review a worker | Customer |
| UC-10 | Raise and resolve a complaint | Customer / Admin |
| UC-11 | Register and manage a worker | Admin |
| UC-12 | Manage services, categories and areas | Admin |
| UC-13 | Post a rent listing | Customer |
| UC-14 | Approve or reject a rent listing | Admin |
| UC-15 | Browse listings and send an enquiry | Customer |
| UC-16 | Record a commission settlement | Admin |
| UC-17 | View reports dashboard | Admin |
| UC-18 | View earnings and dues | Worker |
| UC-19 | Manage profile and language | Customer / Worker |
| UC-20 | Unified inbox (app chat, Messenger, Page comments) | Admin / team |
| UC-21 | AI agent answers, shows services, takes and changes bookings | AI agent (for Customer) |
| UC-22 | Facebook Page comments: public reply + private inbox message + reminder | AI agent |
| UC-23 | Team takeover, hand-off to the team, support tickets | Admin / team, AI agent |
| UC-24 | AI helper for the team (summary, suggested reply, questions) | Admin / team |
| UC-25 | Train and control the agent (practice mode, instructions, knowledge book, unanswered questions, cost) | Admin |
| UC-26 | Generate on-brand post images and short videos from a post idea (*proposed*) | Admin |
| UC-27 | Manage buildings, floors and units | Admin |
| UC-28 | Tenants and the monthly rent roll | Admin |
| UC-29 | Rooms rented per day (day stays) | Admin |
| UC-30 | Daily vacancy post: Facebook Page automatically, groups by one-tap share | Admin (system at the set time) |

### 3.2 Use case details

#### UC-01 Log in with phone + OTP
- **Precondition:** the app is installed. For workers, the admin has already created their account.
- **Main flow:**
  1. The user enters a phone number (+8801XXXXXXXXX).
  2. The system sends a 6-digit OTP by SMS (valid for 5 minutes).
  3. The user enters the OTP, and the system returns access and refresh tokens.
  4. A first-time customer is asked for their name and preferred language.
- **Alternatives:**
  - Wrong OTP: an error is shown. After 5 wrong attempts the code is invalidated.
  - More than 3 OTP requests per phone in 15 minutes: the user is rate-limited.
  - The phone belongs to a blocked user: login is refused.
  - A worker logging in to an unregistered phone: a customer account is created instead (the worker role is only assigned by the admin).
- **Admin login:** the same OTP flow on the web panel, accepted only for phones with the `admin` role.

#### UC-02 Browse service catalog
- Guests can browse. Booking requires login.
- Categories are shown with icons, and each service shows its name, description, what is included, price (fixed / "৳X–৳Y" / "Visit charge ৳X, final after inspection"), average rating and a **Book** button.
- Search by name works in both Bangla and English.

#### UC-03 Book a service
1. The customer picks a service and taps **Book**.
2. They choose an area and drop a map pin (pre-filled from GPS), type the address details, choose a preferred date and time slot (or "as soon as possible"), and add an optional note and up to 3 photos.
3. The system creates the booking with status `requested`, generates a code (e.g. `JSP-24017`), notifies the admin (push + panel badge) and confirms to the customer.
- **Business rules:** the location must be inside the service town boundary. A customer may have at most 5 open bookings.
- **Shortcuts:** the form offers the customer's previous addresses (one tap fills area, address and pin). **Book again** on a completed or cancelled booking opens the form with that booking's address filled in. Open bookings appear as a progress card at the top of the home screen.

#### UC-04 Assign a worker
1. The admin opens the list of new bookings.
2. The system suggests workers who have the service skill, are marked available and are active, sorted by distance from the booking location and then by rating, with each worker's current open jobs shown.
3. The admin picks a worker. The status changes to `assigned` and the worker gets a push + SMS, while the customer gets a push with the worker's name, photo and phone number.
- **Alternative:** the admin can reassign before `in_progress`, which notifies the old worker, the new worker and the customer.

#### UC-05 Update job status and share location
- The worker can only move a job forward: `assigned → on_the_way → in_progress → completed`.
- From `on_the_way` until `completed`, the app sends GPS every 15 seconds.
- Every status change is written to the status history and pushed to the customer.
- While the worker app is open it checks for new jobs every 15 seconds. A newly assigned job plays an alert sound, vibrates and shows a pop-up that opens the job. The job screen shows the next step as "1/3, 2/3, 3/3".

#### UC-06 Track worker live
- While the job is `on_the_way` or `in_progress`, the customer sees the worker's pin on a map and the time it was last updated. They can also call the worker.

#### UC-07 Complete job and record cash
1. The worker taps **Complete** and enters the final amount. For a `fixed` price it is pre-filled. For a `range` price it must fall within the range unless the admin overrides it. For `inspection` it can be any amount at or above the visit charge.
2. The system calculates the commission from the category rule and marks the payment `paid` (cash collected).
3. The customer gets a receipt notification and a prompt to rate the worker.
- The admin can correct the amount or payment status later, and every change is logged.

#### UC-08 Cancel a booking
- The customer can cancel while the status is `requested` or `assigned`, and must give a reason.
- The admin can cancel at any status before `completed`.
- Everyone involved is notified.

#### UC-09 Rate and review
- Available once the job is `completed`, one review per booking, editable within 7 days.
- 1–5 stars and an optional comment. The worker's average rating is updated.
- The admin can hide abusive reviews.

#### UC-10 Complaints
1. The customer opens a booking, taps **Report a problem**, and picks a type (late, poor work, overcharge, behaviour, other) with a description and optional photos.
2. The admin sees the complaint, changes its status `open → in_progress → resolved / rejected` and writes a resolution note. The customer is notified.

#### UC-11 Register and manage a worker
- The admin enters name, phone, photo, NID number, address, home area, skills (services) and notes.
- The system creates a user with role `worker`, and the worker can then log in with OTP.
- The admin can deactivate a worker (no new assignments; login blocked if needed) or edit skills.
- The worker can switch **Available / Not available** in the app.

#### UC-12 Manage catalog and areas
- CRUD for categories (with commission rule), services (bilingual text, price type, prices, included items, image, active flag) and areas (bilingual name + optional boundary).

#### UC-13 Post a rent listing
- Fields: title, type (flat, house, room, sublet, shop/office), bedrooms, bathrooms, size (sq ft, optional), monthly rent, advance, available-from date, area, map pin, address, description, up to 10 photos, and who it is for (family, bachelor, any).
- The listing starts as `pending`. The customer can edit it while pending, and editing an approved listing sends it back to `pending`.
- The owner can mark it `rented` or delete it at any time.

#### UC-14 Approve or reject listing
- The admin reviews listings in the pending queue and approves them (they become public) or rejects them with a reason. The owner is notified either way.

#### UC-15 Browse listings and enquire
- Filters: area, type, rent range, bedrooms, "for" (family, bachelor), and distance from me.
- **Enquire:** an optional message. The enquiry is saved, the owner is notified, and the enquirer is then shown the owner's phone number.
- The owner sees all enquiries on their listing.

#### UC-16 Commission settlement
- The admin sees each worker's balance: commission earned on completed jobs minus settlements recorded.
- The admin records a settlement (amount, method cash/bKash/Nagad, reference). Settlements cannot be edited; a mistake is reversed with a negative entry.

#### UC-17 Reports dashboard
For a date range:
- bookings by status
- completed jobs and gross amount
- commission earned
- total outstanding worker dues
- top services
- top workers (jobs, rating)
- cancellations with reasons
- open complaints
- listings pending and approved
- new customers

Each report can be exported to CSV. The page also has a day-by-day chart (completed job value and new bookings), quick ranges (today, 7 days, 30 days, this month) and the average rating.

#### UC-18 Worker earnings
- The worker sees their jobs per day and month, the total collected, the commission deducted, what they currently owe and their settlement history.

#### UC-19 Profile and language
- Edit name, photo and language (Bangla or English). Saved addresses are optional. Deleting an account is a request to the admin.

---

#### UC-20 Unified inbox
- Every message from the app chat, Facebook Messenger and comments on the Page's posts lands in one inbox. There is **one conversation per customer**, so the team and the agent always see the whole history across channels.
- Each chat shows the customer's file beside it: name, phone, how to address them (Sir/Ma'am), team notes, their bookings with status and assigned worker, and their tickets.
- Search by name, phone, booking code or any word said in the chat. Filters: all open, needs you, mine, AI handling, team handling; open / snoozed / done.
- **Done** removes a chat from the list; it comes back when the customer writes again. **Snooze** (1 h, 4 h, tomorrow) brings it back at that time with a reminder. **Assign** gives the chat to a team member, who is notified. Internal notes are never shown to the customer.
- Order requests typed in the app's message box (`/message-orders`) also arrive in the customer's chat, so the agent can confirm the details and book.

#### UC-21 AI agent
- When a customer writes, the agent waits a few seconds (so several quick messages get one answer), shows "seen" and "typing" on Messenger, and answers like a polite Bangladeshi salesperson: in the customer's language (Bangla, English or Banglish), returning the salam, using Sir/Ma'am only when known, short plain-text messages.
- It knows: the catalog (services, prices, what is included), the areas served, the knowledge book and the owner's instructions; and for this customer: their bookings, the assigned worker/rider (name, phone while the job is active, live distance), the worker's or rider's own order-chat messages, open tickets and team notes.
- It can: send service **cards** with an "I want this" button; send **tap-to-answer** buttons; recognise what a customer's **photo** shows and offer the matching service; take a **booking** after the customer confirms a summary (the bill is sent in the chat); **change** address/time/note or **cancel** before the team confirms; answer "where is my worker?"; search **rent listings**; save the customer's name/phone/salutation; leave notes for the team.
- It never invents prices, discounts or policies: unknown questions are logged for the owner (UC-25) and the customer is told the team will confirm.
- Booking from chat: the map pin is the area's centre (the chat has no GPS); the booking note says it came from the AI and where.

#### UC-22 Facebook comments
- On a new comment the agent posts one short public reply (may mention the price/range, never personal details) and sends the details privately to the commenter's Messenger inbox (private reply). The comment and the later Messenger chat are joined into one customer.
- If the commenter does not answer in the inbox within the set time (default 120 min), one reminder is posted under the comment.

#### UC-23 Team control, hand-off and tickets
- **Take over:** a team member presses "Take over", replies from the inbox, or types a single dot `.` (also works from Meta Business Suite / Messenger). The agent stays silent; a second `.` or "Give back to AI" hands it back; if forgotten, the AI returns after the set time (default 30 min). Replies typed in Business Suite are recorded in the inbox.
- **Hand-off:** the agent hands the chat to the team (and pauses) for complaints, refunds, returns, exchanges, payment disputes, angry/abusive customers, changes after the team confirmed, spam, or when the customer asks for a human. It writes the reason and opens a **support ticket** (TKT-xxxx: category, summary, status open → in progress → resolved, assignee) for complaints, refunds, returns, exchanges and disputes. The team is notified.
- **AI off per person:** for spammers, switch the AI off for that contact; their messages then cost nothing.

#### UC-24 AI helper for the team
- In any chat: **Summary** (8 short lines), **Suggest a reply** (one click to send), or ask any question about the conversation.

#### UC-25 Train and control the agent
- **Practice mode** (on by default): the agent answers only the owner's **test chat**; real customers' chats are flagged for the team. Turn it off to go live. The agent can also be switched off completely.
- **Instructions:** the owner writes rules in plain language (timings, offers, what to say/never say).
- **Knowledge book:** a table of question/answer rows the agent trusts. Each row has a **category** (e.g. Timings, Prices, Policies), the **question**, the **answer**, its **language** (`bn`, `en` or `both`), optional **tags**, an **active** switch and a **source** (`manual`, `unanswered` = taught from an unanswered question, `import`). The owner edits cells in place, deletes rows, searches and filters by category or active. The agent receives the active rows grouped by category.
  - **Export CSV:** every row, UTF-8 with BOM so Excel shows Bangla, columns `id, category, question, answer, language, tags, active, source, updated_at`.
  - **Export for AI training (JSONL):** the active rows as chat fine-tuning examples, one `{"messages":[system, user, assistant]}` per line, with the row's id, category, language and tags as metadata.
  - **Import CSV:** a file with at least `question` and `answer` columns (any order; `id, category, language, tags, active` optional). A row whose `id` exists updates that row; other rows are added with source `import`. The owner first sees a preview (how many will be added/updated, and each bad row with its line number and reason), then confirms. Limits: 2,000 rows and 2 MB per file; question ≤ 500, answer ≤ 4,000, category ≤ 60 characters.
- **Unanswered questions:** what the agent could not answer, with how often it was asked; one click teaches the answer (adds a knowledge-book row with source `unanswered`).
- **Cost & stats:** every AI run with its exact tokens and cost in taka; totals for the period, average per reply, customer/AI/team message counts, hand-offs, bookings taken by the AI, errors.

#### UC-26 Generate post images and videos (proposed, not built)
- Idea (like Google's Pomelli): the business's look is stored once as its **brand DNA** (colours, fonts, Bangla/English name, call to action). From a post idea or draft in **Post Ideas**, the admin picks 1–4 photos and gets a ready **square post image** (1080×1080) and a **short vertical video** (1080×1920, about 10 s) in that look, previews them, and posts them to the Facebook Page.
- Today only the renderer exists and is run by hand (`backend/scripts/render-post.sh`, [04-architecture.md §2e](04-architecture.md)). The in-app flow waits on the open decisions listed there (tagline, music, AI-written captions, background rendering, video publishing).

#### UC-27 Manage buildings, floors and units
- Only the admin manages buildings (decided 2026-12-12; no landlord login). A **building** has a name, area, address, number of floors (1–60), a contact phone shown in posts, a description and up to 10 photos. A building can be archived (never posted).
- A **unit** sits on a floor (0 = ground floor up to the building's floors) and has a number/label unique in the building (e.g. `4A`), a type (flat, house, room, sublet, shop, office), who it is for (family, bachelor, any), bedrooms, bathrooms, optional size, **how it is rented** (`monthly`, `daily` or `both`) with the monthly rent and/or rent per day, an advance, an optional "available from" date, a description, up to 10 photos and an **auto-post** switch.
- **Quick setup:** create many units at once: floors from–to × units per floor, all with the same details; labels are the floor number plus a letter (`1A`, `1B` … ground floor `GA`, `GB`), existing labels are skipped.
- The building page shows every floor, top first, with each unit as a coloured tile: red = vacant, green = rented, grey = repair. A tile shows the tenant's (or today's day guest's) name and the chosen month's rent status.
- **One-tap status:** vacant / rented / repair. A unit with a current tenant cannot be set to vacant or repair; end the tenancy instead. A unit can be marked rented without entering a tenant (optionally with the day it becomes free).
- A unit with tenants or stays on record cannot be deleted (turn auto-post off instead).

#### UC-28 Tenants and the monthly rent roll
- **Move in:** the admin enters the tenant's name, phone, move-in day, agreed monthly rent (defaults to the unit's rent) and advance paid. The unit becomes `occupied` and leaves the vacancy post. One current tenant per unit.
- **Move out:** the admin gives the move-out day (default today). On that day the unit becomes `vacant` automatically (a future day keeps it rented until then and shows "free from …"), and it goes into the next morning's vacancy post.
- **Rent per month:** for each month a tenant lives there, the amount due is the agreed rent (can be changed for one month). The admin records what was paid (full with one tap, or any amount, with method cash / bKash / Nagad / bank / adjustment). Status: `paid` (paid ≥ due), `partial`, `unpaid`; recording 0 marks it unpaid again.
- **Rent roll:** pick a month (and optionally a building) to see every tenant with due, paid and status, the totals, how many paid / part paid / not paid, and the day-stay income of that month. The buildings list shows how many tenants have not paid this month.

#### UC-29 Rooms rented per day
- Units rented `daily` or `both` can be booked for days: guest name and phone, check-in day, number of days (or check-out day; 1–365 days), rate per day (defaults to the unit's) and the amount paid now. The bill is days × rate.
- A unit cannot have two stays on the same day (`STAY_OVERLAP`). The admin can mark a stay paid or cancel it.
- A unit used by a day guest today is left out of today's vacancy post.

#### UC-30 Daily vacancy post (Facebook Page + groups)
- **Settings:** on/off (off at first), the time (Bangladesh time, default 09:00), whether several vacant units make **one post per unit** or **one post per building**, publish to the Page or not, include rooms rented per day (with the day rate) or not, a last line for every post, and hashtags.
- **Every day at the set time** the system takes every vacant unit with auto-post on in active buildings (not used by a day guest today), writes a Bangla caption (building, floor, type and number, address, rooms, size, monthly rent and advance, rent per day, who it is for, from when, description, contact phone, last line, hashtags), makes a 1080×1080 picture in the brand style from the unit's first photo (else the building's, else a stock flat photo) with the floor, type and rent on it, and publishes it to the Facebook Page. Turning the switch on after today's time has passed starts tomorrow. If the server was off at the set time it posts when it comes back the same day.
- **Groups:** Meta removed the Facebook Groups API on 22 April 2024 (no `publish_to_groups`), so no app can post in groups by itself. The admin pastes the links of the groups to use; every post gets a share checklist with one row per active group. On the phone, **Share** copies the caption and opens the share sheet with the picture (choose Facebook → the group, paste the caption, post; Facebook drops pre-filled text); on a computer it copies the caption and opens the group. The admin ticks each group **done** (or skips it). The admins get a notification when the day's posts are ready.
- **Connect the Page from the app:** on the Auto-post page the admin taps **Log in with Facebook and connect a Page**, logs in on Facebook and allows the app to list their Pages and publish on them (`pages_show_list`, `pages_manage_posts`, `pages_read_engagement`). The app keeps that Page's token itself (a Page token from a long-lived login does not expire); with several Pages the admin picks one. The card shows the connected Page, whether Facebook still accepts its token, and **Disconnect**. Without a connected Page the server's `FB_PAGE_ACCESS_TOKEN` is used, and without either, posts are a dry run.
- **Post now** makes today's posts immediately (even when the daily switch is off). **Preview** shows today's captions without posting. Each post shows its Page status: `published`, `dry_run` (no Page token on the server), `failed` (with Facebook's error), `skipped` (Page publishing off).

## 4. Booking state machine

```
requested ──assign──▶ assigned ──start trip──▶ on_the_way ──arrive──▶ in_progress ──complete──▶ completed
    │                    │  ▲ reassign (admin)       │                        │
    │                    │  └────────────────────────┘ (admin only)           │
    └──cancel(customer/admin)──┴──cancel(admin)──────┴────cancel(admin)───────┘──▶ cancelled
```

| From | To | Who |
|------|----|-----|
| requested | assigned | Admin |
| assigned | assigned (different worker) | Admin |
| assigned | on_the_way | Worker |
| on_the_way | in_progress | Worker |
| in_progress | completed | Worker / Admin |
| requested, assigned | cancelled | Customer / Admin |
| on_the_way, in_progress | cancelled | Admin |

## 5. Rent listing state machine
`pending → approved → rented / archived`; `pending → rejected → (edit) pending`; `approved → (edit) pending`.

### 5a. Unit status (UC-27 / UC-28)
```
vacant ──tenant moves in / "rented" tap──▶ occupied ──move-out day comes (automatic) / tenancy ended today──▶ vacant
vacant ◀──────────────"vacant" tap (only without a current tenant)────────── occupied
any ──"repair" tap (only without a current tenant)──▶ maintenance ──"vacant" / "rented" tap──▶ …
```
Only `vacant` units with auto-post on are posted (UC-30).

---

## 6. Notifications

| Event | Customer | Worker | Admin |
|-------|----------|--------|-------|
| Booking created | Push | — | Push + panel badge |
| Worker assigned | Push + **SMS** | Push + **SMS** | — |
| Reassigned | Push | Push (old & new) | — |
| On the way | Push | — | — |
| Completed | Push + **SMS** (receipt) | — | — |
| Cancelled | Push | Push | Push |
| Complaint created / updated | Push | — | Push |
| Listing approved / rejected | Push | — | — |
| Listing submitted / edited | — | — | Push |
| Commission payment recorded | — | Push | — |
| Listing enquiry | Push (owner) | — | — |
| OTP | SMS | SMS | SMS |
| Chat needs the team (AI hand-off, practice mode, AI error, AI off) | — | — | Push (assigned member, else all admins) |
| Chat assigned to me / snooze over | — | — | Push |
| Daily vacancy posts ready (with the number of group shares waiting) | — | — | Push (all admins) |

All notifications are also saved in the in-app notification list and use the user's chosen language. The app shows the number of unread alerts as a red badge on the Alerts tab, updated every 20 seconds.

---

## 7. Non-functional requirements

| ID | Requirement |
|----|-------------|
| NFR-01 Performance | API p95 under 300 ms for reads and under 500 ms for writes, with 200 concurrent users on a 2 vCPU / 4 GB server |
| NFR-02 Availability | 99% monthly. Daily database backups kept for 14 days, with a tested restore |
| NFR-03 Security | HTTPS only. JWT access token valid 15 min, refresh token 30 days (rotated). OTPs stored hashed. Role checks on every endpoint. Rate limits on OTP and public endpoints |
| NFR-04 Privacy | NID numbers and phone numbers visible only to admin, except the assigned worker's and customer's phones during an active job and an owner's phone after an enquiry. Location history deleted 30 days after a job |
| NFR-05 Localisation | All UI strings in Bangla and English, with Bangla digits optional. Prices in ৳ |
| NFR-06 Usability | Booking in 4 screens or fewer. Large touch targets. Works with simple Bangla |
| NFR-07 Low bandwidth | Images compressed to 1280 px or less in WebP or JPEG. List endpoints paginated (20 per page) |
| NFR-08 Auditability | Every status change, amount edit, settlement and admin action is logged with who did it and when |
| NFR-09 Maintainability | Database migrations with `sqlx migrate`. OpenAPI spec generated from code. Over 70% test coverage on business rules |
| NFR-10 Battery | Worker location sent only during an active job |

---

## 8. Acceptance criteria (version 1 go-live)
1. A new customer can sign up with OTP, book a service, see it assigned, track the worker, see it completed and leave a rating, all in Bangla.
2. The admin can register a worker who can then log in and complete a job.
3. A worker's commission balance correctly reflects completed jobs minus settlements.
4. A rent listing is not publicly visible until the admin approves it.
5. Reports totals match the raw data for a test month.
6. A customer cannot see other customers' bookings, and a worker cannot see unassigned bookings (verified by API tests).
