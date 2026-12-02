import { signal } from "@preact/signals";

import type { RecordView } from "./types";

export const location = signal({ path: window.location.pathname, search: window.location.search });

export function go(href: string, replace = false) {
  if (replace) history.replaceState(null, "", href);
  else history.pushState(null, "", href);
  location.value = { path: window.location.pathname, search: window.location.search };
  if (!replace) scrollTo(0, 0);
}

addEventListener("popstate", () => {
  location.value = { path: window.location.pathname, search: window.location.search };
});

document.addEventListener("click", (event) => {
  const link = (event.target as Element).closest?.("a[href^='/']");
  if (!link || link.hasAttribute("download") || event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  const href = link.getAttribute("href")!;
  if (href !== window.location.pathname + window.location.search) go(href);
});

export const topicPath = (source: string, key: string) => `/topic/${encodeURIComponent(source)}/${encodeURIComponent(key)}`;
export const sourcePath = (source: string) => `/topics?${new URLSearchParams({ source })}`;
export const answerPath = ({ source, message }: RecordView) =>
  message.key ? topicPath(source, message.key) : `/question/${encodeURIComponent(source)}/${message.id}`;
