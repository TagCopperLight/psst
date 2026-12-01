import { computed, signal } from "@preact/signals";

import { get } from "./api";
import type { Me, Outcome, RecordView, TopicView } from "./types";

export const me = signal<Me | null>(null);
export const connected = signal(false);
export const online = signal(navigator.onLine);
export const topics = signal(new Map<string, TopicView>());
export const questions = signal(new Map<string, RecordView>());
export const loaded = signal(false);
export const loadedAt = signal<number | null>(null);
export const stale = signal<number | null>(null);
export const arrived = signal<RecordView | null>(null);
export const canAct = computed(() => Boolean(me.value?.device.acts) && online.value && connected.value);

export const topicId = (source: string, key: string) => `${source}\u0000${key}`;
export const questionId = (source: string, id: string) => `${source}\u0000${id}`;

export async function load() {
  const [listed, asked] = await Promise.all([
    get<{ topics: TopicView[] }>("/api/topics"),
    get<{ messages: RecordView[] }>("/api/questions"),
  ]);
  topics.value = new Map(listed.topics.map((topic) => [topicId(topic.source, topic.key), topic]));
  questions.value = new Map(asked.messages.map((record) => [questionId(record.source, record.message.id), record]));
  loaded.value = true;
  loadedAt.value = Date.now();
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
  },
  message(record: RecordView) {
    if (record.message.form) {
      questions.value = edit(questions.value, (copy) => copy.set(questionId(record.source, record.message.id), record));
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

export const sources = computed(() => [...new Set([...topics.value.values()].map((topic) => topic.source))].sort());
