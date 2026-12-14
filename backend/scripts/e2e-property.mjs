// End-to-end checks for buildings, tenants, rent roll, day stays and the daily vacancy post
// (UC-27 to UC-30). Needs a running API with DEV_LOGIN=true. Creates its own building each run.
//   node backend/scripts/e2e-property.mjs http://localhost:8080
const BASE = (process.argv[2] || "http://localhost:8080").replace(/\/+$/, "") + "/v1";
let token = "";
let pass = 0;
let fail = 0;

const ok = (cond, label, extra = "") => {
  if (cond) pass++;
  else fail++;
  console.log(`${cond ? "PASS" : "FAIL"}  ${label}${!cond && extra ? `  ->  ${extra}` : ""}`);
};

async function api(method, path, body) {
  const headers = { "content-type": "application/json", "accept-language": "bn" };
  if (token) headers.authorization = `Bearer ${token}`;
  const r = await fetch(BASE + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
  const text = await r.text();
  let data = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = text;
  }
  return { status: r.status, data };
}
const show = (r) => JSON.stringify(r.data).slice(0, 300);
const today = new Date(Date.now() + 6 * 3600 * 1000).toISOString().slice(0, 10);
const month = today.slice(0, 7);

const login = await api("POST", "/auth/dev-login", { role: "admin" });
ok(login.status === 200 && login.data?.access_token, "dev login as admin", show(login));
token = login.data?.access_token || "";

let r = await api("GET", "/admin/vacancy/settings");
ok(r.status === 200 && typeof r.data.enabled === "boolean" && r.data.post_mode, "vacancy settings readable", show(r));

r = await api("POST", "/admin/properties", { name: `রহমান ভিলা ${Date.now() % 100000}`, floors: 5, address: "১২ কলেজ রোড", contact_phone: "01711000000", photo_urls: [] });
ok(r.status === 201 && r.data.id && r.data.floors === 5, "create building", show(r));
const pid = r.data?.id;

r = await api("POST", `/admin/properties/${pid}/units/bulk`, { floor_from: 1, floor_to: 5, per_floor: 2, bedrooms: 3, bathrooms: 2, monthly_rent: "15000", advance_amount: "30000" });
ok(r.status === 201 && r.data.created === 10, "quick setup adds 10 flats", show(r));
r = await api("POST", `/admin/properties/${pid}/units/bulk`, { floor_from: 1, floor_to: 5, per_floor: 2, monthly_rent: "15000" });
ok(r.status === 201 && r.data.created === 0, "quick setup skips existing labels", show(r));

r = await api("POST", `/admin/properties/${pid}/units`, { floor: 0, label: "G1", unit_type: "room", rent_basis: "daily", daily_rent: "800" });
ok(r.status === 201 && r.data.rent_basis === "daily" && r.data.status === "vacant", "add a day-rent room", show(r));
const room = r.data?.id;
r = await api("POST", `/admin/properties/${pid}/units`, { floor: 0, label: "G2", rent_basis: "daily" });
ok(r.status === 400, "day room without a day rate is refused", show(r));
r = await api("POST", `/admin/properties/${pid}/units`, { floor: 9, label: "9A", monthly_rent: "1000" });
ok(r.status === 400, "floor above the building is refused", show(r));

r = await api("GET", `/admin/properties/${pid}?month=${month}`);
ok(r.status === 200 && r.data.units.length === 11 && r.data.units[0].floor === 5, "building grid: 11 units, top floor first", show(r));
const flat4a = r.data?.units?.find((u) => u.label === "4A");

