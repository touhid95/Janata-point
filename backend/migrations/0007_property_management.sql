-- Property management for the admin (UC-27 to UC-30):
-- buildings -> floors/units, monthly tenants and their rent payments, day-by-day stays,
-- and the daily vacancy post (Facebook Page automatically + one-tap sharing to groups).
-- Only the admin uses these tables. Money is NUMERIC(10,2) taka like the rest of the schema.

CREATE EXTENSION IF NOT EXISTS btree_gist;   -- for the no-overlapping-stays rule below

CREATE TYPE unit_status AS ENUM ('vacant', 'occupied', 'maintenance');
CREATE TYPE rent_basis  AS ENUM ('monthly', 'daily', 'both');

-- ---------- Buildings ----------
CREATE TABLE properties (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name          VARCHAR(120) NOT NULL,
    area_id       UUID REFERENCES areas(id),
    address       TEXT NOT NULL DEFAULT '',
    floors        SMALLINT NOT NULL DEFAULT 1 CHECK (floors BETWEEN 1 AND 60),
    contact_phone VARCHAR(20) NOT NULL DEFAULT '',     -- shown in vacancy posts
    description   TEXT,
    photo_urls    TEXT[] NOT NULL DEFAULT '{}',        -- /v1/files/... (first = cover)
    active        BOOLEAN NOT NULL DEFAULT TRUE,       -- false = archived, never posted
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ---------- Flats / rooms / shops on each floor ----------
CREATE TABLE property_units (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    property_id    UUID NOT NULL REFERENCES properties(id) ON DELETE CASCADE,
    floor          SMALLINT NOT NULL DEFAULT 1 CHECK (floor BETWEEN 0 AND 60),   -- 0 = ground floor
    label          VARCHAR(30) NOT NULL,                                        -- e.g. 4A
    unit_type      property_type NOT NULL DEFAULT 'flat',
    tenant_type    tenant_type NOT NULL DEFAULT 'any',
    bedrooms       SMALLINT NOT NULL DEFAULT 0 CHECK (bedrooms >= 0),
    bathrooms      SMALLINT NOT NULL DEFAULT 0 CHECK (bathrooms >= 0),
    size_sqft      INT CHECK (size_sqft IS NULL OR size_sqft > 0),
    rent_basis     rent_basis NOT NULL DEFAULT 'monthly',
    monthly_rent   NUMERIC(10,2) CHECK (monthly_rent IS NULL OR monthly_rent > 0),
    daily_rent     NUMERIC(10,2) CHECK (daily_rent IS NULL OR daily_rent > 0),
    advance_amount NUMERIC(10,2) NOT NULL DEFAULT 0 CHECK (advance_amount >= 0),
    status         unit_status NOT NULL DEFAULT 'vacant',
    available_from DATE,                                  -- NULL = now (when vacant)
    description    TEXT,
    photo_urls     TEXT[] NOT NULL DEFAULT '{}',
    auto_post      BOOLEAN NOT NULL DEFAULT TRUE,         -- include in the daily vacancy post
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (property_id, label),
    CHECK (rent_basis = 'daily'   OR monthly_rent IS NOT NULL),
    CHECK (rent_basis = 'monthly' OR daily_rent IS NOT NULL)
);
CREATE INDEX idx_units_property ON property_units (property_id, floor, label);
CREATE INDEX idx_units_status   ON property_units (status);

-- ---------- Monthly tenants ----------
CREATE TABLE tenancies (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    unit_id      UUID NOT NULL REFERENCES property_units(id) ON DELETE CASCADE,
    tenant_name  VARCHAR(100) NOT NULL,
    tenant_phone VARCHAR(20) NOT NULL DEFAULT '',
    start_date   DATE NOT NULL DEFAULT CURRENT_DATE,
    end_date     DATE,                                    -- NULL = living there now
    monthly_rent NUMERIC(10,2) NOT NULL CHECK (monthly_rent > 0),   -- agreed rent (may differ from the asking rent)
    advance_paid NUMERIC(10,2) NOT NULL DEFAULT 0 CHECK (advance_paid >= 0),
    note         TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (end_date IS NULL OR end_date >= start_date)
);
-- At most one current tenant per unit.
CREATE UNIQUE INDEX uq_tenancy_current ON tenancies (unit_id) WHERE end_date IS NULL;
CREATE INDEX idx_tenancies_unit ON tenancies (unit_id, start_date DESC);

-- One row per tenancy per month, created when the admin first records something for that month.
-- No row = nothing paid yet (amount due = the tenancy's monthly_rent).
CREATE TABLE rent_payments (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenancy_id   UUID NOT NULL REFERENCES tenancies(id) ON DELETE CASCADE,
    period_month DATE NOT NULL CHECK (EXTRACT(DAY FROM period_month) = 1),   -- first day of the month
    amount_due   NUMERIC(10,2) NOT NULL CHECK (amount_due >= 0),
    amount_paid  NUMERIC(10,2) NOT NULL DEFAULT 0 CHECK (amount_paid >= 0),
    paid_on      DATE,
    method       settlement_method,
    note         TEXT,
    recorded_by  UUID REFERENCES users(id),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenancy_id, period_month)
);

-- ---------- Day-by-day stays (rooms rented per day) ----------
CREATE TABLE daily_stays (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    unit_id      UUID NOT NULL REFERENCES property_units(id) ON DELETE CASCADE,
    guest_name   VARCHAR(100) NOT NULL,
    guest_phone  VARCHAR(20) NOT NULL DEFAULT '',
    check_in     DATE NOT NULL,
    check_out    DATE NOT NULL,                           -- the day they leave (not charged)
    daily_rate   NUMERIC(10,2) NOT NULL CHECK (daily_rate > 0),
    total_amount NUMERIC(10,2) NOT NULL CHECK (total_amount >= 0),
    amount_paid  NUMERIC(10,2) NOT NULL DEFAULT 0 CHECK (amount_paid >= 0),
    paid_on      DATE,
    method       settlement_method,
    status       TEXT NOT NULL DEFAULT 'booked' CHECK (status IN ('booked', 'cancelled')),
    note         TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (check_out > check_in),
    -- A room cannot have two stays on the same day.
    EXCLUDE USING gist (unit_id WITH =, daterange(check_in, check_out) WITH &&) WHERE (status = 'booked')
);
CREATE INDEX idx_stays_unit ON daily_stays (unit_id, check_in);

-- ---------- Daily vacancy post ----------
-- Facebook groups the posts are shared to (the Groups API was removed by Meta in April 2024,
-- so groups get a ready post + one-tap share instead of an automatic post).
CREATE TABLE fb_groups (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name           VARCHAR(150) NOT NULL,
    url            TEXT NOT NULL UNIQUE,
    active         BOOLEAN NOT NULL DEFAULT TRUE,
    last_shared_at TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row (id = 1).
CREATE TABLE vacancy_post_settings (
    id            SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    enabled       BOOLEAN NOT NULL DEFAULT FALSE,               -- off until the admin turns it on
    post_time     TIME NOT NULL DEFAULT '09:00',                -- Asia/Dhaka
    post_mode     TEXT NOT NULL DEFAULT 'per_unit' CHECK (post_mode IN ('per_unit', 'per_building')),
    post_to_page  BOOLEAN NOT NULL DEFAULT TRUE,
    include_daily BOOLEAN NOT NULL DEFAULT TRUE,                -- show day rates / rooms rented per day
    footer        TEXT NOT NULL DEFAULT '',                     -- extra line at the end of every post
    hashtags      TEXT NOT NULL DEFAULT '#বাসা_ভাড়া #ToLet',
    last_run_on   DATE,                                         -- Dhaka date of the last automatic run
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);
INSERT INTO vacancy_post_settings (id) VALUES (1);

-- Every post the daily run (or "Post now") made.
CREATE TABLE vacancy_posts (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    run_date    DATE NOT NULL,                                  -- Dhaka date
    source      TEXT NOT NULL DEFAULT 'schedule' CHECK (source IN ('schedule', 'manual')),
    property_id UUID REFERENCES properties(id) ON DELETE SET NULL,
    unit_ids    UUID[] NOT NULL DEFAULT '{}',
    caption     TEXT NOT NULL,
    image_url   TEXT,
    page_status TEXT NOT NULL DEFAULT 'pending' CHECK (page_status IN ('pending', 'published', 'dry_run', 'failed', 'skipped')),
    fb_post_id  TEXT,
    error       TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_vacancy_posts_date ON vacancy_posts (run_date DESC, created_at);

-- One row per post per active group: the admin's one-tap share checklist.
CREATE TABLE vacancy_post_shares (
    id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    post_id   UUID NOT NULL REFERENCES vacancy_posts(id) ON DELETE CASCADE,
    group_id  UUID NOT NULL REFERENCES fb_groups(id) ON DELETE CASCADE,
    status    TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'shared', 'skipped')),
    shared_at TIMESTAMPTZ,
    UNIQUE (post_id, group_id)
);

CREATE TRIGGER trg_properties_upd BEFORE UPDATE ON properties     FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER trg_units_upd      BEFORE UPDATE ON property_units FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER trg_tenancies_upd  BEFORE UPDATE ON tenancies      FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER trg_payments_upd   BEFORE UPDATE ON rent_payments  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER trg_stays_upd      BEFORE UPDATE ON daily_stays    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
