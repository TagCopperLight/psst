import { useCallback, useState } from "preact/hooks";

import { AckButton, likeness, MessagePanel, tone, Where } from "../rows";
import { answerPath, topicPath } from "../router";
import { alerts, cut, loaded, questionId, questions, topics } from "../state";
import { isProblem, type RecordView, type TopicView, worstFirst } from "../types";
import { BodyMark, Card, Loading, now, parseTime, Section, SkeletonCards, When } from "../ui";

const DAY = 24 * 60 * 60 * 1000;

function groupAlerts(records: RecordView[]) {
  const out: RecordView[][] = [];
  let previous = "";
  for (const record of records) {
    const key = likeness(record);
    if (out.length > 0 && key === previous) out.at(-1)!.push(record);
    else {
      previous = key;
      out.push([record]);
    }
  }
  return out;
}

export function Home() {
  const [opened, setOpened] = useState<RecordView[] | null>(null);
  const close = useCallback(() => setOpened(null), []);

  if (!loaded.value) {
    return (
      <div class="page home">
        {cut.value ? (
          <h1 class="home-note">{cut.value}</h1>
        ) : (
          <Loading>
            <SkeletonCards count={4} />
          </Loading>
        )}
      </div>
    );
  }
  const asking = (topic: TopicView) => questions.value.has(questionId(topic.source, topic.state.message.id));
  const fresh = [...topics.value.values()].filter((topic) => !asking(topic) && isProblem(topic) && !topic.acknowledged).sort(worstFirst);
  const asked = [...questions.value.values()];
  const since = now.value - DAY;
  const recent = groupAlerts(alerts.value.filter((record) => parseTime(record.message.time) >= since));

  return (
    <div class="page home">
      {asked.length + fresh.length + recent.length === 0 && <h1 class="home-note">All quiet</h1>}
      {asked.length > 0 && (
        <Section title="Questions">
          <div class="cards">
            {asked.map((record) => {
              const expires = record.message.form?.expires;
              return (
                <Card
                  tone={tone(record)}
                  href={answerPath(record)}
                  head={<Where source={record.source} topicKey={record.message.key} />}
                  time={expires ? <>ends <When time={expires} /></> : <When time={record.message.time} />}
                  summary={record.message.summary}
                />
              );
            })}
          </div>
        </Section>
      )}
      {fresh.length > 0 && (
        <Section title="Problems">
          <div class="cards">
            {fresh.map((topic) => (
              <Card
                tone={tone(topic.state)}
                href={topicPath(topic.source, topic.key)}
                head={<Where source={topic.source} topicKey={topic.key} />}
                time={<When time={topic.state.message.time} />}
                summary={topic.state.message.summary}
                action={<AckButton topic={topic} />}
              />
            ))}
          </div>
        </Section>
      )}
      {recent.length > 0 && (
        <Section title="Recent alerts" tools={<a class="button quiet" href="/timeline?level=warn">Timeline</a>}>
          <div class="cards">
            {recent.map((group) => {
              const record = group[0];
              return (
                <Card
                  key={record.seq}
                  tone={tone(record)}
                  onClick={() => setOpened(group)}
                  head={
                    <>
                      <Where source={record.source} />
                      {group.length > 1 && <span class="tag">×{group.length}</span>}
                      <BodyMark body={record.message.body} />
                    </>
                  }
                  time={<When time={record.message.time} />}
                  summary={record.message.summary}
                />
              );
            })}
          </div>
        </Section>
      )}
      {opened && <MessagePanel records={opened} close={close} />}
    </div>
  );
}
