export {};
declare const self: ServiceWorkerGlobalScope;
declare const __SHELL__: { version: string; files: string[] };

const built = __SHELL__;
const SHELL = `psst-${built.version}`;
const KEPT = "psst-data";
const FILES = new Set(built.files);
const LIVE = ["/api/", "/health"];
const FINGERPRINTED = "/assets/";

type Payload = { kind: "show"; tag: string; title: string; body: string; url: string } | { kind: "close"; tag: string };

self.addEventListener("install", (event) => event.waitUntil(install()));
self.addEventListener("activate", (event) => event.waitUntil(activate()));

async function install() {
  const cache = await caches.open(SHELL);
  await Promise.all(built.files.map((file) => keep(cache, file)));
  await self.skipWaiting();
}

async function keep(cache: Cache, file: string) {
  if (!file.startsWith(FINGERPRINTED)) return cache.add(new Request(file, { cache: "no-cache" }));
  const known = await caches.match(file);
  return known ? cache.put(file, known) : cache.add(file);
}

async function activate() {
  for (const name of await caches.keys()) {
    if (name !== SHELL && name !== KEPT) await caches.delete(name);
  }
  await self.clients.claim();
}

self.addEventListener("fetch", (event) => {
  const { method, mode, url } = event.request;
  const { origin, pathname } = new URL(url);
  if (method !== "GET" || origin !== self.location.origin || LIVE.some((prefix) => pathname.startsWith(prefix))) return;
  const file = mode === "navigate" ? "/" : pathname;
  if (FILES.has(file)) event.respondWith(shell(file, event.request));
});

const shell = async (file: string, request: Request) => (await (await caches.open(SHELL)).match(file)) ?? fetch(request);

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
  event.waitUntil(open(event.notification.data.url));
});

async function open(url: string) {
  const [existing] = await self.clients.matchAll({ type: "window" });
  if (existing) {
    existing.postMessage({ open: url });
    await existing.focus();
  } else {
    await self.clients.openWindow(new URL(url, self.location.origin).href);
  }
}
