import { del, put } from "./api";
import { bytes } from "./passkey";
import { go } from "./router";
import { me } from "./state";

interface PsstAndroidBridge {
  isNotificationsEnabled(): boolean;
  enableNotifications(callbackId: number): void;
  disableNotifications(callbackId: number): void;
  endSession?(): void;
}

declare global {
  interface Window {
    psstAndroid?: PsstAndroidBridge;
    __psstOpen?: (href: string) => void;
    __psstAndroidCallback?: (id: number, ok: boolean, error?: string) => void;
  }
}

if (window.psstAndroid) window.__psstOpen = go;

export const endSession = () => window.psstAndroid?.endSession?.();

let nextCallbackId = 1;
const pending = new Map<number, { resolve: () => void; reject: (error: Error) => void }>();

function callAndroid(invoke: (id: number) => void): Promise<void> {
  if (!window.__psstAndroidCallback) {
    window.__psstAndroidCallback = (id: number, ok: boolean, error?: string) => {
      const entry = pending.get(id);
      if (!entry) return;
      pending.delete(id);
      if (ok) entry.resolve();
      else entry.reject(new Error(error || "Notification update failed."));
    };
  }
  return new Promise((resolve, reject) => {
    const id = nextCallbackId++;
    pending.set(id, { resolve, reject });
    invoke(id);
  });
}

export const supported = () =>
  Boolean(window.psstAndroid) || ("serviceWorker" in navigator && "PushManager" in window && "Notification" in window);

const manager = async () => (await navigator.serviceWorker.ready).pushManager;

export async function subscribed() {
  if (window.psstAndroid) return window.psstAndroid.isNotificationsEnabled();
  if (!supported()) return false;
  return Notification.permission === "granted" && (await (await manager()).getSubscription()) !== null;
}

export async function turnOn() {
  if (window.psstAndroid) {
    return callAndroid((id) => window.psstAndroid!.enableNotifications(id));
  }
  if ((await Notification.requestPermission()) !== "granted") {
    throw new Error("Notifications are blocked in this browser's settings.");
  }
  const push = await manager();
  const subscription =
    (await push.getSubscription()) ??
    (await push.subscribe({ userVisibleOnly: true, applicationServerKey: bytes(me.value!.vapid) }));
  await put("/api/push", { subscription: subscription.toJSON() });
}

export async function turnOff() {
  if (window.psstAndroid) {
    return callAndroid((id) => window.psstAndroid!.disableNotifications(id));
  }
  await (await (await manager()).getSubscription())?.unsubscribe();
  await del("/api/push");
}
