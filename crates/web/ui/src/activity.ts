import { useEffect, useRef, useState } from "preact/hooks";

import { follow, query } from "./api";
import { tone } from "./rows";
import { topicId, topics } from "./state";
import type { ActivityView, Level } from "./types";
import { fail, parseTime, type Tone } from "./ui";

interface Span {
  days: number;
  bins: number;
}

export const WEEK: Span = { days: 7, bins: 28 };
export const MONTH: Span = { days: 30, bins: 30 };

type Activity = { bins: (id: string) => (Tone | null)[] };

const DAY = 24 * 60 * 60 * 1000;

type Listed = { topics: ActivityView[] };

function activityOf(span: Span, { topics: found }: Listed): Activity {
  const until = Date.now();
  const byId = new Map(found.map((topic) => [topicId(topic.source, topic.key), topic.bins]));
  const none = Array<Level | null>(span.bins).fill(null);
  const since = until - span.days * DAY;
  return {
    bins(id) {
      const bins: (Tone | null)[] = byId.get(id) ?? none;
      const state = topics.value.get(id)?.state;
      if (!state || tone(state) !== "ask") return bins;
      const bin = Math.floor(((parseTime(state.message.time) - since) * span.bins) / (until - since));
      return bins.map((level, index) => (index === Math.min(bin, span.bins - 1) ? "ask" : level));
    },
  };
}

export function useActivity(span: Span) {
  const [activity, setActivity] = useState<Activity | null>(null);
  const pending = useRef<number>(undefined);
  const changed = topics.value;
  useEffect(() => {
    if (pending.current !== undefined) return;
    pending.current = setTimeout(() => {
      pending.current = undefined;
      follow<Listed>(`/api/activity${query({ days: span.days, bins: span.bins })}`, (found) => setActivity(activityOf(span, found))).catch(fail);
    }, activity ? 5000 : 0);
  }, [changed]);
  useEffect(() => () => clearTimeout(pending.current), []);
  return activity;
}
