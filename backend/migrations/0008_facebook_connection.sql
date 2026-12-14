-- "Log in with Facebook" for the daily to-let posts (UC-30): the admin connects the Page from the
-- app (Auto-post page) instead of pasting a token into the server's .env.
-- Page tokens taken from a long-lived user token do not expire. Admin-only tables.

-- The Page posts go to (one row, id = 1). Takes priority over FB_PAGE_ID / FB_PAGE_ACCESS_TOKEN.
CREATE TABLE facebook_connection (
    id           SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    page_id      TEXT NOT NULL,
    page_name    TEXT NOT NULL,
    page_token   TEXT NOT NULL,
    fb_user_name TEXT,
    connected_by UUID REFERENCES users(id) ON DELETE SET NULL,
    connected_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Pages found at the last login, waiting for the admin to pick one (kept 1 hour).
CREATE TABLE facebook_pages_pending (
    page_id      TEXT PRIMARY KEY,
    page_name    TEXT NOT NULL,
    page_token   TEXT NOT NULL,
    fb_user_name TEXT,
    created_by   UUID REFERENCES users(id) ON DELETE CASCADE,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
