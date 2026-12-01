export {};
declare const self: ServiceWorkerGlobalScope;

const CACHE = "psst";
const CACHED = "x-psst-cached";
const UNREACHABLE = 503;

type Payload = { kind: "show"; tag: string; title: string; body: string; url: string } | { kind: "close"; tag: string };

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

self.addEventListener("fetch", (event) => {
  const request = event.request;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin || url.pathname === "/api/events") return;
  const key = request.mode === "navigate" ? new Request("/") : request;
  event.respondWith(fresh(request, key));
});

async function fresh(request: Request, key: Request) {
  const cache = await caches.open(CACHE);
  let response: Response;
  try {
    response = await fetch(request);
  } catch (error) {
    return (await kept(cache, key, "offline")) ?? Promise.reject(error);
  }
  if (response.ok) await cache.put(key, response.clone());
  if (response.status === UNREACHABLE) return (await kept(cache, key, "no-server")) ?? response;
  return response;
}

async function kept(cache: Cache, key: Request, why: "offline" | "no-server") {
  const found = await cache.match(key);
  if (!found) return null;
  const headers = new Headers(found.headers);
  headers.set(CACHED, why);
  return new Response(found.body, { status: found.status, headers });
}

self.addEventListener("push", (event) => {
  const payload = event.data?.json() as Payload;
  event.waitUntil(handle(payload));
});

async function handle(payload: Payload) {
  if (payload.kind === "close") {
    for (const shown of await self.registration.getNotifications({ tag: payload.tag })) shown.close();
    return;
  }
  await self.registration.showNotification(payload.title, {
    body: payload.body,
    tag: payload.tag,
    icon: "/icon-192.png",
    badge: "/badge-96.png",
    data: { url: payload.url },
  });
}

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const url = new URL(event.notification.data.url, self.location.origin).href;
  event.waitUntil(open(url));
});

async function open(url: string) {
  const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  const existing = windows[0];
  if (existing) {
    await existing.navigate(url);
    await existing.focus();
  } else {
    await self.clients.openWindow(url);
  }
}
