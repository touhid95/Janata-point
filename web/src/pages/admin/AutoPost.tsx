// UC-30: the daily vacancy post. Vacant flats are posted to the Facebook Page automatically every
// morning. Meta removed the Groups API in April 2024, so for groups the post is made ready here and
// the admin shares it with one tap (the caption is copied for pasting; Facebook drops pre-filled text).
import { FormEvent, useState } from "react";
import { Link } from "react-router-dom";
import { del, fileUrl, get, patch, post, qs } from "../../api";
import { useI18n } from "../../i18n";
import { Empty, ErrorBox, Loaded, useAction, useLoad, when } from "../../ui";

async function copyText(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return ok;
  }
}

/** The phone's share sheet with the picture (pick Facebook → a group). Returns false if the
 *  browser cannot share files (desktop), so the caller can open the group link instead. */
async function sharePicture(p: any): Promise<boolean> {
  const nav: any = navigator;
  if (!p.image_url || !nav.canShare) return false;
  try {
    const blob = await fetch(fileUrl(p.image_url)).then((r) => r.blob());
    const file = new File([blob], "to-let.jpg", { type: blob.type || "image/jpeg" });
    if (!nav.canShare({ files: [file] })) return false;
    await nav.share({ files: [file], text: p.caption });
    return true;
  } catch (e: any) {
    return e?.name === "AbortError"; // the user closed the sheet: do not also open the link
  }
}

export function AutoPost() {
  const { t } = useI18n();
  const settings = useLoad(() => get("/admin/vacancy/settings"));
  return (
    <section>
      <Link to="/buildings" className="muted">
        ‹ {t("Buildings", "বাড়ি ও ফ্ল্যাট")}
      </Link>
      <h2>📣 {t("Daily vacancy post", "প্রতিদিনের টু-লেট পোস্ট")}</h2>
      <div className="card warn">
        {t(
          "Every morning the vacant flats are posted to your Facebook Page automatically. Facebook no longer lets apps post in groups (since April 2024), so each group gets the ready post below: tap Share, choose the group, paste the text (already copied) and post.",
          "প্রতিদিন সকালে খালি ফ্ল্যাটগুলো আপনার ফেসবুক পেজে নিজে থেকেই পোস্ট হবে। ফেসবুক ২০২৪ সালের এপ্রিল থেকে অ্যাপ দিয়ে গ্রুপে পোস্ট বন্ধ করে দিয়েছে, তাই প্রতিটা গ্রুপের জন্য নিচে পোস্ট রেডি থাকবে: 'শেয়ার' চাপুন, গ্রুপ বাছুন, টেক্সট পেস্ট করুন (আগেই কপি হয়ে যায়) আর পোস্ট করুন।"
        )}
      </div>
      <FacebookCard onChange={settings.reload} />
      <Loaded state={settings}>{(s: any) => <SettingsCard s={s} onSaved={settings.reload} />}</Loaded>
      <TodayPosts onRun={settings.reload} />
      <Groups onChange={settings.reload} />
    </section>
  );
}

