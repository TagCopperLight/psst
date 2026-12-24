import { computed, signal } from "@preact/signals";

import { online, post, recall, refresh } from "./api";
import { isProblem, type Me, type Outcome, rank, type RecordView, type TopicView, worstFirst } from "./types";
import { parseTime } from "./ui";

const ALERT_WINDOW = 24 * 60 * 60 * 1000;
const isAlert = (record: RecordView, since: number) =>
  !record.message.key && !record.message.form && rank(record.message.level) >= rank("warn") && parseTime(record.message.time) >= since;

export const me = signal<Me | null>(null);
export const connected = signal(false);
export const topics = signal(new Map<string, TopicView>());
export const questions = signal(new Map<string, RecordView>());
export const alerts = signal<RecordView[]>([]);
export const loaded = signal(false);
export const synced = signal(false);
export const opened = signal(0);
export const arrived = signal<RecordView | null>(null);
export const forgotten = signal<{ source: string; key: string } | null>(null);
export const cut = computed(() => (!online.value ? "Offline" : connected.value ? null : "Can't reach the server"));
export const canAct = computed(() => Boolean(me.value?.device.acts) && !cut.value);

export const topicId = (source: string, key: string) => `${source}\u0000${key}`;
export const questionId = (source: string, id: string) => `${source}\u0000${id}`;

type Listed = { topics: TopicView[] };
type Records = { messages: RecordView[] };
const TOPICS = "/api/topics";
const QUESTIONS = "/api/questions";
const WARNED = "/api/history?level=warn&limit=50";

let running: Promise<void> | null = null;
let missed: (() => void)[] = [];

export function load() {
  running ??= read().finally(() => (running = null));
  return running;
}

export const resync = () => (running ?? Promise.resolve()).catch(() => undefined).then(load);

async function read() {
  missed = [];
  show(await Promise.all([refresh<Listed>(TOPICS), refresh<Records>(QUESTIONS), refresh<Records>(WARNED)]));
  synced.value = true;
  for (const replay of missed) replay();
}

export async function recallState() {
  const [listed, asked, warned] = await Promise.all([recall<Listed>(TOPICS), recall<Records>(QUESTIONS), recall<Records>(WARNED)]);
  if (listed && asked && warned && !loaded.value) show([listed, asked, warned]);
}

function show([listed, asked, warned]: [Listed, Records, Records]) {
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

const mark = ({ source, key, state }: TopicView, acknowledged: boolean) => {
  const id = topicId(source, key);
  const now = topics.value.get(id);
  if (now?.state.seq === state.seq) topics.value = edit(topics.value, (copy) => copy.set(id, { ...now, acknowledged }));
};

export async function acknowledge(topic: TopicView) {
  mark(topic, !topic.acknowledged);
  try {
    await post(topic.acknowledged ? "/api/unacknowledge" : "/api/acknowledge", { source: topic.source, key: topic.key });
  } catch (error) {
    mark(topic, topic.acknowledged);
    throw error;
  }
}

const replayed =
  <T>(handler: (data: T) => void) =>
  (data: T) => {
    handler(data);
    if (running) missed.push(() => handler(data));
  };

export const events = {
  status({ connected: now }: { connected: boolean }) {
    const regained = now && !connected.value;
    connected.value = now;
    if (regained) resync().catch(console.error);
  },
  topic: replayed((topic: TopicView) => {
    const id = topicId(topic.source, topic.key);
    topics.value = edit(topics.value, (copy) => (topic.forgotten ? copy.delete(id) : copy.set(id, topic)));
    if (topic.forgotten) forgotten.value = { source: topic.source, key: topic.key };
  }),
  message: replayed((record: RecordView) => {
    if (record.message.form) {
      questions.value = edit(questions.value, (copy) => copy.set(questionId(record.source, record.message.id), record));
    }
    const since = Date.now() - ALERT_WINDOW;
    if (isAlert(record, since) && !alerts.value.some((one) => one.seq === record.seq)) {
      alerts.value = [record, ...alerts.value.filter((one) => parseTime(one.message.time) >= since)];
    }
    arrived.value = record;
  }),
  outcome: replayed((outcome: Outcome) => forgetQuestion(outcome.source, outcome.question)),
  stale() {
    resync().catch(console.error);
    opened.value += 1;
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

const isAsking = (topic: TopicView) => questions.value.has(questionId(topic.source, topic.state.message.id));
export const problems = computed(() =>
  [...topics.value.values()].filter((topic) => !isAsking(topic) && isProblem(topic) && !topic.acknowledged).sort(worstFirst),
);
export const needed = computed(() => (questions.value.size > 0 ? "ask" : (problems.value[0]?.state.message.level ?? null)));
