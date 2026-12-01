import { useEffect, useRef, useState } from "preact/hooks";

import { get, query } from "../api";
import { RepeatedRow } from "../rows";
import { go, location } from "../router";
import { arrived, sources } from "../state";
import { LEVELS, rank, type RecordView } from "../types";
import { Button, Empty, fail, Loading, parseTime, Seg } from "../ui";

const PAGE = 50;

interface Filter {
  text: string;
  source: string;
  level: string;
}

const read = (search: string): Filter => {
  const params = new URLSearchParams(search);
  return { text: params.get("text") ?? "", source: params.get("source") ?? "", level: params.get("level") ?? "" };
};

export function Timeline() {
  const filter = read(location.value.search);
  const [text, setText] = useState(filter.text);
  const [records, setRecords] = useState<RecordView[] | null>(null);
  const [more, setMore] = useState(false);
  const typing = useRef<number>(undefined);

  const load = async (before?: string) => {
    const { messages } = await get<{ messages: RecordView[] }>(`/api/history${query({ ...filter, before, limit: PAGE })}`);
    setRecords((shown) => (before && shown ? [...shown, ...messages] : messages));
    setMore(messages.length === PAGE);
  };
  useEffect(() => {
    load().catch(fail);
  }, [filter.text, filter.source, filter.level]);

  useEffect(() => {
    const record = arrived.value;
    const matches =
      record &&
      !filter.text &&
      (!filter.source || filter.source === record.source) &&
      (!filter.level || rank(record.message.level) >= rank(filter.level as never));
    if (matches) setRecords((shown) => (shown?.some((one) => one.seq === record.seq) ? shown : [record, ...(shown ?? [])]));
  }, [arrived.value]);

  const set = (change: Partial<Filter>) => go(`/timeline${query({ ...filter, ...change })}`, true);
  const names = new Set(sources.value);
  if (filter.source) names.add(filter.source);

  return (
    <div class="page timeline">
      <div class="filters">
        <input
          type="search"
          placeholder="Search"
          aria-label="Search messages"
          value={text}
          onInput={(event) => {
            const value = event.currentTarget.value;
            setText(value);
            clearTimeout(typing.current);
            typing.current = setTimeout(() => set({ text: value.trim() }), 250);
          }}
        />
        <select aria-label="Source" value={filter.source} onChange={(event) => set({ source: event.currentTarget.value })}>
          <option value="">every source</option>
          {[...names].map((name) => (
            <option value={name}>{name}</option>
          ))}
        </select>
        <Seg
          label="Lowest level"
          options={[["", "all"], ...LEVELS.slice(1).map((level): [string, string] => [level, level])]}
          value={filter.level}
          onChange={(level) => set({ level })}
        />
      </div>
      <div class="rows-list">
        {records === null && <Loading />}
        {records?.length === 0 && <Empty>No message matches</Empty>}
        {records && days(records).map(([day, groups]) => (
          <>
            <p class="divider">{day}</p>
            {groups.map((group) => (
              <RepeatedRow key={group[0].seq} records={group} />
            ))}
          </>
        ))}
      </div>
      {more && records && (
        <div class="more">
          <Button onClick={() => load(records.at(-1)!.message.time)}>Older</Button>
        </div>
      )}
    </div>
  );
}

const same = (a: RecordView, b: RecordView) =>
  a.source === b.source && a.message.key === b.message.key && a.message.level === b.message.level && a.message.summary === b.message.summary && !a.message.body;

function dayName(time: string) {
  const at = new Date(parseTime(time));
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (at.toDateString() === today.toDateString()) return "Today";
  if (at.toDateString() === yesterday.toDateString()) return "Yesterday";
  return at.toLocaleDateString([], { day: "numeric", month: "short", year: at.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

function days(records: RecordView[]) {
  const out: [string, RecordView[][]][] = [];
  for (const record of records) {
    const day = dayName(record.message.time);
    if (out.at(-1)?.[0] !== day) out.push([day, []]);
    const groups = out.at(-1)![1];
    const last = groups.at(-1);
    if (last && same(last[0], record)) last.push(record);
    else groups.push([record]);
  }
  return out;
}