r = await api("POST", `/admin/units/${flat4a.id}/tenancy`, { tenant_name: "রহিম", tenant_phone: "01811000000", start_date: `${month}-01` });
ok(r.status === 201 && Number(r.data.monthly_rent) === 15000, "tenant moves in (rent defaults to the flat's)", show(r));
const tid = r.data?.id;
r = await api("POST", `/admin/units/${flat4a.id}/tenancy`, { tenant_name: "করিম" });
ok(r.status === 409 && r.data?.error?.code === "UNIT_HAS_TENANT", "second tenant refused", show(r));
r = await api("POST", `/admin/units/${flat4a.id}/status`, { status: "vacant" });
ok(r.status === 409 && r.data?.error?.code === "UNIT_HAS_TENANT", "cannot mark a lived-in flat vacant", show(r));

r = await api("GET", `/admin/units/${flat4a.id}`);
ok(r.status === 200 && r.data.unit.status === "occupied" && r.data.unit.pay_status === "unpaid", "flat is rented and this month unpaid", show(r));

r = await api("PUT", `/admin/tenancies/${tid}/payments/${month}`, { amount_paid: "5000", method: "bkash" });
ok(r.status === 200 && Number(r.data.amount_paid) === 5000 && r.data.paid_on === today, "part payment recorded", show(r));
r = await api("GET", `/admin/rent-roll?month=${month}&property_id=${pid}`);
ok(r.status === 200 && r.data.rows.length === 1 && r.data.rows[0].status === "partial" && r.data.partial === 1, "rent roll shows part paid", show(r));
r = await api("PUT", `/admin/tenancies/${tid}/payments/${month}`, { amount_paid: "15000", method: "cash" });
r = await api("GET", `/admin/rent-roll?month=${month}&property_id=${pid}`);
ok(r.data?.rows?.[0]?.status === "paid" && Number(r.data.total_paid) === 15000, "rent roll shows paid", show(r));
r = await api("GET", `/admin/properties?month=${month}`);
const b = (r.data || []).find((p) => p.id === pid);
ok(b && b.units === 11 && b.occupied === 1 && b.vacant === 10 && b.unpaid === 0, "buildings list counts", JSON.stringify(b));

r = await api("POST", `/admin/units/${room}/stays`, { guest_name: "অতিথি", check_in: today, days: 2, amount_paid: "800" });
ok(r.status === 201 && Number(r.data.total_amount) === 1600, "day stay booked, bill = days x rate", show(r));
const stay = r.data?.id;
r = await api("POST", `/admin/units/${room}/stays`, { guest_name: "আরেকজন", check_in: today, days: 1 });
ok(r.status === 409 && r.data?.error?.code === "STAY_OVERLAP", "overlapping stay refused", show(r));
r = await api("POST", `/admin/units/${flat4a.id}/stays`, { guest_name: "x", check_in: today });
ok(r.status === 400 && r.data?.error?.code === "NOT_DAILY_UNIT", "stay on a monthly-only flat refused", show(r));
r = await api("PATCH", `/admin/stays/${stay}`, { amount_paid: "1600" });
ok(r.status === 200 && Number(r.data.amount_paid) === 1600, "stay marked paid", show(r));

r = await api("POST", "/admin/fb-groups", { url: `https://www.facebook.com/groups/to.let.test.${Date.now()}/?ref=share` });
ok(r.status === 201 && !r.data.url.includes("?"), "group added, link cleaned", show(r));
const gid = r.data?.id;
r = await api("POST", "/admin/fb-groups", { url: "https://example.com/groups/x" });
ok(r.status === 400 && r.data?.error?.code === "INVALID_GROUP_URL", "non-Facebook link refused", show(r));

r = await api("GET", "/admin/facebook/connection");
ok(r.status === 200 && ["none", "env", "login"].includes(r.data.source) && r.data.redirect_uri.endsWith("/v1/facebook/oauth/callback"), "facebook connection status", show(r));
const appReady = r.data?.app_ready;
r = await api("POST", "/admin/facebook/oauth/start");
ok(appReady ? r.status === 200 && r.data.url.includes("facebook.com") && r.data.url.includes("pages_manage_posts") : r.status === 400 && r.data?.error?.code === "FB_APP_NOT_READY", "facebook login start", show(r));
const cb = await fetch(BASE + "/facebook/oauth/callback?code=x&state=forged", { redirect: "manual" });
ok(cb.status >= 300 && cb.status < 400 && (cb.headers.get("location") || "").includes("fb=error"), "forged login callback is refused", `${cb.status} ${cb.headers.get("location")}`);

