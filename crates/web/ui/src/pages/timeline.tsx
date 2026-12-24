import { useEffect, useRef } from "preact/hooks";

import { query } from "../api";
import { Search, SourcePicker } from "../filters";
import { useHistory, withLive } from "../history";
import { LEVEL_NAMES } from "../rules";
import { MessageList } from "../rows";
import { go, location } from "../router";
import { arrived, forgotten } from "../state";
import { type Level, rank } from "../types";
import { Empty, Loading, PageHead, Seg, SkeletonRows } from "../ui";

interface Filter {
  text: string;
  source: string;
  level: Level;
}

const read = (search: string): Filter => {
  const params = new URLSearchParams(search);
  return { text: params.get("text") ?? "", source: params.get("source") ?? "", level: (params.get("level") as Level | null) ?? "info" };
};

export function Timeline() {
  const filter = read(location.value.search);
  const { records, change, end } = useHistory({ text: filter.text, source: filter.source, level: filter.level });
  const before = useRef(arrived.value);

  useEffect(() => {
    const record = arrived.value;
    const matches =
      record &&
      record !== before.current &&
      !filter.text &&
      (!filter.source || filter.source === record.source) &&
      rank(record.message.level) >= rank(filter.level);
    if (matches) change((shown) => withLive(shown, record));
  }, [arrived.value]);

  useEffect(() => {
    const gone = forgotten.value;
    if (gone) change((shown) => shown.filter((one) => one.source !== gone.source || one.message.key !== gone.key));
  }, [forgotten.value]);

  const set = (change: Partial<Filter>) => {
    const next = { ...filter, ...change };
    go(`/timeline${query({ ...next, level: next.level === "info" ? "" : next.level })}`, true);
  };

  return (
    <div class="page timeline">
      <PageHead
        title="Timeline"
        search={<Search label="Search messages" value={filter.text} onSearch={(text) => set({ text })} />}
        filters={[
          { label: "Source", control: <SourcePicker value={filter.source} onChange={(source) => set({ source })} /> },
          {
            label: "Level",
            control: (
              <Seg<Level>
                label="Lowest level"
                options={(["info", "warn", "error", "debug"] as const).map((level) => [level, LEVEL_NAMES[level]])}
                value={filter.level}
                onChange={(level) => set({ level })}
              />
            ),
          },
        ]}
        active={filter.source !== "" || filter.level !== "info"}
        reset={() => set({ source: "", level: "info" })}
      />
      {records === null && (
        <Loading>
          <SkeletonRows count={8} />
        </Loading>
      )}
      {records?.length === 0 && <Empty>No message matches</Empty>}
      {records && <MessageList records={records} />}
      {end}
    </div>
  );
}
