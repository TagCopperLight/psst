import { go } from "./router";

const CHECK = 60 * 60 * 1000;

export async function keepUpdated() {
  if (!("serviceWorker" in navigator)) return;
  const worker = navigator.serviceWorker;
  let outdated = false;
  let checked = Date.now();
  const reload = () => {
    if (outdated && document.hidden && !document.body.classList.contains("sheet-open")) window.location.reload();
  };
  if (worker.controller) {
    worker.addEventListener("controllerchange", () => {
      outdated = true;
      reload();
    });
  }
  worker.addEventListener("message", (event) => event.data.open && go(event.data.open));
  const registration = await worker.register("/sw.js", { scope: "/" });
  document.addEventListener("visibilitychange", () => {
    reload();
    if (document.hidden || Date.now() - checked < CHECK) return;
    checked = Date.now();
    registration.update().catch(console.error);
  });
}