/** "Log in with Facebook" to connect the Page the posts go to (no token pasting). */
function FacebookCard({ onChange }: { onChange: () => void }) {
  const { t } = useI18n();
  const conn = useLoad(() => get("/admin/facebook/connection?check=true"));
  const a = useAction();
  const params = new URLSearchParams(window.location.search);
  const result = params.get("fb");
  const msg = params.get("msg");
  const login = () => a.run(async () => (window.location.href = (await post("/admin/facebook/oauth/start")).url));
  const reload = () => (conn.reload(), onChange());
  return (
    <div className="card stack">
      <h3>🔗 {t("Facebook Page", "ফেসবুক পেজ")}</h3>
      {result === "connected" && <div className="ok">✓ {t("Page connected.", "পেজ যুক্ত হয়েছে।")}</div>}
      {result === "error" && <div className="error">{t("Facebook login failed", "ফেসবুক লগইন হয়নি")}: {msg}</div>}
      <Loaded state={conn}>
        {(c: any) => (
          <>
            {c.source === "login" && (
              <div className="row between">
                <span>
                  ✅ <b>{c.page_name}</b>{" "}
                  <small className="muted">
                    ({t("connected by", "যুক্ত করেছেন")} {c.fb_user_name || "—"}, {when(c.connected_at)})
                  </small>
                </span>
                {c.token_ok === false && <span className="error">{t("Facebook refused the token", "ফেসবুক টোকেন নিচ্ছে না")}: {c.token_error}</span>}
                {c.token_ok === true && <span className="ok">✓ {t("working", "কাজ করছে")}</span>}
              </div>
            )}
            {c.source === "env" && <div className="muted">{t("Using the Page token set on the server (FB_PAGE_ACCESS_TOKEN).", "সার্ভারে দেওয়া পেজ টোকেন (FB_PAGE_ACCESS_TOKEN) ব্যবহার হচ্ছে।")}</div>}
            {c.source === "none" && <div className="error">{t("No Facebook Page connected: posts are only saved here (dry run).", "কোনো ফেসবুক পেজ যুক্ত নেই: পোস্ট শুধু এখানে জমা থাকছে (ড্রাই-রান)।")}</div>}
            {c.pending_pages.length > 0 && (
              <div className="box stack">
                <b>{t("Choose the Page for to-let posts", "টু-লেট পোস্টের জন্য পেজ বাছুন")}</b>
                {c.pending_pages.map((p: any) => (
                  <div key={p.page_id} className="row between">
                    <span>📄 {p.page_name}</span>
                    <button className="btn primary small" disabled={a.busy} onClick={() => a.run(async () => (await post(`/admin/facebook/pages/${p.page_id}/connect`), reload()))}>
                      {t("Use this Page", "এই পেজ নিন")}
                    </button>
                  </div>
                ))}
              </div>
            )}
            {c.app_ready ? (
              <div className="row gap">
                <button className="btn primary" disabled={a.busy} onClick={login}>
                  f {c.source === "login" ? t("Connect another Page", "অন্য পেজ যুক্ত করুন") : t("Log in with Facebook and connect a Page", "ফেসবুকে লগইন করে পেজ যুক্ত করুন")}
                </button>
                {c.source === "login" && (
                  <button className="btn danger ghost small" disabled={a.busy} onClick={() => confirm(t("Disconnect this Page?", "এই পেজ বিচ্ছিন্ন করবেন?")) && a.run(async () => (await del("/admin/facebook/connection"), reload()))}>
                    {t("Disconnect", "বিচ্ছিন্ন করুন")}
                  </button>
                )}
              </div>
            ) : (
              <small className="muted">
                {t("Facebook login is not set up on the server yet (FB_APP_ID, FB_APP_SECRET, PUBLIC_BASE_URL).", "সার্ভারে এখনো ফেসবুক লগইন সেটআপ হয়নি (FB_APP_ID, FB_APP_SECRET, PUBLIC_BASE_URL)।")}
              </small>
            )}
          </>
        )}
      </Loaded>
      <ErrorBox error={a.error} />
    </div>
  );
}

