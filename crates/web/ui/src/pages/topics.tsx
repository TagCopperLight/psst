import { useActivity, WEEK } from "../activity";
import { query } from "../api";
import { Search, SourcePicker } from "../filters";
import { go, location, topicPath } from "../router";
import { KeyText, tone } from "../rows";
import { loaded, topicId, topicSources, topics } from "../state";
import { isProblem, type TopicView, worstFirst } from "../types";
import { BodyMark, Dot, Empty, Loading, PageHead, Seg, Strip, type Tone, When } from "../ui";

const SHOWN = ["all", "problems", "acknowledged"] as const;
type Shown = (typeof SHOWN)[number];

interface Filter {
  source: string;
  show: Shown;
  text: string;
}

const read = (search: string): Filter => {
  const params = new URLSearchParams(search);
  const show = params.get("show") as Shown;
  return { source: params.get("source") ?? "", show: SHOWN.includes(show) ? show : "all", text: params.get("text") ?? "" };
};

const keeps = (filter: Filter) => (topic: TopicView) => {
  const words = filter.text.toLowerCase().split(/\s+/).filter(Boolean);
  const haystack = `${topic.source} ${topic.key} ${topic.state.message.summary}`.toLowerCase();
  return (
    (!filter.source || topic.source === filter.source) &&
    (filter.show === "all" || (isProblem(topic) && (filter.show === "problems" || topic.acknowledged))) &&
    words.every((word) => haystack.includes(word))
  );
};

const order = (a: TopicView, b: TopicView) =>
  Number(isProblem(b)) - Number(isProblem(a)) || (isProblem(a) ? worstFirst(a, b) : a.key.localeCompare(b.key));

export function Topics() {
  const filter = read(location.value.search);
  const activity = useActivity(WEEK);
  const set = (change: Partial<Filter>) => {
    const next = { ...filter, ...change };
    go(`/topics${query({ ...next, show: next.show === "all" ? undefined : next.show })}`, true);
  };
  const shown = [...topics.value.values()].filter(keeps(filter));
  const groups = new Map<string, TopicView[]>();
  for (const topic of shown) groups.set(topic.source, [...(groups.get(topic.source) ?? []), topic]);

  return (
    <div class="page topics">
      <PageHead
        title="Topics"
        search={<Search label="Search topics" value={filter.text} onSearch={(text) => set({ text })} />}
        filters={[
          { label: "Source", control: <SourcePicker value={filter.source} options={topicSources.value} onChange={(source) => set({ source })} /> },
          { label: "Show", control: <Seg label="Which topics" options={SHOWN.map((one): [Shown, string] => [one, one[0].toUpperCase() + one.slice(1)])} value={filter.show} onChange={(show) => set({ show })} /> },
        ]}
        active={filter.source !== "" || filter.show !== "all"}
        reset={() => set({ source: "", show: "all" })}
      />
      {!loaded.value ? (
        <Loading />
      ) : groups.size === 0 ? (
        <Empty>No topic matches</Empty>
      ) : (
        <>
          {[...groups.entries()]
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([source, members], index) => (
              <section class="group" key={source}>
                <div class="group-head pinned">
                  <h2>{source}</h2>
                  {index === 0 && <span class="strip-caption">Last 7 days</span>}
                </div>
                {members.sort(order).map((topic) => (
                  <TopicRow key={topicId(topic.source, topic.key)} topic={topic} bins={activity?.bins(topicId(topic.source, topic.key))} />
                ))}
              </section>
            ))}
        </>
      )}
    </div>
  );
}

function TopicRow({ topic, bins }: { topic: TopicView; bins?: (Tone | null)[] }) {
  const message = topic.state.message;
  return (
    <a class="row topic-row" href={topicPath(topic.source, topic.key)}>
      <Dot tone={tone(topic.state)} hollow={topic.acknowledged && isProblem(topic)} />
      <span class="key">
        <KeyText value={topic.key} />
      </span>
      {bins ? <Strip bins={bins} /> : <span class="strip" />}
      <span class="age">
        <When time={message.time} />
      </span>
      <span class="what">
        <span class="summary">{message.summary}</span>
        <BodyMark body={message.body} />
      </span>
    </a>
  );
}
