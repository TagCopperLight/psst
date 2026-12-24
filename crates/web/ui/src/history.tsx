import { signal } from "@preact/signals";
import { useEffect, useRef } from "preact/hooks";

import { follow, get, query, refresh } from "./api";
import { opened } from "./state";
import type { RecordView } from "./types";
import { fail, SkeletonRows } from "./ui";

const PAGE = 100;
const AHEAD = 3;

interface Kept {
  records: RecordView[];
  more: boolean;
}
type Page = { messages: RecordView[] };
type Change = (records: RecordView[]) => RecordView[];

export const pages = signal(new Map<string, Kept>());
const reading = new Map<string, Change[]>();

const keep = (path: string, change: (kept: Kept | undefined) => Kept | undefined) => {
  const next = change(pages.value.get(path));
  if (next) pages.value = new Map(pages.value).set(path, next);
};

function merge(kept: Kept | undefined, first: RecordView[]): Kept {
  const last = first.at(-1);
  const joint = kept && last ? kept.records.findIndex((one) => one.seq === last.seq) : -1;
  if (!kept || first.length < PAGE || joint === -1) return { records: first, more: first.length === PAGE };
  return { records: [...first, ...kept.records.slice(joint + 1)], more: kept.more };
}

export function change(path: string, update: Change) {
  reading.get(path)?.push(update);
  keep(path, (kept) => kept && { ...kept, records: update(kept.records) });
}

export async function read(path: string, searching = false) {
  const missed: Change[] = [];
  const show = ({ messages }: Page) =>
    keep(path, (kept) => {
      const { records, more } = merge(kept, messages);
      return { records: missed.reduce((shown, update) => update(shown), records), more };
    });
  reading.set(path, missed);
  try {
    if (searching) show(await get<Page>(path));
    else if (pages.value.has(path)) show(await refresh<Page>(path));
    else await follow<Page>(path, show);
  } finally {
    if (reading.get(path) === missed) reading.delete(path);
  }
}

export const withLive = (shown: RecordView[], record: RecordView) => (shown.every((one) => one.seq < record.seq) ? [record, ...shown] : shown);

export function useHistory(filter: Record<string, string>, latest?: number) {
  const path = `/api/history${query({ ...filter, limit: PAGE })}`;
  const page = pages.value.get(path);
  const end = useRef<HTMLDivElement>(null);
  const loading = useRef(false);
  const asked = useRef<number>(undefined);

  const first = () => {
    read(path, Boolean(filter.text)).catch(fail);
  };
  const older = async (before: string) => {
    loading.current = true;
    try {
      const { messages } = await get<Page>(`/api/history${query({ ...filter, before, limit: PAGE })}`);
      keep(path, (kept) => kept && { records: [...kept.records, ...messages], more: messages.length === PAGE });
    } finally {
      loading.current = false;
    }
  };

  useEffect(first, [path, opened.value]);
  useEffect(() => {
    if (!page || !latest || asked.current === latest || page.records.some((one) => one.seq === latest)) return;
    asked.current = latest;
    first();
  }, [page, latest]);

  useEffect(() => {
    if (!page?.more) return;
    const check = () => {
      const target = end.current;
      if (!target || loading.current || target.getBoundingClientRect().top > innerHeight * AHEAD) return;
      older(page.records.at(-1)!.message.time).catch(fail);
    };
    check();
    addEventListener("scroll", check, { passive: true });
    addEventListener("resize", check);
    return () => {
      removeEventListener("scroll", check);
      removeEventListener("resize", check);
    };
  }, [page]);

  return {
    records: page?.records ?? null,
    change: (update: Change) => change(path, update),
    end: page?.more && (
      <div ref={end}>
        <SkeletonRows count={2} />
      </div>
    ),
  };
}