function SettingsCard({ s, onSaved }: { s: any; onSaved: () => void }) {
  const { t } = useI18n();
  const [f, setF] = useState({
    enabled: s.enabled,
    post_time: String(s.post_time).slice(0, 5),
    post_mode: s.post_mode,
    post_to_page: s.post_to_page,
    include_daily: s.include_daily,
    footer: s.footer,
    hashtags: s.hashtags,
  });
  const [saved, setSaved] = useState(false);
  const a = useAction();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    setSaved(false);
    a.run(async () => (await patch("/admin/vacancy/settings", f), setSaved(true), onSaved()));
  };
  return (
    <form className="card stack" onSubmit={submit}>
      <label className="radio big-check">
        <input type="checkbox" checked={f.enabled} onChange={(e) => setF({ ...f, enabled: e.target.checked })} />
        <b>{t("Post every day automatically", "প্রতিদিন নিজে থেকে পোস্ট করুন")}</b>
      </label>
      <div className="row gap">
        <label>
          {t("Time (Bangladesh)", "সময় (বাংলাদেশ)")}
          <input type="time" value={f.post_time} onChange={(e) => setF({ ...f, post_time: e.target.value })} required />
        </label>
        <label>
          {t("When several flats are vacant", "একাধিক ফ্ল্যাট খালি থাকলে")}
          <select value={f.post_mode} onChange={(e) => setF({ ...f, post_mode: e.target.value })}>
            <option value="per_unit">{t("One post per flat", "প্রতি ফ্ল্যাটে আলাদা পোস্ট")}</option>
            <option value="per_building">{t("One post per building (all vacant flats)", "প্রতি বিল্ডিংয়ে একটা পোস্ট (সব খালি ফ্ল্যাট)")}</option>
          </select>
        </label>
      </div>
      <label className="radio">
        <input type="checkbox" checked={f.post_to_page} onChange={(e) => setF({ ...f, post_to_page: e.target.checked })} /> {t("Publish on the Facebook Page", "ফেসবুক পেজে পাবলিশ করুন")}
      </label>
      <label className="radio">
        <input type="checkbox" checked={f.include_daily} onChange={(e) => setF({ ...f, include_daily: e.target.checked })} /> {t("Include rooms rented per day (with the day rate)", "দৈনিক ভাড়ার রুমও দিন (দৈনিক রেট সহ)")}
      </label>
      <label>
        {t("Last line of every post (optional)", "প্রতিটা পোস্টের শেষ লাইন (ইচ্ছামতো)")}
        <input value={f.footer} onChange={(e) => setF({ ...f, footer: e.target.value })} placeholder={t("e.g. Janata Service Point — no broker fee", "যেমন জনতা সার্ভিস পয়েন্ট — কোনো দালাল ফি নেই")} />
      </label>
      <label>
        {t("Hashtags", "হ্যাশট্যাগ")}
        <input value={f.hashtags} onChange={(e) => setF({ ...f, hashtags: e.target.value })} />
      </label>
      {s.page_connected && !s.pictures_public && (
        <div className="error">{t("PUBLIC_BASE_URL is not set: Facebook cannot load the picture, so Page posts go out as text only.", "PUBLIC_BASE_URL সেট করা নেই: ফেসবুক ছবি আনতে পারবে না, তাই পেজে শুধু টেক্সট যাবে।")}</div>
      )}
      <small className="muted">
        {t("Last automatic run", "শেষ অটো পোস্ট")}: {s.last_run_on || "—"} · {t("Active groups", "সক্রিয় গ্রুপ")}: {s.active_groups}
      </small>
      <ErrorBox error={a.error} />
      <div className="row gap">
        <button className="btn primary" disabled={a.busy}>
          {t("Save", "সেভ করুন")}
        </button>
        {saved && <span className="ok">✓ {t("Saved", "সেভ হয়েছে")}</span>}
      </div>
    </form>
  );
}

