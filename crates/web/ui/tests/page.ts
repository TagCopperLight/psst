import type { Level, RecordView, TopicView } from "../src/types";

type Answer = (path: string) => Response | Promise<Response>;

export const server = { answer: (() => new Response(null, { status: 404 })) as Answer };

const kept = new Map<string, string>();
const store = {
  match: async (path: string) => (kept.has(path) ? new Response(kept.get(path)) : undefined),
  put: async (path: string, response: Response) => void kept.set(path, await response.text()),
};

export const save = (path: string, data: unknown) => kept.set(path, JSON.stringify(data));

const page = {
  location: { pathname: "/", search: "" },
  history: { state: null, replaceState: () => undefined },
  document: { addEventListener: () => undefined },
  addEventListener: () => undefined,
  matchMedia: () => ({ matches: false, addEventListener: () => undefined }),
  caches: { open: async () => store },
  fetch: async (path: string) => server.answer(path),
};
Object.assign(globalThis, page, { window: globalThis });

export const json = (data: unknown) => Response.json(data);

export function held() {
  const { promise, resolve } = Promise.withResolvers<Response>();
  return { response: promise, release: (data: unknown) => resolve(json(data)) };
}

export const settled = () => new Promise((resolve) => setTimeout(resolve, 5));

const START = Date.now() - 60 * 60 * 1000;

export const record = (seq: number, { level = "info", key }: { level?: Level; key?: string } = {}): RecordView => ({
  seq,
  source: "nas",
  signer: "nas",
  message: { id: `m${seq}`, time: new Date(START + seq * 1000).toISOString(), level, key, summary: `message ${seq}` },
});

export const question = (seq: number): RecordView => {
  const asked = record(seq);
  return { ...asked, message: { ...asked.message, form: { items: [{ label: "Update?", choices: ["Yes", "No"] }] } } };
};

export const topic = (key: string, seq: number, level: Level = "error"): TopicView => ({
  source: "nas",
  key,
  acknowledged: false,
  forgotten: false,
  state: record(seq, { level, key }),
});
