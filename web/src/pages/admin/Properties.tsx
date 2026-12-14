// UC-27 to UC-29: the admin's buildings, the floor-by-floor unit grid, tenants, monthly rent
// payments and rooms rented per day. UC-30 (daily vacancy post) is in AutoPost.tsx.
import { FormEvent, useMemo, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { del, get, patch, post, put, qs } from "../../api";
import { useI18n } from "../../i18n";
import { PhotoPicker } from "../../photos";
import { Empty, ErrorBox, Loaded, money, useAction, useLoad } from "../../ui";
import { useRentLabels } from "../Rent";

const dhakaToday = () => new Date(Date.now() + 6 * 3600 * 1000).toISOString().slice(0, 10);
const thisMonth = () => dhakaToday().slice(0, 7);
/** Send money as a string ("" -> null), like the rest of the app. */
const amount = (v: string) => (v.trim() === "" ? null : v.trim());

export function usePropertyLabels() {
  const { t } = useI18n();
  const unitStatus: Record<string, string> = {
    vacant: t("Vacant", "খালি"),
    occupied: t("Rented", "ভাড়া হয়েছে"),
    maintenance: t("Repair", "মেরামত চলছে"),
  };
  const pay: Record<string, string> = {
    paid: t("Paid", "পেইড"),
    partial: t("Part paid", "আংশিক"),
    unpaid: t("Not paid", "বাকি"),
  };
  const basis: Record<string, string> = {
    monthly: t("Monthly", "মাসিক"),
    daily: t("Per day", "দৈনিক"),
    both: t("Monthly or per day", "মাসিক ও দৈনিক"),
  };
  const methods: Record<string, string> = { cash: t("Cash", "নগদ"), bkash: "bKash", nagad: "Nagad", bank: t("Bank", "ব্যাংক"), adjustment: t("Adjustment", "সমন্বয়") };
  const floorName = (f: number) => (f <= 0 ? t("Ground floor", "নিচ তলা") : t(`Floor ${f}`, `${f} তলা`));
  return { unitStatus, pay, basis, methods, floorName };
}

// ---------- Buildings list ----------

export function Buildings() {
  const { t } = useI18n();
  const nav = useNavigate();
  const [adding, setAdding] = useState(false);
  const [archived, setArchived] = useState(false);
  const list = useLoad(() => get(`/admin/properties${qs({ archived: archived || "" })}`), [archived]);
  return (
    <section>
      <div className="row between">
        <h2>{t("Buildings & flats", "বাড়ি ও ফ্ল্যাট")}</h2>
        <div className="row gap">
          <Link className="btn ghost small" to="/rent-roll">
            💰 {t("Rent this month", "এই মাসের ভাড়া")}
          </Link>
          <Link className="btn ghost small" to="/autopost">
            📣 {t("Auto-post", "অটো পোস্ট")}
          </Link>
          <button className="btn primary small" onClick={() => setAdding(true)}>
            + {t("New building", "নতুন বিল্ডিং")}
          </button>
        </div>
      </div>
      {adding && (
        <div className="card">
          <PropertyForm onSaved={(p) => nav(`/buildings/${p.id}`)} onCancel={() => setAdding(false)} />
        </div>
      )}
      <Loaded state={list}>
        {(rows: any[]) =>
          rows.length === 0 ? (
            <Empty>{t("No buildings yet. Add your first building.", "এখনো কোনো বিল্ডিং নেই। প্রথম বিল্ডিং যোগ করুন।")}</Empty>
          ) : (
            <div className="listing-grid">
              {rows.map((p) => (
                <Link key={p.id} to={`/buildings/${p.id}`} className="card building-card">
                  <div className="row between">
                    <b>🏢 {p.name}</b>
                    {!p.active && <span className="badge">{t("Archived", "আর্কাইভ")}</span>}
                  </div>
                  <small className="muted">
                    {[p.address, p.area_name].filter(Boolean).join(", ") || "—"} · {p.floors} {t("floors", "তলা")}
                  </small>
                  <div className="stats small">
                    <div className="stat">
                      <small>{t("Units", "ইউনিট")}</small>
                      <b>{p.units}</b>
                    </div>
                    <div className="stat bad">
                      <small>{t("Vacant", "খালি")}</small>
                      <b>{p.vacant}</b>
                    </div>
                    <div className={`stat ${p.unpaid > 0 ? "warn" : ""}`}>
                      <small>{t("Rent due", "ভাড়া বাকি")}</small>
                      <b>{p.unpaid}</b>
                    </div>
                  </div>
                </Link>
              ))}
            </div>
          )
        }
      </Loaded>
      <label className="radio">
        <input type="checkbox" checked={archived} onChange={(e) => setArchived(e.target.checked)} /> {t("Show archived buildings", "আর্কাইভ করা বিল্ডিংও দেখান")}
      </label>
    </section>
  );
}

function PropertyForm({ initial, onSaved, onCancel }: { initial?: any; onSaved: (p: any) => void; onCancel: () => void }) {
  const { t } = useI18n();
  const areas = useLoad(() => get("/areas"));
  const [f, setF] = useState({
    name: initial?.name || "",
    area_id: initial?.area_id || "",
    address: initial?.address || "",
    floors: String(initial?.floors ?? 5),
    contact_phone: initial?.contact_phone || "",
    description: initial?.description || "",
  });
  const [photos, setPhotos] = useState<string[]>(initial?.photo_urls || []);
  const [active, setActive] = useState<boolean>(initial?.active ?? true);
  const a = useAction();
  const set = (k: keyof typeof f) => (e: any) => setF({ ...f, [k]: e.target.value });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    a.run(async () => {
      const body = { ...f, area_id: f.area_id || null, floors: Number(f.floors), photo_urls: photos, active };
      const saved = initial ? await patch(`/admin/properties/${initial.id}`, body) : await post("/admin/properties", body);
      onSaved(saved);
    });
  };
  return (
    <form className="stack" onSubmit={submit}>
      <h3>{initial ? t("Edit building", "বিল্ডিং সম্পাদনা") : t("New building", "নতুন বিল্ডিং")}</h3>
      <div className="row gap">
        <label>
          {t("Name", "নাম")}
          <input value={f.name} onChange={set("name")} placeholder={t("e.g. Rahman Villa", "যেমন রহমান ভিলা")} required />
        </label>
        <label>
          {t("Floors", "কয় তলা")}
          <input type="number" min="1" max="60" value={f.floors} onChange={set("floors")} required />
        </label>
      </div>
      <div className="row gap">
        <label>
          {t("Area", "এলাকা")}
          <select value={f.area_id} onChange={set("area_id")}>
            <option value="">—</option>
            {(areas.data || []).map((x: any) => (
              <option key={x.id} value={x.id}>
                {x.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("Contact phone (shown in posts)", "যোগাযোগের নম্বর (পোস্টে দেখাবে)")}
          <input value={f.contact_phone} onChange={set("contact_phone")} inputMode="tel" placeholder="01XXXXXXXXX" />
        </label>
      </div>
      <label>
        {t("Address", "ঠিকানা")}
        <input value={f.address} onChange={set("address")} />
      </label>
      <label>
        {t("About the building (lift, parking, gas…)", "বিল্ডিং সম্পর্কে (লিফট, পার্কিং, গ্যাস…)")}
        <textarea rows={2} value={f.description} onChange={set("description")} />
      </label>
      <div>
        <b>{t("Photos (the first one is used in posts)", "ছবি (প্রথমটা পোস্টে যাবে)")}</b>
        <PhotoPicker value={photos} onChange={setPhotos} max={10} />
      </div>
      {initial && (
        <label className="radio">
          <input type="checkbox" checked={active} onChange={(e) => setActive(e.target.checked)} /> {t("Active (uncheck to archive; archived buildings are never posted)", "সক্রিয় (টিক তুলে দিলে আর্কাইভ হবে, পোস্টও হবে না)")}
        </label>
      )}
      <ErrorBox error={a.error} />
      <div className="row gap">
        <button className="btn primary" disabled={a.busy}>
          {t("Save", "সেভ করুন")}
        </button>
        <button type="button" className="btn ghost" onClick={onCancel}>
          {t("Cancel", "বাতিল")}
        </button>
      </div>
    </form>
  );
}

// ---------- One building: the floor grid ----------

export function Building() {
  const { id } = useParams();
  const { t } = useI18n();
  const L = usePropertyLabels();
  const [month, setMonth] = useState(thisMonth());
  const b = useLoad(() => get(`/admin/properties/${id}${qs({ month })}`), [id, month]);
  const [sel, setSel] = useState<string | null>(null);
  const [mode, setMode] = useState<"" | "edit" | "add" | "bulk">("");
  const [addFloor, setAddFloor] = useState(1);

  return (
    <Loaded state={b}>
      {(d: any) => {
        const p = d.property;
        const byFloor: Record<number, any[]> = {};
        d.units.forEach((u: any) => (byFloor[u.floor] = [...(byFloor[u.floor] || []), u]));
        const floors = Array.from({ length: p.floors + 1 }, (_, i) => p.floors - i);
        const selected = d.units.find((u: any) => u.id === sel);
        return (
          <section>
            <Link to="/buildings" className="muted">
              ‹ {t("All buildings", "সব বিল্ডিং")}
            </Link>
            <div className="row between">
              <h2>🏢 {p.name}</h2>
              <div className="row gap">
                <button className="btn ghost small" onClick={() => setMode(mode === "edit" ? "" : "edit")}>
                  ✏️ {t("Edit building", "বিল্ডিং সম্পাদনা")}
                </button>
                <button className="btn ghost small" onClick={() => setMode(mode === "bulk" ? "" : "bulk")}>
                  ⚡ {t("Quick setup", "দ্রুত সেটআপ")}
                </button>
              </div>
            </div>
            <small className="muted">{[p.address, p.area_name, p.contact_phone].filter(Boolean).join(" · ")}</small>
            {mode === "edit" && (
              <div className="card">
                <PropertyForm initial={p} onSaved={() => (setMode(""), b.reload())} onCancel={() => setMode("")} />
              </div>
            )}
            {mode === "bulk" && (
              <div className="card">
                <BulkForm propertyId={p.id} floors={p.floors} onDone={() => (setMode(""), b.reload())} onCancel={() => setMode("")} />
              </div>
            )}
            {mode === "add" && (
              <div className="card">
                <UnitForm propertyId={p.id} floors={p.floors} defaultFloor={addFloor} onSaved={(u) => (setMode(""), setSel(u.id), b.reload())} onCancel={() => setMode("")} />
              </div>
            )}

            <div className="stats">
              <div className="stat">
                <small>{t("Units", "মোট ইউনিট")}</small>
                <b>{p.units}</b>
              </div>
              <div className="stat bad">
                <small>{t("Vacant", "খালি")}</small>
                <b>{p.vacant}</b>
              </div>
              <div className="stat good">
                <small>{t("Rented", "ভাড়া হয়েছে")}</small>
                <b>{p.occupied}</b>
              </div>
              <div className={`stat ${p.unpaid ? "warn" : ""}`}>
                <small>{t("Rent not paid", "ভাড়া বাকি")}</small>
                <b>{p.unpaid}</b>
              </div>
            </div>

            <div className="row between">
              <div className="legend">
                <span className="unit-dot u-vacant" /> {L.unitStatus.vacant}
                <span className="unit-dot u-occupied" /> {L.unitStatus.occupied}
                <span className="unit-dot u-maintenance" /> {L.unitStatus.maintenance}
              </div>
              <label className="inline">
                {t("Rent month", "ভাড়ার মাস")} <input type="month" value={month} onChange={(e) => setMonth(e.target.value || thisMonth())} />
              </label>
            </div>

            {d.units.length === 0 && (
              <Empty>
                {t("No flats yet. Use Quick setup to add all floors at once, or + on a floor.", "এখনো কোনো ফ্ল্যাট নেই। 'দ্রুত সেটআপ' দিয়ে একবারে সব তলা যোগ করুন, অথবা তলার পাশে + চাপুন।")}
              </Empty>
            )}
            <div className="floor-grid">
              {floors.map((f) => (
                <div key={f} className="floor-row">
                  <div className="floor-name">{L.floorName(f)}</div>
                  <div className="unit-tiles">
                    {(byFloor[f] || []).map((u: any) => (
                      <UnitTile key={u.id} u={u} on={u.id === sel} onClick={() => (setSel(u.id === sel ? null : u.id), setMode(""))} />
                    ))}
                    <button className="unit-tile add" title={t("Add a unit on this floor", "এই তলায় ইউনিট যোগ করুন")} onClick={() => (setAddFloor(f), setMode("add"), setSel(null))}>
                      +
                    </button>
                  </div>
                </div>
              ))}
            </div>

            {selected && <UnitPanel key={selected.id + month} u={selected} property={p} month={month} onChange={b.reload} onDeleted={() => (setSel(null), b.reload())} />}
          </section>
        );
      }}
    </Loaded>
  );
}

function UnitTile({ u, on, onClick }: { u: any; on: boolean; onClick: () => void }) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  return (
    <button className={`unit-tile u-${u.status} ${on ? "on" : ""}`} onClick={onClick}>
      <b>{u.label}</b>
      <small>{u.tenant_name || u.stay_guest || L.unitStatus[u.status]}</small>
      {u.pay_status && <span className={`pay p-${u.pay_status}`}>{u.pay_status === "paid" ? "✓ " : ""}{L.pay[u.pay_status]}</span>}
      {u.status === "occupied" && u.available_from && (
        <small className="soon">
          {t("Free from", "খালি হবে")} {u.available_from}
        </small>
      )}
      {!u.auto_post && <small title={t("Auto-post off", "অটো পোস্ট বন্ধ")}>🔕</small>}
    </button>
  );
}

function UnitPanel({ u, property, month, onChange, onDeleted }: { u: any; property: any; month: string; onChange: () => void; onDeleted: () => void }) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const { types } = useRentLabels();
  const [editing, setEditing] = useState(false);
  const a = useAction();
  const setStatus = (status: string) => a.run(async () => (await post(`/admin/units/${u.id}/status`, { status }), onChange()));
  const rents = [u.monthly_rent && `${money(u.monthly_rent)}/${t("month", "মাস")}`, u.daily_rent && u.rent_basis !== "monthly" && `${money(u.daily_rent)}/${t("day", "দিন")}`].filter(Boolean).join(" · ");
  return (
    <div className="card stack unit-panel">
      <div className="row between">
        <h3>
          {types[u.unit_type]} {u.label} · {L.floorName(u.floor)}
        </h3>
        <span className={`badge us-${u.status}`}>{L.unitStatus[u.status]}</span>
      </div>
      <div className="muted">
        {rents} {Number(u.advance_amount) > 0 && `· ${t("advance", "অগ্রিম")} ${money(u.advance_amount)}`} · {u.bedrooms} {t("bed", "বেড")} · {u.bathrooms} {t("bath", "বাথ")}
        {u.size_sqft ? ` · ${u.size_sqft} ${t("sq ft", "বর্গফুট")}` : ""} · {L.basis[u.rent_basis]} · {u.auto_post ? t("auto-post on", "অটো পোস্ট চালু") : t("auto-post off", "অটো পোস্ট বন্ধ")}
      </div>
      <div className="seg">
        {["vacant", "occupied", "maintenance"].map((s) => (
          <button key={s} className={u.status === s ? "on" : ""} disabled={a.busy || u.status === s} onClick={() => setStatus(s)}>
            {L.unitStatus[s]}
          </button>
        ))}
      </div>
      <ErrorBox error={a.error} />

      {u.tenancy_id ? <TenantBox u={u} month={month} onChange={onChange} /> : u.rent_basis !== "daily" && <AddTenant u={u} onDone={onChange} />}
      {u.rent_basis !== "monthly" && <StaysBox u={u} onChange={onChange} />}

      {editing ? (
        <UnitForm propertyId={property.id} floors={property.floors} initial={u} onSaved={() => (setEditing(false), onChange())} onCancel={() => setEditing(false)} onDeleted={onDeleted} />
      ) : (
        <button className="btn ghost small" onClick={() => setEditing(true)}>
          ✏️ {t("Edit flat details, photos, auto-post", "ফ্ল্যাটের তথ্য, ছবি, অটো পোস্ট সম্পাদনা")}
        </button>
      )}
    </div>
  );
}

function TenantBox({ u, month, onChange }: { u: any; month: string; onChange: () => void }) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const [part, setPart] = useState("");
  const [method, setMethod] = useState("cash");
  const [leaveOn, setLeaveOn] = useState(dhakaToday());
  const [leaving, setLeaving] = useState(false);
  const a = useAction();
  const pay = (amount_paid: string) => a.run(async () => (await put(`/admin/tenancies/${u.tenancy_id}/payments/${month}`, { amount_paid, method }), setPart(""), onChange()));
  return (
    <div className="box stack">
      <div className="row between">
        <div>
          👤 <b>{u.tenant_name}</b> {u.tenant_phone && <a href={`tel:${u.tenant_phone}`}>{u.tenant_phone}</a>}
          <div className="muted">
            {t("Since", "উঠেছেন")} {u.tenant_since} · {t("rent", "ভাড়া")} {money(u.agreed_rent)}
            {u.tenant_leaves && ` · ${t("leaving on", "চলে যাবেন")} ${u.tenant_leaves}`}
          </div>
        </div>
        <span className={`pay p-${u.pay_status}`}>{L.pay[u.pay_status]}</span>
      </div>
      <div>
        {t("Rent for", "ভাড়া")} <b>{month}</b>: {money(u.pay_paid)} / {money(u.pay_due)}
      </div>
      <div className="row gap">
        {u.pay_status !== "paid" && (
          <button className="btn primary small" disabled={a.busy} onClick={() => pay(String(u.pay_due))}>
            ✅ {t("Got full rent", "পুরো ভাড়া পেয়েছি")}
          </button>
        )}
        <input className="narrow" type="number" min="0" placeholder={t("Amount", "টাকা")} value={part} onChange={(e) => setPart(e.target.value)} />
        <select className="narrow" value={method} onChange={(e) => setMethod(e.target.value)}>
          {Object.entries(L.methods).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
        <button className="btn ghost small" disabled={a.busy || part.trim() === ""} onClick={() => pay(part)}>
          {t("Save amount", "টাকা সেভ")}
        </button>
        {u.pay_status !== "unpaid" && (
          <button className="btn ghost small" disabled={a.busy} onClick={() => pay("0")}>
            ↩ {t("Mark not paid", "বাকি করুন")}
          </button>
        )}
      </div>
      {leaving ? (
        <div className="row gap">
          <label className="inline">
            {t("Move-out day", "যেদিন চলে যাবেন")} <input type="date" value={leaveOn} onChange={(e) => setLeaveOn(e.target.value)} />
          </label>
          <button className="btn danger small" disabled={a.busy} onClick={() => a.run(async () => (await post(`/admin/tenancies/${u.tenancy_id}/end`, { end_date: leaveOn }), setLeaving(false), onChange()))}>
            {t("Confirm", "নিশ্চিত করুন")}
          </button>
          <button className="btn ghost small" onClick={() => setLeaving(false)}>
            {t("Cancel", "বাতিল")}
          </button>
          <small className="muted">{t("From that day the flat is vacant and goes into the next morning's post.", "সেদিন থেকে ফ্ল্যাট খালি দেখাবে আর পরদিন সকালের পোস্টে যাবে।")}</small>
        </div>
      ) : (
        <button className="btn danger ghost small" onClick={() => setLeaving(true)}>
          🚪 {t("Tenant is leaving", "ভাড়াটিয়া চলে যাচ্ছেন")}
        </button>
      )}
      <ErrorBox error={a.error} />
    </div>
  );
}

function AddTenant({ u, onDone }: { u: any; onDone: () => void }) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [f, setF] = useState({ tenant_name: "", tenant_phone: "", start_date: dhakaToday(), monthly_rent: u.monthly_rent ? String(Number(u.monthly_rent)) : "", advance_paid: "", note: "" });
  const a = useAction();
  const set = (k: keyof typeof f) => (e: any) => setF({ ...f, [k]: e.target.value });
  if (!open)
    return (
      <button className="btn primary small" onClick={() => setOpen(true)}>
        + {t("Add tenant (moved in)", "ভাড়াটিয়া যোগ করুন (উঠেছেন)")}
      </button>
    );
  return (
    <form
      className="box stack"
      onSubmit={(e) => {
        e.preventDefault();
        a.run(async () => (await post(`/admin/units/${u.id}/tenancy`, { ...f, monthly_rent: amount(f.monthly_rent), advance_paid: amount(f.advance_paid) }), onDone()));
      }}
    >
      <b>{t("New tenant", "নতুন ভাড়াটিয়া")}</b>
      <div className="row gap">
        <label>
          {t("Name", "নাম")}
          <input value={f.tenant_name} onChange={set("tenant_name")} required />
        </label>
        <label>
          {t("Phone", "ফোন")}
          <input value={f.tenant_phone} onChange={set("tenant_phone")} inputMode="tel" />
        </label>
      </div>
      <div className="row gap">
        <label>
          {t("Moved in on", "যেদিন উঠেছেন")}
          <input type="date" value={f.start_date} onChange={set("start_date")} required />
        </label>
        <label>
          {t("Monthly rent (agreed)", "মাসিক ভাড়া (চুক্তি)")}
          <input type="number" min="1" value={f.monthly_rent} onChange={set("monthly_rent")} required />
        </label>
        <label>
          {t("Advance paid", "অগ্রিম দিয়েছেন")}
          <input type="number" min="0" value={f.advance_paid} onChange={set("advance_paid")} />
        </label>
      </div>
      <label>
        {t("Note", "নোট")}
        <input value={f.note} onChange={set("note")} />
      </label>
      <ErrorBox error={a.error} />
      <div className="row gap">
        <button className="btn primary small" disabled={a.busy}>
          {t("Save — flat is rented", "সেভ — ফ্ল্যাট ভাড়া হয়েছে")}
        </button>
        <button type="button" className="btn ghost small" onClick={() => setOpen(false)}>
          {t("Cancel", "বাতিল")}
        </button>
      </div>
    </form>
  );
}