function TodayPosts({ onRun }: { onRun: () => void }) {
  const { t } = useI18n();
  const [date, setDate] = useState("");
  const posts = useLoad(() => get(`/admin/vacancy/posts${qs({ date })}`), [date]);
  const [drafts, setDrafts] = useState<any[] | null>(null);
  const a = useAction();
  return (
    <div className="card stack">
      <div className="row between">
        <h3>{t("Posts", "পোস্ট")}</h3>
        <div className="row gap">
          <button className="btn ghost small" disabled={a.busy} onClick={() => a.run(async () => setDrafts(await get("/admin/vacancy/preview")))}>
            👀 {t("Preview today", "আজ কী যাবে দেখুন")}
          </button>
          <button
            className="btn primary small"
            disabled={a.busy}
            onClick={() =>
              confirm(t("Make today's posts now (and publish to the Page)?", "আজকের পোস্ট এখনই তৈরি করবেন (আর পেজে পাবলিশ)?")) &&
              a.run(async () => {
                const r = await post("/admin/vacancy/run");
                setDrafts(null);
                setDate("");
                posts.setData(r);
                onRun();
              })
            }
          >
            🚀 {t("Post now", "এখনই পোস্ট করুন")}
          </button>
        </div>
      </div>
      {a.busy && <small className="muted">{t("Working… making pictures can take a little while.", "কাজ চলছে… ছবি বানাতে একটু সময় লাগে।")}</small>}
      <ErrorBox error={a.error} />
      {drafts && (
        <div className="box stack">
          <b>
            {t("Preview", "প্রিভিউ")} ({drafts.length})
          </b>
          {drafts.length === 0 ? (
            <small className="muted">{t("No vacant flat has auto-post on.", "অটো পোস্ট চালু এমন কোনো খালি ফ্ল্যাট নেই।")}</small>
          ) : (
            drafts.map((d, i) => (
              <div key={i} className="pre post-caption">
                {d.caption}
              </div>
            ))
          )}
          <button className="btn ghost small" onClick={() => setDrafts(null)}>
            {t("Close", "বন্ধ")}
          </button>
        </div>
      )}
      <Loaded state={posts}>
        {(d: any) => (
          <>
            <label className="inline">
              {t("Day", "দিন")}
              <select value={date || d.date} onChange={(e) => setDate(e.target.value)}>
                {[d.date, ...d.days.filter((x: string) => x !== d.date)].map((x: string) => (
                  <option key={x} value={x}>
                    {x}
                  </option>
                ))}
              </select>
            </label>
            {d.posts.length === 0 ? (
              <Empty>{t("No posts on this day yet.", "এই দিনে এখনো কোনো পোস্ট হয়নি।")}</Empty>
            ) : (
              d.posts.map((p: any) => <PostCard key={p.id} p={p} onChange={posts.reload} />)
            )}
          </>
        )}
      </Loaded>
    </div>
  );
}

function PostCard({ p, onChange }: { p: any; onChange: () => void }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const a = useAction();
  const pageLabel: Record<string, string> = {
    published: t("Posted on the Page", "পেজে পোস্ট হয়েছে"),
    dry_run: t("Dry run (no Page connected)", "ড্রাই-রান (পেজ যুক্ত নেই)"),
    failed: t("Page post failed", "পেজে পোস্ট ব্যর্থ"),
    skipped: t("Not sent to the Page", "পেজে পাঠানো হয়নি"),
    pending: t("Working…", "চলছে…"),
  };
  const setShare = (id: string, status: string) => a.run(async () => (await post(`/admin/vacancy/shares/${id}`, { status }), onChange()));
  const share = async (s: any) => {
    await copyText(p.caption);
    setCopied(true);
    const sheet = await sharePicture(p);
    if (!sheet) window.open(s.group_url, "_blank", "noopener");
  };
  const done = p.shares.filter((s: any) => s.status === "shared").length;
  return (
    <div className="post-card">
      {p.image_url && <img src={fileUrl(p.image_url)} alt="" />}
      <div className="stack">
        <div className="row between">
          <b>{p.property_name || "—"}</b>
          <span className={`badge ps-${p.page_status}`}>{pageLabel[p.page_status] || p.page_status}</span>
        </div>
        {p.page_status === "published" && p.fb_post_id && (
          <a href={`https://www.facebook.com/${p.fb_post_id}`} target="_blank" rel="noreferrer">
            {t("Open the Page post", "পেজের পোস্ট দেখুন")} ↗
          </a>
        )}
        {p.error && <div className="error">{p.error}</div>}
        <div className="pre post-caption">{p.caption}</div>
        <div className="row gap">
          <button className="btn ghost small" onClick={async () => setCopied(await copyText(p.caption))}>
            📋 {copied ? t("Copied", "কপি হয়েছে") : t("Copy text", "টেক্সট কপি")}
          </button>
          {p.image_url && (
            <a className="btn ghost small" href={fileUrl(p.image_url)} download="to-let.jpg" target="_blank" rel="noreferrer">
              ⬇️ {t("Picture", "ছবি")}
            </a>
          )}
          <small className="muted">
            {when(p.created_at)} · {p.source === "manual" ? t("posted by hand", "হাতে পোস্ট") : t("automatic", "অটো")}
          </small>
        </div>
        {p.shares.length > 0 && (
          <div className="box stack">
            <b>
              👥 {t("Groups", "গ্রুপ")} ({done}/{p.shares.length})
            </b>
            {p.shares.map((s: any) => (
              <div key={s.id} className={`row between share-row sh-${s.status}`}>
                <span>
                  {s.status === "shared" ? "✅" : s.status === "skipped" ? "⏭️" : "⬜"} {s.group_name}
                </span>
                <span className="row gap">
                  {s.status !== "shared" && (
                    <button className="btn primary small" onClick={() => share(s)}>
                      📤 {t("Share", "শেয়ার")}
                    </button>
                  )}
                  <a className="btn ghost small" href={s.group_url} target="_blank" rel="noreferrer" onClick={() => copyText(p.caption)}>
                    🔗 {t("Open group", "গ্রুপ খুলুন")}
                  </a>
                  {s.status !== "shared" ? (
                    <button className="btn ghost small" disabled={a.busy} onClick={() => setShare(s.id, "shared")}>
                      ✓ {t("Done", "হয়ে গেছে")}
                    </button>
                  ) : (
                    <button className="btn ghost small" disabled={a.busy} onClick={() => setShare(s.id, "pending")}>
                      ↩
                    </button>
                  )}
                  {s.status === "pending" && (
                    <button className="btn ghost small" disabled={a.busy} onClick={() => setShare(s.id, "skipped")}>
                      {t("Skip", "বাদ")}
                    </button>
                  )}
                </span>
              </div>
            ))}
            <ErrorBox error={a.error} />
          </div>
        )}
      </div>
    </div>
  );
}