const base = (await api("GET", "/admin/vacancy/settings")).data;
const keep = { enabled: false, post_time: String(base.post_time).slice(0, 5), post_to_page: true, include_daily: true, footer: "", hashtags: base.hashtags };
r = await api("PATCH", "/admin/vacancy/settings", { ...keep, post_mode: "per_unit" });
ok(r.status === 200 && r.data.post_mode === "per_unit", "settings saved (one post per flat)", show(r));
r = await api("GET", "/admin/vacancy/preview");
const mine = (r.data || []).filter((d) => d.property_id === pid);
ok(r.status === 200 && mine.length === 9, "preview: 9 vacant flats (4A rented, G1 has a guest today)", `${mine.length} drafts`);
ok(mine.some((d) => d.caption.includes("৳১৫,০০০") && d.caption.includes("৫ তলা")), "caption has Bangla rent and floor", mine[0]?.caption);

r = await api("PATCH", "/admin/vacancy/settings", { ...keep, post_mode: "per_building" });
r = await api("GET", "/admin/vacancy/preview");
const one = (r.data || []).filter((d) => d.property_id === pid);
ok(one.length === 1 && one[0].unit_ids.length === 9 && one[0].caption.includes("(৯টি)"), "preview: one post for the building", show(r));

r = await api("POST", "/admin/vacancy/run");
const posts = (r.data?.posts || []).filter((p) => p.property_id === pid);
ok(r.status === 200 && posts.length >= 1, "post now made today's post", show(r));
const p = posts.at(-1);
ok(p && ["dry_run", "published", "failed"].includes(p.page_status), `page status recorded (${p?.page_status})`, JSON.stringify(p)?.slice(0, 300));
ok(p && typeof p.image_url === "string" && p.image_url.startsWith("/v1/files/"), "post picture rendered", p?.image_url);
const share = p?.shares?.find((s) => s.group_id === gid);
ok(share && share.status === "pending", "group share checklist row created", JSON.stringify(p?.shares));
if (share) {
  r = await api("POST", `/admin/vacancy/shares/${share.id}`, { status: "shared" });
  ok(r.status === 200 && r.data.status === "shared", "group ticked as shared", show(r));
}
if (p?.image_url) {
  const img = await fetch(BASE.replace(/\/v1$/, "") + p.image_url);
  ok(img.status === 200 && (img.headers.get("content-type") || "").includes("image"), "post picture is served", `${img.status}`);
}

r = await api("POST", `/admin/tenancies/${tid}/end`, { end_date: today });
ok(r.status === 200 && r.data.status === "vacant" && !r.data.tenancy_id, "tenant leaves today: flat vacant", show(r));
r = await api("DELETE", `/admin/units/${flat4a.id}`);
ok(r.status === 409 && r.data?.error?.code === "UNIT_HAS_HISTORY", "flat with history cannot be deleted", show(r));
r = await api("POST", `/admin/properties/${pid}/units`, { floor: 1, label: "1Z", monthly_rent: "9000" });
r = await api("DELETE", `/admin/units/${r.data?.id}`);
ok(r.status === 204, "fresh flat can be deleted", show(r));

r = await api("PATCH", "/admin/vacancy/settings", { ...keep, post_mode: base.post_mode, enabled: base.enabled });
r = await api("DELETE", `/admin/fb-groups/${gid}`);
ok(r.status === 204, "test group removed", show(r));
r = await api("PATCH", `/admin/properties/${pid}`, { name: "e2e (archived)", floors: 5, active: false });
ok(r.status === 200 && r.data.active === false, "test building archived", show(r));

console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
