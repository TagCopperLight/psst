import { AckButton, tone, Where } from "../rows";
import { answerPath, topicPath } from "../router";
import { cut, loaded, questionId, questions, topics } from "../state";
import { isProblem, type TopicView, worstFirst } from "../types";
import { Card, Loading, Section, SkeletonCards, When } from "../ui";

export function Home() {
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

  return (
    <div class="page home">
      {asked.length + fresh.length === 0 && <h1 class="home-note">All quiet</h1>}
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
    </div>
  );
}
