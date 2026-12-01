import { del, put } from "./api";
import { bytes } from "./passkey";
import { me } from "./state";

export const supported = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

const manager = async () => (await navigator.serviceWorker.ready).pushManager;

export async function subscribed() {
  if (!supported()) return false;
  return Notification.permission === "granted" && (await (await manager()).getSubscription()) !== null;
}

export async function turnOn() {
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
  await (await (await manager()).getSubscription())?.unsubscribe();
  await del("/api/push");
}