function StaysBox({ u, onChange }: { u: any; onChange: () => void }) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const stays = useLoad(() => get(`/admin/units/${u.id}/stays`), [u.id]);
  const [open, setOpen] = useState(false);
  const [f, setF] = useState({ guest_name: "", guest_phone: "", check_in: dhakaToday(), days: "1", daily_rate: u.daily_rent ? String(Number(u.daily_rent)) : "", amount_paid: "", method: "cash", note: "" });
  const a = useAction();
  const set = (k: keyof typeof f) => (e: any) => setF({ ...f, [k]: e.target.value });
  const reload = () => (stays.reload(), onChange());
  const total = Number(f.daily_rate || 0) * Number(f.days || 0);
  return (
    <div className="box stack">
      <b>🛎️ {t("Day-by-day stays", "দৈনিক ভাড়া (গেস্ট)")}</b>
      <Loaded state={stays}>
        {(rows: any[]) =>
          rows.filter((s) => s.status === "booked").length === 0 ? (
            <small className="muted">{t("No stays booked.", "কোনো বুকিং নেই।")}</small>
          ) : (
            <div className="list">
              {rows
                .filter((s) => s.status === "booked")
                .map((s) => {
                  const paid = Number(s.amount_paid) >= Number(s.total_amount);
                  return (
                    <div key={s.id} className="row between stay-row">
                      <span>
                        <b>{s.guest_name}</b> {s.guest_phone && <a href={`tel:${s.guest_phone}`}>{s.guest_phone}</a>} · {s.check_in} → {s.check_out} · {money(s.total_amount)}
                      </span>
                      <span className="row gap">
                        <span className={`pay p-${paid ? "paid" : Number(s.amount_paid) > 0 ? "partial" : "unpaid"}`}>{paid ? L.pay.paid : `${money(s.amount_paid)} ${t("paid", "পেয়েছি")}`}</span>
                        {!paid && (
                          <button className="btn ghost small" disabled={a.busy} onClick={() => a.run(async () => (await patch(`/admin/stays/${s.id}`, { amount_paid: s.total_amount, method: "cash" }), reload()))}>
                            ✅ {t("Paid", "পেইড")}
                          </button>
                        )}
                        <button className="btn danger ghost small" disabled={a.busy} onClick={() => confirm(t("Cancel this stay?", "এই বুকিং বাতিল করবেন?")) && a.run(async () => (await patch(`/admin/stays/${s.id}`, { status: "cancelled" }), reload()))}>
                          ✖
                        </button>
                      </span>
                    </div>
                  );
                })}
            </div>
          )
        }
      </Loaded>
      {open ? (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault();
            a.run(async () => {
              await post(`/admin/units/${u.id}/stays`, { ...f, days: Number(f.days), daily_rate: amount(f.daily_rate), amount_paid: amount(f.amount_paid) });
              setOpen(false);
              setF({ ...f, guest_name: "", guest_phone: "", amount_paid: "", note: "" });
              reload();
            });
          }}
        >
          <div className="row gap">
            <label>
              {t("Guest name", "গেস্টের নাম")}
              <input value={f.guest_name} onChange={set("guest_name")} required />
            </label>
            <label>
              {t("Phone", "ফোন")}
              <input value={f.guest_phone} onChange={set("guest_phone")} inputMode="tel" />
            </label>
          </div>
          <div className="row gap">
            <label>
              {t("Check-in", "চেক-ইন")}
              <input type="date" value={f.check_in} onChange={set("check_in")} required />
            </label>
            <label>
              {t("Days", "কত দিন")}
              <input type="number" min="1" max="365" value={f.days} onChange={set("days")} required />
            </label>
            <label>
              {t("Rate per day", "প্রতিদিনের ভাড়া")}
              <input type="number" min="1" value={f.daily_rate} onChange={set("daily_rate")} required />
            </label>
            <label>
              {t("Paid now", "এখন পেয়েছি")}
              <input type="number" min="0" value={f.amount_paid} onChange={set("amount_paid")} placeholder={String(total || "")} />
            </label>
          </div>
          <div className="muted">
            {t("Bill", "বিল")}: <b>{money(total)}</b>
          </div>
          <ErrorBox error={a.error} />
          <div className="row gap">
            <button className="btn primary small" disabled={a.busy}>
              {t("Book", "বুক করুন")}
            </button>
            <button type="button" className="btn ghost small" onClick={() => setOpen(false)}>
              {t("Cancel", "বাতিল")}
            </button>
          </div>
        </form>
      ) : (
        <button className="btn ghost small" onClick={() => setOpen(true)}>
          + {t("Book days", "দিন হিসেবে বুক করুন")}
        </button>
      )}
      {!open && <ErrorBox error={a.error} />}
    </div>
  );
}

