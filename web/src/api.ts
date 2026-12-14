// Thin client for the Rust API (docs/03-api.md). Handles tokens, refresh and language.

/** Built into the Android app (assets are local; the API is on a server). */
export const IS_APP = import.meta.env.VITE_APP_MODE === "android";
const SERVER_KEY = "jsp_server";
/** Server origin, e.g. http://192.168.0.10:3000. Empty = same origin as the web page. */
export function getServer(): string {
  return localStorage.getItem(SERVER_KEY) || import.meta.env.VITE_API_BASE || "";
}
export function setServer(s: string) {
  const v = s.trim().replace(/\/+$/, "");
  if (v) localStorage.setItem(SERVER_KEY, v);
  else localStorage.removeItem(SERVER_KEY);
}
const base = () => getServer().replace(/\/+$/, "") + "/v1";
const TOKENS_KEY = "jsp_tokens";

export type Tokens = { access_token: string; refresh_token: string };

export class ApiError extends Error {
  constructor(message: string, public code: string, public status: number) {
    super(message);
  }
}

let tokens: Tokens | null = JSON.parse(localStorage.getItem(TOKENS_KEY) || "null");
let lang = localStorage.getItem("jsp_lang") || "bn";
let onSessionEnd: (() => void) | null = null;
let refreshing: Promise<boolean> | null = null;

export function setTokens(t: Tokens | null) {
  tokens = t;
  if (t) localStorage.setItem(TOKENS_KEY, JSON.stringify(t));
  else localStorage.removeItem(TOKENS_KEY);
}
export const hasTokens = () => !!tokens;
export const getRefreshToken = () => tokens?.refresh_token;
export function setApiLang(l: string) {
  lang = l;
}
export function onSessionEnded(fn: () => void) {
  onSessionEnd = fn;
}

async function refresh(): Promise<boolean> {
  if (!tokens?.refresh_token) return false;
  if (!refreshing) {
    refreshing = (async () => {
      try {
        const r = await fetch(base() + "/auth/refresh", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ refresh_token: tokens!.refresh_token }),
        });
        if (!r.ok) return false;
        const d = await r.json();
        setTokens({ access_token: d.access_token, refresh_token: d.refresh_token });
        return true;
      } catch {
        return false;
      } finally {
        setTimeout(() => (refreshing = null), 0);
      }
    })();
  }
  return refreshing;
}

export async function api<T = any>(method: string, path: string, body?: unknown): Promise<T> {
  const isForm = body instanceof FormData;
  const send = () => {
    const headers: Record<string, string> = { "accept-language": lang };
    if (body !== undefined && !isForm) headers["content-type"] = "application/json";
    if (tokens) headers.authorization = `Bearer ${tokens.access_token}`;
    const payload = body === undefined ? undefined : isForm ? (body as FormData) : JSON.stringify(body);
    return fetch(base() + path, { method, headers, body: payload });
  };
  let r: Response;
  try {
    r = await send();
  } catch {
    throw new ApiError(
      lang === "en"
        ? `Cannot reach the server${getServer() ? ` (${getServer()})` : ""}. Check the internet connection.`
        : `সার্ভারে সংযোগ করা যাচ্ছে না${getServer() ? ` (${getServer()})` : ""}। ইন্টারনেট সংযোগ দেখুন।`,
      "NETWORK",
      0
    );
  }
  if (r.status === 401 && !path.startsWith("/auth/") && (await refresh())) r = await send();
  if (r.status === 401 && !path.startsWith("/auth/")) {
    setTokens(null);
    onSessionEnd?.();
  }
  if (r.status === 204) return null as T;
  const data = await r.json().catch(() => null);
  if (!r.ok) {
    throw new ApiError(data?.error?.message || `Request failed (${r.status})`, data?.error?.code || "ERROR", r.status);
  }
  return data as T;
}

export const get = <T = any>(path: string) => api<T>("GET", path);
export const post = <T = any>(path: string, body?: unknown) => api<T>("POST", path, body ?? {});
export const patch = <T = any>(path: string, body: unknown) => api<T>("PATCH", path, body);
export const put = <T = any>(path: string, body: unknown) => api<T>("PUT", path, body);
export const del = <T = any>(path: string) => api<T>("DELETE", path);

/** Upload a photo; returns the stored URL ("/v1/files/<id>.jpg"). */
export async function uploadPhoto(file: File): Promise<string> {
  const fd = new FormData();
  fd.append("file", file);
  const r = await api<{ url: string }>("POST", "/uploads", fd);
  return r.url;
}

/** Photo URLs from the API are server-relative; make them absolute for the Android app. */
export function fileUrl(u: string | null | undefined): string {
  if (!u) return "";
  return u.startsWith("/") ? getServer().replace(/\/+$/, "") + u : u;
}

/** Download a CSV (or other file) that needs the login token. */
export async function downloadFile(path: string, filename: string) {
  const headers: Record<string, string> = { "accept-language": lang };
  if (tokens) headers.authorization = `Bearer ${tokens.access_token}`;
  const r = await fetch(base() + path, { headers });
  if (!r.ok) throw new ApiError(`Download failed (${r.status})`, "DOWNLOAD", r.status);
  const url = URL.createObjectURL(await r.blob());
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 5000);
}

/** Build a query string, skipping empty values. */
export function qs(params: Record<string, unknown>) {
  const p = new URLSearchParams();
  Object.entries(params).forEach(([k, v]) => {
    if (v !== undefined && v !== null && v !== "") p.set(k, String(v));
  });
  const s = p.toString();
  return s ? `?${s}` : "";
}
