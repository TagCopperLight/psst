import { online, stale } from "./state";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly body: Record<string, unknown> = {},
  ) {
    super(message);
  }
}

async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers: body === undefined ? {} : { "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    online.value = false;
    throw new ApiError(0, "No connection to the web app");
  }
  const cached = response.headers.get("x-psst-cached");
  online.value = cached !== "offline";
  stale.value = cached ? Date.parse(response.headers.get("date") ?? "") || stale.value : null;
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw new ApiError(response.status, data.error ?? response.statusText, data);
  return data as T;
}

export const get = <T>(path: string) => call<T>("GET", path);
export const post = <T = unknown>(path: string, body: unknown = {}) => call<T>("POST", path, body);
export const put = <T = unknown>(path: string, body: unknown) => call<T>("PUT", path, body);
export const del = <T = unknown>(path: string, body?: unknown) => call<T>("DELETE", path, body);

export function query(params: Record<string, string | number | undefined>) {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined && value !== "") search.set(key, String(value));
  }
  const text = search.toString();
  return text ? `?${text}` : "";
}

export function listen(handlers: Record<string, (data: never) => void>, closed: () => void) {
  const open = () => {
    const source = new EventSource("/api/events");
    for (const [name, handler] of Object.entries(handlers)) {
      source.addEventListener(name, (event) => handler((event.data ? JSON.parse(event.data) : null) as never));
    }
    source.addEventListener("open", () => (online.value = true));
    source.addEventListener("error", () => {
      online.value = false;
      if (source.readyState === EventSource.CLOSED) {
        closed();
        setTimeout(open, 5000);
      }
    });
  };
  open();
  addEventListener("online", () => (online.value = true));
  addEventListener("offline", () => (online.value = false));
}
