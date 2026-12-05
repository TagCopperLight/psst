import { computed, signal } from "@preact/signals";

import { get } from "./api";
import { type Me, type Outcome, rank, type RecordView, type TopicView } from "./types";
import { parseTime } from "./ui";

const ALERT_WINDOW = 24 * 60 * 60 * 1000;
const isAlert = (record: RecordView, since: number) =>
  !record.message.key && !record.message.form && rank(record.message.level) >= rank("warn") && parseTime(record.message.time) >= since;

export const me = signal<Me | null>(null);
export const connected = signal(false);
export const online = signal(navigator.onLine);
export const topics = signal(new Map<string, TopicView>());
export const questions = signal(new Map<string, RecordView>());
export const alerts = signal<RecordView[]>([]);
export const loaded = signal(false);
export const arrived = signal<RecordView | null>(null);
export const forgotten = signal<{ source: string; key: string } | null>(null);
export const cut = computed(() => (!online.value ? "Offline" : connected.value ? null : "Can't reach the server"));
export const canAct = computed(() => Boolean(me.value?.device.acts) && !cut.value);

export const topicId = (source: string, key: string) => `${source}\u0000${key}`;
export const questionId = (source: string, id: string) => `${source}\u0000${id}`;

export async function load() {
  const [listed, asked, warned] = await Promise.all([
    get<{ topics: TopicView[] }>("/api/topics"),
    get<{ messages: RecordView[] }>("/api/questions"),
    get<{ messages: RecordView[] }>("/api/history?level=warn&limit=50"),
  ]);
  const since = Date.now() - ALERT_WINDOW;
  topics.value = new Map(listed.topics.map((topic) => [topicId(topic.source, topic.key), topic]));
  questions.value = new Map(asked.messages.map((record) => [questionId(record.source, record.message.id), record]));
  alerts.value = warned.messages.filter((record) => isAlert(record, since));
  loaded.value = true;
}

const edit = <K, V>(map: Map<K, V>, change: (copy: Map<K, V>) => void) => {
  const copy = new Map(map);
  change(copy);
  return copy;
};

export const forgetQuestion = (source: string, id: string) => {
  questions.value = edit(questions.value, (copy) => copy.delete(questionId(source, id)));
};

export const events = {
  status({ connected: now }: { connected: boolean }) {
    const regained = now && !connected.value;
    connected.value = now;
    if (regained) load().catch(console.error);
  },
  topic(topic: TopicView) {
    const id = topicId(topic.source, topic.key);
    topics.value = edit(topics.value, (copy) => (topic.forgotten ? copy.delete(id) : copy.set(id, topic)));
    if (topic.forgotten) forgotten.value = { source: topic.source, key: topic.key };
  },
  message(record: RecordView) {
    if (record.message.form) {
      questions.value = edit(questions.value, (copy) => copy.set(questionId(record.source, record.message.id), record));
    }
    const since = Date.now() - ALERT_WINDOW;
    if (isAlert(record, since) && !alerts.value.some((one) => one.seq === record.seq)) {
      alerts.value = [record, ...alerts.value.filter((one) => parseTime(one.message.time) >= since)];
    }
    arrived.value = record;
  },
  outcome(outcome: Outcome) {
    forgetQuestion(outcome.source, outcome.question);
  },
  stale() {
    load().catch(console.error);
  },
};

export const topicSources = computed(() => [...new Set([...topics.value.values()].map((topic) => topic.source))].sort());
export const sources = computed(() =>
  [
    ...new Set([
      "server",
      ...topicSources.value,
      ...[...questions.value.values()].map((record) => record.source),
      ...alerts.value.map((record) => record.source),
    ]),
  ].sort(),
);
