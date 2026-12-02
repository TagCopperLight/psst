import { Fragment } from "preact";
import { useCallback, useState } from "preact/hooks";

import { post } from "./api";
import { answerPath, sourcePath, topicPath } from "./router";
import { canAct, questionId, questions } from "./state";
import type { RecordView, TopicView } from "./types";
import { Button, Check, clock, Dot, fullTime, MessageBody, parseTime, Sheet, type Tone, Undo } from "./ui";

export function Crumb({ source, topicKey }: { source: string; topicKey?: string }) {
  return (
    <p class="crumb">
      <a href="/topics">Topics</a>
      <span class="crumb-sep">/</span>
      <a href={sourcePath(source)}>{source}</a>
      {topicKey && (
        <>
          <span class="crumb-sep">/</span>
          <a href={topicPath(source, topicKey)}>{topicKey}</a>
        </>
      )}
    </p>
  );
}

export const tone = ({ source, message }: RecordView): Tone =>
  message.form && questions.value.has(questionId(source, message.id)) ? "ask" : message.level;

export const toneName = (record: RecordView) => (tone(record) === "ask" ? "question" : record.message.level);

export function AckButton({ topic }: { topic: TopicView }) {
  if (!canAct.value) return null;
  const [label, path, Icon] = topic.acknowledged ? ["Unacknowledge", "/api/unacknowledge", Undo] : ["Acknowledge", "/api/acknowledge", Check];
  return (
    <Button class="icon" aria-label={label} title={label} onClick={() => post(path, { source: topic.source, key: topic.key })}>
      <Icon />
    </Button>
  );
}

export function Where({ source, topicKey, link = true }: { source: string; topicKey?: string; link?: boolean }) {
  if (!topicKey) return <span class="tag">{source}</span>;
  const inside = (
    <>
      <span class="tag-source">{source}</span>
      <span class="tag-key">{topicKey}</span>
    </>
  );
  return link ? (
    <a class="tag" href={topicPath(source, topicKey)}>
      {inside}
    </a>
  ) : (
    <span class="tag">{inside}</span>
  );
}


const fromLink = (event: Event) => Boolean((event.target as Element).closest("a"));

function MessageRow({ records, inTopic, open }: { records: RecordView[]; inTopic: boolean; open: () => unknown }) {
  const message = records[0].message;
  return (
    <div
      class="row message-row"
      role="button"
      tabIndex={0}
      onClick={(event) => fromLink(event) || open()}
      onKeyDown={(event) => (event.key === "Enter" || event.key === " ") && !fromLink(event) && (event.preventDefault(), open())}
    >
      <time class="clock" dateTime={message.time}>
        {inTopic ? stamp(message.time) : clock(message.time)}
      </time>
      <Dot tone={tone(records[0])} />
      <span class="what">
        <span class="summary">{message.summary}</span>
        {records.length > 1 && <span class="times">×{records.length}</span>}
      </span>
      {!inTopic && <Where source={records[0].source} topicKey={message.key} />}
    </div>
  );
}

export function MessageList({ records, inTopic = false }: { records: RecordView[]; inTopic?: boolean }) {
  const [opened, setOpened] = useState<RecordView[] | null>(null);
  const close = useCallback(() => setOpened(null), []);
  return (
    <div class={`messages ${inTopic ? "in-topic" : ""}`}>
      {days(records).map(([day, groups]) => (
        <Fragment key={day}>
          {!inTopic && <p class="day pinned">{day}</p>}
          {groups.map((group) => (
            <MessageRow key={group[0].seq} records={group} inTopic={inTopic} open={() => setOpened(group)} />
          ))}
        </Fragment>
      ))}
      {opened && <MessagePanel records={opened} inTopic={inTopic} close={close} />}
    </div>
  );
}

function MessagePanel({ records, inTopic, close }: { records: RecordView[]; inTopic: boolean; close: () => unknown }) {
  const record = records[0];
  const message = record.message;
  const keyless = !message.key && tone(record) === "ask";
  return (
    <Sheet label={message.summary} close={close}>
      <div class="sheet-head">
        <p class="sheet-level">
          <Dot tone={tone(record)} />
          <span class={`level-name ${tone(record)}`}>{toneName(record)}</span>
        </p>
        {!inTopic && <Where source={record.source} topicKey={message.key} />}
      </div>
      <time class="sheet-time" dateTime={message.time}>
        {fullTime(message.time)}
      </time>
      <h2 class="sheet-title">{message.summary}</h2>
      <MessageBody message={message} />
      {(record.signer !== record.source || records.length > 1) && (
        <p class="sheet-details">
          {record.signer !== record.source && (
            <span>
              Signed by <span class="signer">{record.signer}</span>
            </span>
          )}
          {records.length > 1 && (
            <span>
              Sent {records.length} times between {clock(records.at(-1)!.message.time)} and {clock(message.time)}
            </span>
          )}
        </p>
      )}
      {keyless && (
        <p class="sheet-links">
          <a class="button primary" href={answerPath(record)}>
            Answer the question
          </a>
        </p>
      )}
    </Sheet>
  );
}

const likeness = ({ seq, source, signer, message }: RecordView) =>
  message.form ? `question ${seq}` : JSON.stringify([source, signer, message.key, message.level, message.summary, message.body?.type, message.body?.data]);

function stamp(time: string) {
  const at = new Date(parseTime(time));
  if (at.toDateString() === new Date().toDateString()) return clock(time);
  return `${at.toLocaleDateString([], { day: "numeric", month: "short" })} ${clock(time)}`;
}

function dayName(time: string) {
  const at = new Date(parseTime(time));
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (at.toDateString() === today.toDateString()) return "Today";
  if (at.toDateString() === yesterday.toDateString()) return "Yesterday";
  return at.toLocaleDateString([], { weekday: "long", day: "numeric", month: "long", year: at.getFullYear() === today.getFullYear() ? undefined : "numeric" });
}

function days(records: RecordView[]) {
  const out: [string, RecordView[][]][] = [];
  let alike = new Map<string, RecordView[]>();
  for (const record of records) {
    const day = dayName(record.message.time);
    if (out.at(-1)?.[0] !== day) {
      out.push([day, []]);
      alike = new Map();
    }
    const key = likeness(record);
    const group = alike.get(key);
    if (group) group.push(record);
    else {
      alike.set(key, [record]);
      out.at(-1)![1].push(alike.get(key)!);
    }
  }
  return out;
}