function Groups({ onChange }: { onChange: () => void }) {
  const { t } = useI18n();
  const groups = useLoad(() => get("/admin/fb-groups"));
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const a = useAction();
  const reload = () => (groups.reload(), onChange());
  return (
    <div className="card stack">
      <h3>👥 {t("Facebook groups for to-let posts", "টু-লেট পোস্টের ফেসবুক গ্রুপ")}</h3>
      <form
        className="row gap"
        onSubmit={(e) => {
          e.preventDefault();
          a.run(async () => (await post("/admin/fb-groups", { url, name }), setUrl(""), setName(""), reload()));
        }}
      >
        <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://www.facebook.com/groups/..." required />
        <input className="narrow" value={name} onChange={(e) => setName(e.target.value)} placeholder={t("Name (optional)", "নাম (ইচ্ছামতো)")} />
        <button className="btn primary small" disabled={a.busy}>
          + {t("Add group", "গ্রুপ যোগ")}
        </button>
      </form>
      <small className="muted">{t("Open the group in Facebook, copy its link from the address bar (or Share → Copy link) and paste it here.", "ফেসবুকে গ্রুপটা খুলে ঠিকানার লিংক কপি করুন (বা Share → Copy link) আর এখানে পেস্ট করুন।")}</small>
      <ErrorBox error={a.error} />
      <Loaded state={groups}>
        {(rows: any[]) =>
          rows.length === 0 ? (
            <small className="muted">{t("No groups yet.", "এখনো কোনো গ্রুপ নেই।")}</small>
          ) : (
            <div className="list">
              {rows.map((g) => (
                <div key={g.id} className="row between item">
                  <span>
                    <a href={g.url} target="_blank" rel="noreferrer">
                      {g.name}
                    </a>
                    <small className="muted">
                      {" "}
                      · {t("last shared", "শেষ শেয়ার")}: {g.last_shared_at ? when(g.last_shared_at) : "—"}
                    </small>
                  </span>
                  <span className="row gap">
                    <label className="radio">
                      <input type="checkbox" checked={g.active} onChange={(e) => a.run(async () => (await patch(`/admin/fb-groups/${g.id}`, { url: g.url, name: g.name, active: e.target.checked }), reload()))} />
                      {t("Active", "সক্রিয়")}
                    </label>
                    <button className="btn danger ghost small" disabled={a.busy} onClick={() => confirm(t("Remove this group?", "এই গ্রুপ সরাবেন?")) && a.run(async () => (await del(`/admin/fb-groups/${g.id}`), reload()))}>
                      🗑
                    </button>
                  </span>
                </div>
              ))}
            </div>
          )
        }
      </Loaded>
    </div>
  );
}
