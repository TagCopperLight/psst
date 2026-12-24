import { signal } from "@preact/signals";

import type { RecordView } from "./types";

const here = () => ({ path: window.location.pathname, search: window.location.search });
export const location = signal(here());

let entry: number = history.state?.entry ?? 0;
let covered = false;
let uncover: (() => void) | null = null;
const tops = new Map<number, number>();

history.scrollRestoration = "manual";
history.replaceState({ entry }, "");

export function go(href: string, replace = false) {
  if (replace) history.replaceState(history.state, "", href);
  else {
    tops.set(entry, scrollY);
    entry += 1;
    if (covered) history.replaceState({ entry }, "", href);
    else history.pushState({ entry }, "", href);
    covered = false;
    uncover = null;
  }
  location.value = here();
  if (!replace) scrollTo(0, 0);
}

export function cover(close: () => void) {
  if (!covered) history.pushState({ entry }, "");
  covered = true;
  uncover = close;
  return () => {
    if (uncover !== close) return;
    uncover = null;
    if (covered) history.back();
  };
}

addEventListener("popstate", () => {
  if (covered) {
    covered = false;
    const close = uncover;
    uncover = null;
    history.replaceState(history.state, "", location.value.path + location.value.search);
    close?.();
    return;
  }
  tops.set(entry, scrollY);
  entry = history.state?.entry ?? 0;
  location.value = here();
  const top = tops.get(entry) ?? 0;
  requestAnimationFrame(() => scrollTo(0, top));
});

document.addEventListener("click", (event) => {
  const link = (event.target as Element).closest?.("a[href^='/']");
  if (!link || link.hasAttribute("download") || event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  const href = link.getAttribute("href")!;
  if (href === window.location.pathname + window.location.search) scrollTo({ top: 0, behavior: "smooth" });
  else go(href);
});

export const topicPath = (source: string, key: string) => `/topic/${encodeURIComponent(source)}/${encodeURIComponent(key)}`;
export const sourcePath = (source: string) => `/topics?${new URLSearchParams({ source })}`;
export const answerPath = ({ source, message }: RecordView) =>
  message.key ? topicPath(source, message.key) : `/question/${encodeURIComponent(source)}/${message.id}`;
