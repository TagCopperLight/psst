import { expect, test } from "bun:test";

import { held, json, question, record, server, topic } from "./page";

import { ApiError } from "../src/api";
import { acknowledge, alerts, events, load, problems, questions, topicId, topics } from "../src/state";
import type { RecordView, TopicView } from "../src/types";

interface Lists {
  topics?: TopicView[];
  questions?: RecordView[];
  warned?: RecordView[];
}

const lists = (path: string, { topics = [], questions = [], warned = [] }: Lists) =>
  json(path === "/api/topics" ? { topics } : { messages: path === "/api/questions" ? questions : warned });

const start = async (kept: Lists) => {
  server.answer = (path) => lists(path, kept);
  await load();
};

const shown = (key: string) => topics.value.get(topicId("nas", key));

test("what happens during a load wins over the lists it brings back", async () => {
  const old: Lists = { topics: [topic("disk", 1), topic("gone", 2)], questions: [question(3)] };
  await start(old);

  const gate = held();
  server.answer = async (path) => {
    await gate.response;
    return lists(path, old);
  };
  const loading = load();
  events.topic(topic("disk", 4, "info"));
  events.topic({ ...topic("gone", 2), forgotten: true });
  events.outcome({ source: "nas", question: "m3" });
  events.message(question(5));
  events.message(record(6, { level: "warn" }));
  gate.release({});
  await loading;

  expect([...topics.value.values()].map((one) => one.state.seq)).toEqual([4]);
  expect([...questions.value.values()].map((one) => one.seq)).toEqual([5]);
  expect(alerts.value.map((one) => one.seq)).toEqual([6]);
});

test("an event is not replayed on a later load", async () => {
  await start({ topics: [topic("disk", 1)] });
  events.topic(topic("disk", 2));
  await start({ topics: [topic("disk", 3)] });
  expect(shown("disk")?.state.seq).toBe(3);
});

test("an acknowledgement shows at once and is undone when it fails", async () => {
  await start({ topics: [topic("disk", 1)] });
  server.answer = () => Promise.reject(new TypeError("offline"));
  const sending = acknowledge(shown("disk")!);
  expect(problems.value).toEqual([]);
  await expect(sending).rejects.toBeInstanceOf(ApiError);
  expect(problems.value.map((one) => one.key)).toEqual(["disk"]);
});

test("a failed acknowledgement leaves a newer state alone", async () => {
  await start({ topics: [topic("disk", 1)] });
  const gate = held();
  server.answer = async () => {
    await gate.response;
    return new Response(null, { status: 502 });
  };
  const sending = acknowledge(shown("disk")!);
  const newer = { ...topic("disk", 2), acknowledged: true };
  events.topic(newer);
  gate.release({});
  await expect(sending).rejects.toBeInstanceOf(ApiError);
  expect(shown("disk")).toEqual(newer);
});
