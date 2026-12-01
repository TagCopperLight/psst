import { QuestionRow, TopicRow } from "../rows";
import { connected, loaded, loadedAt, online, questionId, questions, stale, topics } from "../state";
import { rank, type TopicView } from "../types";
import { ago, Empty, Loading, Section } from "../ui";

const loud = (topic: TopicView) => rank(topic.state.message.level) >= rank("warn");
const byLevel = (a: TopicView, b: TopicView) =>
  rank(b.state.message.level) - rank(a.state.message.level) || b.state.message.time.localeCompare(a.state.message.time);

export function Home() {
  const asking = (topic: TopicView) => questions.value.has(questionId(topic.source, topic.state.message.id));
  const all = [...topics.value.values()].filter((topic) => !asking(topic));
  const fresh = all.filter((topic) => loud(topic) && !topic.acknowledged).sort(byLevel);
  const seen = all.filter((topic) => loud(topic) && topic.acknowledged).sort(byLevel);
  const quiet = all.filter((topic) => !loud(topic));
  const healthy = new Map<string, number>();
  for (const topic of quiet) healthy.set(topic.source, (healthy.get(topic.source) ?? 0) + 1);
  const asked = [...questions.value.values()];

  return (
    <div class="page home">
      <Verdict asked={asked.length} fresh={fresh} healthy={quiet.length} />
      {asked.length > 0 && (
        <Section id="questions" title={`Questions · ${asked.length}`}>
          <div class="rows-list">{asked.map((record) => <QuestionRow record={record} />)}</div>
        </Section>
      )}
      {fresh.length > 0 && (
        <Section id="problems" title={`Problems · ${fresh.length}`}>
          <div class="rows-list">{fresh.map((topic) => <TopicRow topic={topic} />)}</div>
        </Section>
      )}
      {seen.length > 0 && (
        <Section title={`Acknowledged · ${seen.length}`}>
          <div class="rows-list">{seen.map((topic) => <TopicRow topic={topic} />)}</div>
        </Section>
      )}
      <Section title="Healthy">
        {!loaded.value ? (
          connected.value && online.value ? <Loading /> : <Empty>Nothing loaded yet</Empty>
        ) : healthy.size === 0 ? (
          <Empty>No healthy topic yet</Empty>
        ) : (
          <div class="list">
            {[...healthy.entries()]
              .sort(([a], [b]) => a.localeCompare(b))
              .map(([source, count]) => (
                <a class="kv" href={`/timeline?source=${encodeURIComponent(source)}`}>
                  <span class="k">{source}</span>
                  <span class="v up">{count} ok</span>
                </a>
              ))}
          </div>
        )}
      </Section>
    </div>
  );
}

function Verdict({ asked, fresh, healthy }: { asked: number; fresh: TopicView[]; healthy: number }) {
  const since = stale.value ?? loadedAt.value;
  const shown = since ? ` · ${ago(since)}` : "";
  if (!online.value || !connected.value) {
    return (
      <div class="hero">
        <p class="big bad">
          {online.value ? "No server" : "Offline"}
          <small>Showing what it last loaded{shown}</small>
        </p>
      </div>
    );
  }
  const errors = fresh.filter((topic) => topic.state.message.level === "error").length;
  const warnings = fresh.length - errors;
  const waiting = asked + fresh.length;
  if (waiting === 0) {
    return (
      <div class="hero">
        <p class="big good">
          All quiet<small>{healthy} {healthy === 1 ? "topic" : "topics"} healthy</small>
        </p>
      </div>
    );
  }
  const counts = [
    [asked, "question", "questions", "ask", "#questions"],
    [errors, "error", "errors", "error", "#problems"],
    [warnings, "warning", "warnings", "warn", "#problems"],
  ] as const;
  return (
    <div class="hero">
      <p class="big">
        <span class="signal" aria-hidden="true" />
        {waiting}
        <small>{waiting === 1 ? "needs you" : "need you"}</small>
      </p>
      <p class="keys">
        {counts
          .filter(([count]) => count > 0)
          .map(([count, one, many, kind, href]) => (
            <a href={href} class="key">
              <span class={`dot ${kind}`} />
              {count} {count === 1 ? one : many}
            </a>
          ))}
      </p>
    </div>
  );
}
