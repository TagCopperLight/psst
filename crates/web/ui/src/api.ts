import { signal } from "@preact/signals";

export const online = signal(navigator.onLine);

const KEPT = "psst-data";
const UNREACHABLE = [0, 503];
const PATIENCE = 20_000;
const SILENCE = 45_000;
const AWAY = 60_000;
const GRACE = 4000;
const RETRY = 5000;
const WATCH = 10_000;

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly body: Record<string, unknown> = {},
  ) {
    super(message);
  }
}

export const refused = (error: unknown): error is ApiError => error instanceof ApiError && error.status === 401;
export const unreachable = (error: unknown) => error instanceof ApiError && UNREACHABLE.includes(error.status);

let reopen: (() => void) | null = null;

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  let response: Response;
  let data: Record<string, unknown>;
  try {
    response = await fetch(path, {
      method,
      headers: body === undefined ? {} : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(PATIENCE),
    });
    const text = await response.text();
    data = response.headers.get("content-type")?.startsWith("application/json") ? JSON.parse(text) : {};
  } catch {
    online.value = false;
    reopen?.();
    throw new ApiError(0, "No connection to the web app");
  }
  online.value = true;
  if (!response.ok) throw new ApiError(response.status, (data.error as string) ?? response.statusText, data);
  return data as T;
}

export const get = <T>(path: string) => call<T>("GET", path);
export const post = <T = unknown>(path: string, body: unknown = {}) => call<T>("POST", path, body);
export const put = <T = unknown>(path: string, body: unknown) => call<T>("PUT", path, body);
export const del = <T = unknown>(path: string, body?: unknown) => call<T>("DELETE", path, body);

const store = async () => ("caches" in window ? caches.open(KEPT) : null);

export async function recall<T>(path: string): Promise<T | undefined> {
  const found = await (await store())?.match(path);
  return found?.json();
}

export async function refresh<T>(path: string): Promise<T> {
  const data = await get<T>(path);
  store()
    .then((kept) => kept?.put(path, new Response(JSON.stringify(data))))
    .catch(console.error);
  return data;
}

export const forgetKept = async () => {
  if ("caches" in window) await caches.delete(KEPT);
};

export async function follow<T>(path: string, apply: (data: T, fresh: boolean) => unknown) {
  let fresh = false;
  const recalled = recall<T>(path).then((kept) => {
    if (kept !== undefined && !fresh) apply(kept, false);
    return kept !== undefined;
  });
  try {
    const data = await refresh<T>(path);
    fresh = true;
    apply(data, true);
  } catch (error) {
    if (!unreachable(error) || !(await recalled)) throw error;
  }
}

export function query(params: Record<string, string | number | undefined>) {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== "") search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : "";
}

type Timer = ReturnType<typeof setTimeout>;

interface Listener {
  handlers: Record<string, (data: never) => void>;
  opened: () => void;
  waking: () => void;
  closed: () => void;
}

export function listen({ handlers, opened, waking, closed }: Listener) {
  let source: EventSource | null = null;
  let heard = 0;
  let lost: Timer | undefined;
  let away: Timer | undefined;
  let retry: Timer | undefined;

  const close = () => {
    source?.close();
    source = null;
    clearTimeout(lost);
    clearTimeout(retry);
    lost = undefined;
  };
  const open = () => {
    close();
    heard = Date.now();
    const stream = new EventSource("/api/events");
    source = stream;
    stream.addEventListener("ping", () => (heard = Date.now()));
    for (const [name, handler] of Object.entries(handlers)) {
      stream.addEventListener(name, (event) => {
        heard = Date.now();
        handler((event.data ? JSON.parse(event.data) : null) as never);
      });
    }
    stream.addEventListener("open", () => {
      heard = Date.now();
      clearTimeout(lost);
      lost = undefined;
      online.value = true;
      opened();
    });
    stream.addEventListener("error", () => {
      lost ??= setTimeout(() => (online.value = false), GRACE);
      if (stream.readyState !== EventSource.CLOSED) return;
      closed();
      retry = setTimeout(open, RETRY);
    });
  };
  const silent = () => !source || Date.now() - heard > SILENCE;
  const seen = () => {
    clearTimeout(away);
    if (document.hidden) away = setTimeout(close, AWAY);
    else if (silent()) {
      online.value = navigator.onLine;
      waking();
      open();
    }
  };
  const cut = () => (online.value = false);
  const watch = setInterval(() => !document.hidden && silent() && open(), WATCH);

  document.addEventListener("visibilitychange", seen);
  addEventListener("online", open);
  addEventListener("offline", cut);
  reopen = () => {
    if (!document.hidden && !lost) open();
  };
  open();
  return () => {
    close();
    clearTimeout(away);
    clearInterval(watch);
    document.removeEventListener("visibilitychange", seen);
    removeEventListener("online", open);
    removeEventListener("offline", cut);
    reopen = null;
  };
}
