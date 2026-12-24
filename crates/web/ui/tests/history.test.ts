import { beforeEach, expect, test } from "bun:test";

import { held, json, record, save, server, settled } from "./page";

import { change, pages, read, withLive } from "../src/history";

const PATH = "/api/history?limit=100";

const down = (from: number, to: number) => Array.from({ length: from - to + 1 }, (_, index) => record(from - index));
const answer = (from: number, to: number) => (server.answer = () => json({ messages: down(from, to) }));
const shown = () => pages.value.get(PATH)?.records.map((one) => one.seq);
const seqs = (from: number, to: number) => down(from, to).map((one) => one.seq);

beforeEach(() => {
  pages.value = new Map();
});

test("a refresh joins the older messages already scrolled to", async () => {
  pages.value = new Map([[PATH, { records: down(250, 1), more: false }]]);
  answer(260, 161);
  await read(PATH);
  expect(shown()).toEqual(seqs(260, 1));
  expect(pages.value.get(PATH)?.more).toBe(false);
});

test("a refresh that leaves a gap starts the list over", async () => {
  pages.value = new Map([[PATH, { records: down(100, 1), more: false }]]);
  answer(300, 201);
  await read(PATH);
  expect(shown()).toEqual(seqs(300, 201));
  expect(pages.value.get(PATH)?.more).toBe(true);
});

test("a short answer is the whole history", async () => {
  pages.value = new Map([[PATH, { records: down(5, 1), more: false }]]);
  server.answer = () => json({ messages: [record(5), record(3)] });
  await read(PATH);
  expect(shown()).toEqual([5, 3]);
});

test("a live message stays when a response from before it arrives", async () => {
  save(PATH, { messages: down(2, 1) });
  const gate = held();
  server.answer = () => gate.response;
  const reading = read(PATH);
  change(PATH, (records) => withLive(records, record(4)));
  await settled();
  expect(shown()).toEqual([4, 2, 1]);
  gate.release({ messages: down(3, 1) });
  await reading;
  expect(shown()).toEqual([4, 3, 2, 1]);
});

test("a live message is listed once, and never above newer ones", () => {
  expect(withLive(down(3, 1), record(3))).toHaveLength(3);
  expect(withLive([record(5), record(3)], record(4)).map((one) => one.seq)).toEqual([5, 3]);
});
