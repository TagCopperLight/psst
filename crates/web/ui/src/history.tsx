import { useEffect, useRef, useState } from "preact/hooks";

import { get, query } from "./api";
import type { RecordView } from "./types";
import { fail } from "./ui";

const PAGE = 100;
const AHEAD = 3;

export function useHistory(filter: Record<string, string>, latest?: number) {
  const [records, setRecords] = useState<RecordView[] | null>(null);
  const [more, setMore] = useState(false);
  const end = useRef<HTMLDivElement>(null);
  const loading = useRef(false);
  const run = useRef(0);

  const load = async (before?: string) => {
    const asked = run.current;
    loading.current = true;
    try {
      const { messages } = await get<{ messages: RecordView[] }>(`/api/history${query({ ...filter, before, limit: PAGE })}`);
      if (run.current !== asked) return;
      setRecords((old) => (before && old ? [...old, ...messages] : messages));
      setMore(messages.length === PAGE);
    } finally {
      if (run.current === asked) loading.current = false;
    }
  };

  useEffect(() => {
    run.current += 1;
    load().catch(fail);
  }, [...Object.values(filter), latest]);

  useEffect(() => {
    if (!more || !records?.length) return;
    const check = () => {
      const target = end.current;
      if (!target || loading.current || target.getBoundingClientRect().top > innerHeight * AHEAD) return;
      load(records.at(-1)!.message.time).catch(fail);
    };
    check();
    addEventListener("scroll", check, { passive: true });
    addEventListener("resize", check);
    return () => {
      removeEventListener("scroll", check);
      removeEventListener("resize", check);
    };
  }, [more, records]);

  return { records, setRecords, end: more && <div class="history-end" ref={end} /> };
}