function UnitForm({
  propertyId,
  floors,
  initial,
  defaultFloor,
  onSaved,
  onCancel,
  onDeleted,
}: {
  propertyId: string;
  floors: number;
  initial?: any;
  defaultFloor?: number;
  onSaved: (u: any) => void;
  onCancel: () => void;
  onDeleted?: () => void;
}) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const { types, tenants } = useRentLabels();
  const num = (v: any) => (v === null || v === undefined ? "" : String(Number(v)));
  const [f, setF] = useState({
    floor: String(initial?.floor ?? defaultFloor ?? 1),
    label: initial?.label || "",
    unit_type: initial?.unit_type || "flat",
    tenant_type: initial?.tenant_type || "any",
    bedrooms: String(initial?.bedrooms ?? 2),
    bathrooms: String(initial?.bathrooms ?? 1),
    size_sqft: initial?.size_sqft ? String(initial.size_sqft) : "",
    rent_basis: initial?.rent_basis || "monthly",
    monthly_rent: num(initial?.monthly_rent),
    daily_rent: num(initial?.daily_rent),
    advance_amount: num(initial?.advance_amount),
    available_from: initial?.available_from || "",
    description: initial?.description || "",
  });
  const [photos, setPhotos] = useState<string[]>(initial?.photo_urls || []);
  const [autoPost, setAutoPost] = useState<boolean>(initial?.auto_post ?? true);
  const a = useAction();
  const set = (k: keyof typeof f) => (e: any) => setF({ ...f, [k]: e.target.value });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    a.run(async () => {
      const body = {
        ...f,
        floor: Number(f.floor),
        bedrooms: Number(f.bedrooms || 0),
        bathrooms: Number(f.bathrooms || 0),
        size_sqft: f.size_sqft ? Number(f.size_sqft) : null,
        monthly_rent: f.rent_basis === "daily" ? null : amount(f.monthly_rent),
        daily_rent: f.rent_basis === "monthly" ? null : amount(f.daily_rent),
        advance_amount: amount(f.advance_amount),
        available_from: f.available_from || null,
        photo_urls: photos,
        auto_post: autoPost,
      };
      onSaved(initial ? await patch(`/admin/units/${initial.id}`, body) : await post(`/admin/properties/${propertyId}/units`, body));
    });
  };
  return (
    <form className="stack" onSubmit={submit}>
      <h3>{initial ? t("Edit flat", "ফ্ল্যাট সম্পাদনা") : t("New flat / room", "নতুন ফ্ল্যাট / রুম")}</h3>
      <div className="row gap">
        <label>
          {t("Floor", "তলা")}
          <select value={f.floor} onChange={set("floor")}>
            {Array.from({ length: floors + 1 }, (_, i) => (
              <option key={i} value={i}>
                {L.floorName(i)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("Flat no.", "ফ্ল্যাট নং")}
          <input value={f.label} onChange={set("label")} placeholder="4A" maxLength={30} required />
        </label>
        <label>
          {t("Type", "ধরন")}
          <select value={f.unit_type} onChange={set("unit_type")}>
            {Object.entries(types).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("For", "কার জন্য")}
          <select value={f.tenant_type} onChange={set("tenant_type")}>
            {Object.entries(tenants).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="row gap">
        <label>
          {t("Bedrooms", "বেডরুম")}
          <input type="number" min="0" value={f.bedrooms} onChange={set("bedrooms")} />
        </label>
        <label>
          {t("Bathrooms", "বাথরুম")}
          <input type="number" min="0" value={f.bathrooms} onChange={set("bathrooms")} />
        </label>
        <label>
          {t("Size (sq ft)", "আয়তন (বর্গফুট)")}
          <input type="number" min="1" value={f.size_sqft} onChange={set("size_sqft")} />
        </label>
      </div>
      <div className="row gap">
        <label>
          {t("Rented by", "ভাড়ার ধরন")}
          <select value={f.rent_basis} onChange={set("rent_basis")}>
            {Object.entries(L.basis).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
        {f.rent_basis !== "daily" && (
          <label>
            {t("Monthly rent", "মাসিক ভাড়া")}
            <input type="number" min="1" value={f.monthly_rent} onChange={set("monthly_rent")} required />
          </label>
        )}
        {f.rent_basis !== "monthly" && (
          <label>
            {t("Rent per day", "দৈনিক ভাড়া")}
            <input type="number" min="1" value={f.daily_rent} onChange={set("daily_rent")} required />
          </label>
        )}
        <label>
          {t("Advance", "অগ্রিম")}
          <input type="number" min="0" value={f.advance_amount} onChange={set("advance_amount")} />
        </label>
      </div>
      <label>
        {t("Available from (empty = now)", "কবে থেকে খালি (খালি রাখলে = এখনই)")}
        <input type="date" value={f.available_from} onChange={set("available_from")} />
      </label>
      <label>
        {t("Description (goes into the post)", "বিবরণ (পোস্টে যাবে)")}
        <textarea rows={2} value={f.description} onChange={set("description")} placeholder={t("e.g. south-facing, gas line, lift", "যেমন দক্ষিণমুখী, গ্যাস লাইন, লিফট")} />
      </label>
      <div>
        <b>{t("Photos of this flat (first one is used in posts)", "এই ফ্ল্যাটের ছবি (প্রথমটা পোস্টে যাবে)")}</b>
        <PhotoPicker value={photos} onChange={setPhotos} max={10} />
      </div>
      <label className="radio">
        <input type="checkbox" checked={autoPost} onChange={(e) => setAutoPost(e.target.checked)} /> {t("Include in the daily vacancy post when vacant", "খালি থাকলে প্রতিদিনের পোস্টে দিন")}
      </label>
      <ErrorBox error={a.error} />
      <div className="row gap">
        <button className="btn primary" disabled={a.busy}>
          {t("Save", "সেভ করুন")}
        </button>
        <button type="button" className="btn ghost" onClick={onCancel}>
          {t("Cancel", "বাতিল")}
        </button>
        {initial && onDeleted && (
          <button
            type="button"
            className="btn danger ghost"
            disabled={a.busy}
            onClick={() => confirm(t("Delete this flat?", "এই ফ্ল্যাট মুছে ফেলবেন?")) && a.run(async () => (await del(`/admin/units/${initial.id}`), onDeleted()))}
          >
            🗑 {t("Delete", "মুছুন")}
          </button>
        )}
      </div>
    </form>
  );
}

function BulkForm({ propertyId, floors, onDone, onCancel }: { propertyId: string; floors: number; onDone: () => void; onCancel: () => void }) {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const { types } = useRentLabels();
  const [f, setF] = useState({ floor_from: "1", floor_to: String(floors), per_floor: "2", unit_type: "flat", bedrooms: "2", bathrooms: "1", rent_basis: "monthly", monthly_rent: "", daily_rent: "", advance_amount: "" });
  const a = useAction();
  const set = (k: keyof typeof f) => (e: any) => setF({ ...f, [k]: e.target.value });
  const preview = useMemo(() => {
    const out: string[] = [];
    for (let fl = Number(f.floor_from); fl <= Number(f.floor_to) && out.length < 400; fl++)
      for (let i = 0; i < Math.min(26, Number(f.per_floor)); i++) out.push(`${fl === 0 ? "G" : fl}${String.fromCharCode(65 + i)}`);
    return out;
  }, [f.floor_from, f.floor_to, f.per_floor]);
  return (
    <form
      className="stack"
      onSubmit={(e) => {
        e.preventDefault();
        a.run(async () => {
          await post(`/admin/properties/${propertyId}/units/bulk`, {
            ...f,
            floor_from: Number(f.floor_from),
            floor_to: Number(f.floor_to),
            per_floor: Number(f.per_floor),
            bedrooms: Number(f.bedrooms || 0),
            bathrooms: Number(f.bathrooms || 0),
            monthly_rent: f.rent_basis === "daily" ? null : amount(f.monthly_rent),
            daily_rent: f.rent_basis === "monthly" ? null : amount(f.daily_rent),
            advance_amount: amount(f.advance_amount),
          });
          onDone();
        });
      }}
    >
      <h3>⚡ {t("Quick setup: add many flats at once", "দ্রুত সেটআপ: একবারে অনেক ফ্ল্যাট")}</h3>
      <div className="row gap">
        <label>
          {t("From floor", "যে তলা থেকে")}
          <select value={f.floor_from} onChange={set("floor_from")}>
            {Array.from({ length: floors + 1 }, (_, i) => (
              <option key={i} value={i}>
                {L.floorName(i)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("To floor", "যে তলা পর্যন্ত")}
          <select value={f.floor_to} onChange={set("floor_to")}>
            {Array.from({ length: floors + 1 }, (_, i) => (
              <option key={i} value={i}>
                {L.floorName(i)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("Flats per floor", "প্রতি তলায় ফ্ল্যাট")}
          <input type="number" min="1" max="26" value={f.per_floor} onChange={set("per_floor")} />
        </label>
        <label>
          {t("Type", "ধরন")}
          <select value={f.unit_type} onChange={set("unit_type")}>
            {Object.entries(types).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
      </div>
      <div className="row gap">
        <label>
          {t("Bedrooms", "বেডরুম")}
          <input type="number" min="0" value={f.bedrooms} onChange={set("bedrooms")} />
        </label>
        <label>
          {t("Bathrooms", "বাথরুম")}
          <input type="number" min="0" value={f.bathrooms} onChange={set("bathrooms")} />
        </label>
        <label>
          {t("Rented by", "ভাড়ার ধরন")}
          <select value={f.rent_basis} onChange={set("rent_basis")}>
            {Object.entries(L.basis).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
        {f.rent_basis !== "daily" && (
          <label>
            {t("Monthly rent", "মাসিক ভাড়া")}
            <input type="number" min="1" value={f.monthly_rent} onChange={set("monthly_rent")} required />
          </label>
        )}
        {f.rent_basis !== "monthly" && (
          <label>
            {t("Rent per day", "দৈনিক ভাড়া")}
            <input type="number" min="1" value={f.daily_rent} onChange={set("daily_rent")} required />
          </label>
        )}
        <label>
          {t("Advance", "অগ্রিম")}
          <input type="number" min="0" value={f.advance_amount} onChange={set("advance_amount")} />
        </label>
      </div>
      <small className="muted">
        {t("Will add", "যোগ হবে")} ({preview.length}): {preview.slice(0, 40).join(", ")}
        {preview.length > 40 ? " …" : ""} · {t("existing numbers are skipped; edit each flat later.", "আগে থেকে থাকা নম্বর বাদ যাবে; পরে প্রতিটা আলাদা করে ঠিক করা যাবে।")}
      </small>
      <ErrorBox error={a.error} />
      <div className="row gap">
        <button className="btn primary" disabled={a.busy}>
          {t("Add flats", "ফ্ল্যাট যোগ করুন")}
        </button>
        <button type="button" className="btn ghost" onClick={onCancel}>
          {t("Cancel", "বাতিল")}
        </button>
      </div>
    </form>
  );
}

// ---------- Rent roll: who paid this month ----------

export function RentRoll() {
  const { t } = useI18n();
  const L = usePropertyLabels();
  const [month, setMonth] = useState(thisMonth());
  const [pid, setPid] = useState("");
  const buildings = useLoad(() => get("/admin/properties"));
  const roll = useLoad(() => get(`/admin/rent-roll${qs({ month, property_id: pid })}`), [month, pid]);
  const a = useAction();
  const pay = (r: any, amount_paid: string) => a.run(async () => (await put(`/admin/tenancies/${r.tenancy_id}/payments/${month}`, { amount_paid, method: r.method || "cash" }), roll.reload()));
  return (
    <section>
      <Link to="/buildings" className="muted">
        ‹ {t("Buildings", "বাড়ি ও ফ্ল্যাট")}
      </Link>
      <h2>💰 {t("Rent roll", "ভাড়ার হিসাব")}</h2>
      <div className="row gap">
        <label className="inline">
          {t("Month", "মাস")} <input type="month" value={month} onChange={(e) => setMonth(e.target.value || thisMonth())} />
        </label>
        <label className="inline">
          {t("Building", "বিল্ডিং")}
          <select value={pid} onChange={(e) => setPid(e.target.value)}>
            <option value="">{t("All", "সব")}</option>
            {(buildings.data || []).map((b: any) => (
              <option key={b.id} value={b.id}>
                {b.name}
              </option>
            ))}
          </select>
        </label>
      </div>
      <ErrorBox error={a.error} />
      <Loaded state={roll}>
        {(d: any) => (
          <>
            <div className="stats">
              <div className="stat">
                <small>{t("Rent due", "মোট পাওনা")}</small>
                <b>{money(d.total_due)}</b>
              </div>
              <div className="stat good">
                <small>{t("Collected", "আদায় হয়েছে")}</small>
                <b>{money(d.total_paid)}</b>
              </div>
              <div className="stat">
                <small>
                  {L.pay.paid} / {L.pay.partial} / {L.pay.unpaid}
                </small>
                <b>
                  {d.paid} / {d.partial} / {d.unpaid}
                </b>
              </div>
              <div className="stat">
                <small>{t("Day stays (collected / billed)", "দৈনিক ভাড়া (আদায় / বিল)")}</small>
                <b>
                  {money(d.stays_paid)} / {money(d.stays_total)}
                </b>
              </div>
            </div>
            {d.rows.length === 0 ? (
              <Empty>{t("No tenants this month.", "এই মাসে কোনো ভাড়াটিয়া নেই।")}</Empty>
            ) : (
              <div className="table-wrap">
                <table>
                  <thead>
                    <tr>
                      <th>{t("Flat", "ফ্ল্যাট")}</th>
                      <th>{t("Tenant", "ভাড়াটিয়া")}</th>
                      <th>{t("Due", "পাওনা")}</th>
                      <th>{t("Paid", "পেয়েছি")}</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    {d.rows.map((r: any) => (
                      <tr key={r.tenancy_id}>
                        <td>
                          <Link to={`/buildings/${r.property_id}`}>{r.property_name}</Link> · {L.floorName(r.floor)} · <b>{r.label}</b>
                        </td>
                        <td>
                          {r.tenant_name} {r.tenant_phone && <a href={`tel:${r.tenant_phone}`}>📞</a>}
                        </td>
                        <td>{money(r.amount_due)}</td>
                        <td>
                          {money(r.amount_paid)} <span className={`pay p-${r.status}`}>{L.pay[r.status]}</span>
                          {r.method && Number(r.amount_paid) > 0 && <small className="muted"> · {L.methods[r.method]}</small>}
                        </td>
                        <td className="row gap">
                          {r.status !== "paid" ? (
                            <button className="btn primary small" disabled={a.busy} onClick={() => pay(r, String(r.amount_due))}>
                              ✅ {t("Paid", "পেইড")}
                            </button>
                          ) : (
                            <button className="btn ghost small" disabled={a.busy} onClick={() => pay(r, "0")}>
                              ↩
                            </button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            {d.stays.length > 0 && (
              <>
                <h3>🛎️ {t("Day stays this month", "এই মাসের দৈনিক ভাড়া")}</h3>
                <div className="list">
                  {d.stays.map((s: any) => (
                    <div key={s.id} className="item">
                      <b>{s.guest_name}</b> · {s.property_name} {s.label} · {s.check_in} → {s.check_out} · {money(s.amount_paid)} / {money(s.total_amount)}
                    </div>
                  ))}
                </div>
              </>
            )}
          </>
        )}
      </Loaded>
    </section>
  );
}
