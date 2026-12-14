import { useCallback, useEffect, useRef, useState } from "react";
import { Link, NavLink, Navigate, Route, Routes, useLocation } from "react-router-dom";
import { get, qs } from "./api";
import { useAuth } from "./auth";
import { useI18n } from "./i18n";
import { Spinner, useInterval } from "./ui";
import { Login, ProfileSetup } from "./pages/Login";
import { Notifications, Profile } from "./pages/Common";
import { BookService, CategoryServices, CustomerBooking, CustomerHome, MyBookings, ServiceDetail } from "./pages/Customer";
import { ListingDetail, ListingForm, MyListings, RentBrowse } from "./pages/Rent";
import { Earnings, JobDetail, WorkerJobs } from "./pages/Worker";
import { AdminBooking, AdminBookings, Dashboard } from "./pages/admin/Bookings";
import { NewWorker, WorkerDetail, Workers } from "./pages/admin/Workers";
import { Catalog } from "./pages/admin/Catalog";
import { Complaints, Users } from "./pages/admin/Support";
import { AdminRentals } from "./pages/admin/Rentals";
import { Building, Buildings, RentRoll } from "./pages/admin/Properties";
import { AutoPost } from "./pages/admin/AutoPost";
import { Reports } from "./pages/admin/Reports";
import { AdminInbox, AgentPage, CustomerChat } from "./pages/Inbox";

export function App() {
  const { me, loading } = useAuth();
  if (loading) return <Spinner />;
  if (!me) return <Login />;
  if (!me.name) return <ProfileSetup />;
  return <Shell />;
}

/** Unread alerts for the badge. Pages fire `jsp:unread` after marking alerts read. */
function useUnread() {
  const [count, setCount] = useState(0);
  const loc = useLocation();
  const load = useCallback(() => {
    get("/notifications/unread-count")
      .then((r) => setCount(r.count))
      .catch(() => {});
  }, []);
  useEffect(load, [load, loc.pathname]);
  useInterval(load, 20000, true);
  useEffect(() => {
    window.addEventListener("jsp:unread", load);
    return () => window.removeEventListener("jsp:unread", load);
  }, [load]);
  useEffect(() => {
    document.title = (count ? `(${count}) ` : "") + "Janata Service Point";
  }, [count]);
  return count;
}

/** Short double beep + vibration (new job). */
function alertSound() {
  try {
    const C = window.AudioContext || (window as any).webkitAudioContext;
    const ctx = new C();
    [0, 0.28].forEach((t0) => {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.frequency.value = 880;
      o.connect(g);
      g.connect(ctx.destination);
      const t = ctx.currentTime + t0;
      g.gain.setValueAtTime(0.0001, t);
      g.gain.exponentialRampToValueAtTime(0.35, t + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, t + 0.22);
      o.start(t);
      o.stop(t + 0.25);
    });
    setTimeout(() => ctx.close(), 1200);
  } catch {
    /* sound not available */
  }
  navigator.vibrate?.([250, 120, 250]);
}

/** Worker: watch for newly assigned jobs and alert. */
function useNewJobAlert(enabled: boolean, onNew: (job: any) => void) {
  const known = useRef<Set<string> | null>(null);
  const check = useCallback(() => {
    get(`/worker/jobs${qs({ status: "active", per_page: 50 })}`)
      .then((d) => {
        const ids = new Set<string>(d.data.map((j: any) => j.id));
        if (known.current) {
          const fresh = d.data.filter((j: any) => !known.current!.has(j.id) && j.status === "assigned");
          if (fresh.length) onNew(fresh[0]);
        }
        known.current = ids;
      })
      .catch(() => {});
  }, [onNew]);
  useEffect(() => {
    if (enabled) check();
  }, [enabled, check]);
  useInterval(check, 15000, enabled);
}

type NavItem = { to: string; icon: string; label: string; badge?: number };

