import { signal } from "@preact/signals";
import type { ComponentChildren } from "preact";

import { useActivity, WEEK } from "../activity";
import { query } from "../api";
import { Search, SourcePicker } from "../filters";
import { go, location, topicPath } from "../router";
import { KeyText, tone } from "../rows";
import { loaded, topicId, topicSources, topics } from "../state";
import { isProblem, LEVELS, type TopicView, worstFirst } from "../types";
import { BodyMark, Dot, Empty, Loading, PageHead, Seg, SkeletonRows, Strip, type Tone, When } from "../ui";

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

interface Group {
  id: string;
  parent: string;
  members: TopicView[];
}

const TONES: Tone[] = [...LEVELS, "ask"];
const worse = (a: Tone | null, b: Tone | null) => (b && (!a || TONES.indexOf(b) > TONES.indexOf(a)) ? b : a);

const needsSomeone = (topic: TopicView) => (isProblem(topic) && !topic.acknowledged) || tone(topic.state) === "ask";

const parentOf = (key: string) => key.split("/").slice(0, -1).join("/");

function byParent(source: string, members: TopicView[]): Group[] {
  const groups = new Map<string, TopicView[]>();
  for (const topic of members) {
    const parent = parentOf(topic.key) || topic.key;
    groups.set(parent, [...(groups.get(parent) ?? []), topic]);
  }
  return [...groups.entries()]
    .map(([parent, topics]) => ({ id: topicId(source, parent), parent, members: topics.sort(order) }))
    .sort((a, b) => order(a.members[0], b.members[0]));
}

const toggled = signal(new Set<string>());

export function Topics() {
  const filter = read(location.value.search);
  const activity = useActivity(WEEK);
  const set = (change: Partial<Filter>) => {
    const next = { ...filter, ...change };
    go(`/topics${query({ ...next, show: next.show === "all" ? undefined : next.show })}`, true);
  };
  const toggle = (id: string) => {
    const next = new Set(toggled.value);
    if (!next.delete(id)) next.add(id);
    toggled.value = next;
  };
  const narrowed = filter.text !== "" || filter.show !== "all";
  const shown = [...topics.value.values()].filter(keeps(filter));
  const sources = new Map<string, TopicView[]>();
  for (const topic of shown) sources.set(topic.source, [...(sources.get(topic.source) ?? []), topic]);
  const bins = (topic: TopicView) => activity?.bins(topicId(topic.source, topic.key));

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
        <Loading>
          <SkeletonRows count={8} />
        </Loading>
      ) : sources.size === 0 ? (
        <Empty>No topic matches</Empty>
      ) : (
        <>
          {[...sources.entries()]
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([source, members], index) => (
              <section class="group" key={source}>
                <div class="group-head pinned">
                  <h2>{source}</h2>
                  {index === 0 && <span class="strip-caption">Last 7 days</span>}
                </div>
                {byParent(source, members).map((group) =>
                  group.members.length === 1 ? (
                    <TopicRow key={group.id} topic={group.members[0]} name={<KeyText value={group.members[0].key} />} bins={bins(group.members[0])} />
                  ) : (
                    <GroupRows key={group.id} group={group} open={narrowed || group.members.some(needsSomeone) !== toggled.value.has(group.id)} toggle={() => toggle(group.id)} bins={bins} />
                  ),
                )}
              </section>
            ))}
        </>
      )}
    </div>
  );
}

function summary(members: TopicView[]) {
  const count = (test: (topic: TopicView) => boolean, one: string, many: string) => {
    const found = members.filter(test).length;
    return found === 0 ? null : `${found} ${found === 1 ? one : many}`;
  };
  const parts = [
    count((topic) => tone(topic.state) === "ask", "question", "questions"),
    count((topic) => isProblem(topic) && !topic.acknowledged, "problem", "problems"),
    count((topic) => isProblem(topic) && topic.acknowledged, "acknowledged", "acknowledged"),
  ].filter(Boolean);
  return `${members.length} topics · ${parts.length ? parts.join(", ") : "all fine"}`;
}

function GroupRows({ group, open, toggle, bins }: { group: Group; open: boolean; toggle: () => unknown; bins: (topic: TopicView) => (Tone | null)[] | undefined }) {
  const face = group.members.find(needsSomeone) ?? group.members[0];
  const newest = group.members.reduce((a, b) => (b.state.message.time > a.state.message.time ? b : a));
  const all = group.members.map(bins);
  const merged = all.every(Boolean) ? all[0]!.map((_, index) => all.reduce<Tone | null>((worst, one) => worse(worst, one![index]), null)) : undefined;
  return (
    <>
      <button type="button" class={`row topic-row topic-group ${open ? "open" : ""}`} aria-expanded={open} onClick={toggle}>
        <Dot tone={tone(face.state)} hollow={face.acknowledged && isProblem(face)} />
        <span class="name">
          <span class="key">
            <span class="chevron" aria-hidden="true" />
            <KeyText value={group.parent} />
          </span>
          <span class="summary">{summary(group.members)}</span>
        </span>
        {merged ? <Strip bins={merged} /> : <span class="strip" />}
        <span class="age">
          <When time={newest.state.message.time} />
        </span>
      </button>
      {open && (
        <div class="group-members">
          {group.members.map((topic) => (
            <TopicRow key={topicId(topic.source, topic.key)} topic={topic} name={topic.key.split("/").at(-1)} bins={bins(topic)} />
          ))}
        </div>
      )}
    </>
  );
}

function TopicRow({ topic, name, bins }: { topic: TopicView; name: ComponentChildren; bins?: (Tone | null)[] }) {
  const message = topic.state.message;
  return (
    <a class="row topic-row" href={topicPath(topic.source, topic.key)} title={`${topic.source} / ${topic.key}`}>
      <Dot tone={tone(topic.state)} hollow={topic.acknowledged && isProblem(topic)} />
      <span class="name">
        <span class="key">{name}</span>
        <span class="summary">{message.summary}</span>
        <BodyMark body={message.body} />
      </span>
      {bins ? <Strip bins={bins} /> : <span class="strip" />}
      <span class="age">
        <When time={message.time} />
      </span>
    </a>
  );
}
