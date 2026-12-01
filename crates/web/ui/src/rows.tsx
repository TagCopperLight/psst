import { questionPath, topicPath } from "./router";
import type { RecordView, TopicView } from "./types";
import { ago, LevelTag, MessageBody, When } from "./ui";

export function TopicRow({ topic }: { topic: TopicView }) {
  const message = topic.state.message;
  return (
    <a class="row" href={topicPath(topic.source, topic.key)}>
      <LevelTag level={message.level} />
      <span class="where">
        {topic.source} · {topic.key}
      </span>
      <span class="what">{message.summary}</span>
      <span class="time">
        <When time={message.time} />
      </span>
    </a>
  );
}

export function QuestionRow({ record }: { record: RecordView }) {
  const message = record.message;
  return (
    <a class="row" href={questionPath(record.source, message.id)}>
      <LevelTag level="ask" />
      <span class="where">{message.key ? `${record.source} · ${message.key}` : record.source}</span>
      <span class="what">{message.summary}</span>
      <span class="time">{message.form?.expires ? `ends ${ago(message.form.expires)}` : <When time={message.time} />}</span>
    </a>
  );
}

export function MessageRow({ record, inTopic = false }: { record: RecordView; inTopic?: boolean }) {
  const message = record.message;
  const cells = (
    <>
      <LevelTag level={message.form ? "ask" : message.level} />
      {!inTopic && <span class="where">{[record.source, message.key].filter(Boolean).join(" · ")}</span>}
      <span class="what">{message.summary}</span>
      <span class="time">
        <When time={message.time} />
      </span>
    </>
  );
  if (message.body) {
    return (
      <details class="expand">
        <summary class="row">{cells}</summary>
        <MessageBody message={message} />
      </details>
    );
  }
  if (message.key && !inTopic) {
    return (
      <a class="row" href={topicPath(record.source, message.key)}>
        {cells}
      </a>
    );
  }
  return <div class="row">{cells}</div>;
}

export function RepeatedRow({ records }: { records: RecordView[] }) {
  if (records.length === 1) return <MessageRow record={records[0]} />;
  const record = records[0];
  const message = record.message;
  return (
    <details class="expand">
      <summary class="row">
        <LevelTag level={message.level} />
        <span class="where">{[record.source, message.key].filter(Boolean).join(" · ")}</span>
        <span class="what">
          {message.summary} <span class="dim">×{records.length}</span>
        </span>
        <span class="time">
          <When time={message.time} />
        </span>
      </summary>
      <p class="repeats dim">
        {records.map((one) => (
          <When time={one.message.time} />
        ))}
      </p>
    </details>
  );
}