function Shell() {
  const { me } = useAuth();
  const { t, lang, setLang } = useI18n();
  const role = me!.role;
  const unread = useUnread();
  const [toast, setToast] = useState<{ text: string; to: string } | null>(null);

  const onNewJob = useCallback(
    (job: any) => {
      alertSound();
      setToast({ text: `${t("New job", "নতুন কাজ")}: ${job.service.name} · ${job.area.name}`, to: `/jobs/${job.id}` });
    },
    [t]
  );
  useNewJobAlert(role === "worker", onNewJob);
  useEffect(() => {
    if (!toast) return;
    const id = setTimeout(() => setToast(null), 12000);
    return () => clearTimeout(id);
  }, [toast]);

  const alerts: NavItem = { to: "/notifications", icon: "🔔", label: t("Alerts", "বার্তা"), badge: unread };
  const profile: NavItem = { to: "/profile", icon: "👤", label: t("Profile", "প্রোফাইল") };
  const nav: NavItem[] =
    role === "customer"
      ? [
          { to: "/", icon: "🏠", label: t("Home", "হোম") },
          { to: "/chat", icon: "💬", label: t("Chat", "চ্যাট") },
          { to: "/rent", icon: "🏘️", label: t("Rent", "ভাড়া") },
          { to: "/bookings", icon: "📋", label: t("Bookings", "বুকিং") },
          alerts,
          profile,
        ]
      : role === "worker"
      ? [{ to: "/", icon: "🧰", label: t("Jobs", "কাজ") }, { to: "/earnings", icon: "💰", label: t("Earnings", "আয়") }, alerts, profile]
      : [
          { to: "/", icon: "📊", label: t("Dashboard", "ড্যাশবোর্ড") },
          { to: "/inbox", icon: "💬", label: t("Inbox", "ইনবক্স") },
          { to: "/agent", icon: "🤖", label: t("AI agent", "এআই এজেন্ট") },
          { to: "/bookings", icon: "📋", label: t("Bookings", "বুকিং") },
          { to: "/workers", icon: "👷", label: t("Workers", "কর্মী") },
          { to: "/catalog", icon: "🛠️", label: t("Services", "সেবা") },
          { to: "/rentals", icon: "🏘️", label: t("Rentals", "ভাড়া") },
          { to: "/buildings", icon: "🏢", label: t("Buildings", "বাড়ি") },
          { to: "/autopost", icon: "📣", label: t("Auto-post", "অটো পোস্ট") },
          { to: "/reports", icon: "📈", label: t("Reports", "রিপোর্ট") },
          { to: "/complaints", icon: "⚠️", label: t("Complaints", "অভিযোগ") },
          { to: "/users", icon: "👥", label: t("Users", "ব্যবহারকারী") },
          alerts,
          profile,
        ];

  const links = nav.map((n) => (
    <NavLink key={n.to} to={n.to} end={n.to === "/"} className={({ isActive }) => (isActive ? "active" : "")}>
      <span className="nav-icon">
        {n.icon}
        {!!n.badge && <span className="dot">{n.badge > 99 ? "99+" : n.badge}</span>}
      </span>
      <span className="nav-label">{n.label}</span>
    </NavLink>
  ));

  return (
    <div className={`app role-${role}`}>
      <header className="top">
        <Link to="/" className="brand">
          <span className="logo">জ</span>
          <div>
            <b>{t("Janata Service Point", "জনতা সার্ভিস পয়েন্ট")}</b>
            <div className="sub">
              {role === "admin" ? t("Admin panel", "অ্যাডমিন প্যানেল") : role === "worker" ? `${t("Worker", "কর্মী")} · ${me!.name}` : `${t("Hello", "স্বাগতম")}, ${me!.name}`}
            </div>
          </div>
        </Link>
        <button className="btn ghost small" onClick={() => setLang(lang === "bn" ? "en" : "bn")}>
          {lang === "bn" ? "English" : "বাংলা"}
        </button>
      </header>
      <nav className={role === "admin" ? "tabs" : "bottom-nav"}>{links}</nav>
      {toast && (
        <Link to={toast.to} className="toast" onClick={() => setToast(null)}>
          🔔 {toast.text} →
        </Link>
      )}
      <main className="content">
        <Routes>
          {role === "customer" && (
            <>
              <Route path="/" element={<CustomerHome />} />
              <Route path="/category/:id" element={<CategoryServices />} />
              <Route path="/service/:id" element={<ServiceDetail />} />
              <Route path="/book/:serviceId" element={<BookService />} />
              <Route path="/bookings" element={<MyBookings />} />
              <Route path="/bookings/:id" element={<CustomerBooking />} />
              <Route path="/chat" element={<CustomerChat />} />
              <Route path="/rent" element={<RentBrowse />} />
              <Route path="/rent/mine" element={<MyListings />} />
              <Route path="/rent/new" element={<ListingForm />} />
              <Route path="/rent/:id/edit" element={<ListingForm />} />
              <Route path="/rent/:id" element={<ListingDetail />} />
            </>
          )}
          {role === "worker" && (
            <>
              <Route path="/" element={<WorkerJobs />} />
              <Route path="/jobs/:id" element={<JobDetail />} />
              <Route path="/earnings" element={<Earnings />} />
            </>
          )}
          {role === "admin" && (
            <>
              <Route path="/" element={<Dashboard />} />
              <Route path="/bookings" element={<AdminBookings />} />
              <Route path="/bookings/:id" element={<AdminBooking />} />
              <Route path="/workers" element={<Workers />} />
              <Route path="/workers/new" element={<NewWorker />} />
              <Route path="/workers/:id" element={<WorkerDetail />} />
              <Route path="/catalog" element={<Catalog />} />
              <Route path="/inbox" element={<AdminInbox />} />
              <Route path="/inbox/:id" element={<AdminInbox />} />
              <Route path="/agent" element={<AgentPage />} />
              <Route path="/rentals" element={<AdminRentals />} />
              <Route path="/rentals/:id" element={<ListingDetail />} />
              <Route path="/buildings" element={<Buildings />} />
              <Route path="/buildings/:id" element={<Building />} />
              <Route path="/rent-roll" element={<RentRoll />} />
              <Route path="/autopost" element={<AutoPost />} />
              <Route path="/reports" element={<Reports />} />
              <Route path="/complaints" element={<Complaints />} />
              <Route path="/users" element={<Users />} />
            </>
          )}
          <Route path="/notifications" element={<Notifications />} />
          <Route path="/profile" element={<Profile />} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
      </main>
    </div>
  );
}
