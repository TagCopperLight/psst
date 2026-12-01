import { useEffect, useState } from "preact/hooks";

import { get, post, query } from "../api";
import { MessageRow } from "../rows";
import { loadRules, ruleLabel, saveRules } from "../rules";
import { canAct, loaded, topicId, topics } from "../state";
import { RULES, type RecordView, type Rule, type Rules } from "../types";
import { Button, Confirm, Empty, Fact, fail, LevelTag, Loading, MessageBody, Section, When } from "../ui";

const PAGE = 30;

export function Topic({ source, topicKey }: { source: string; topicKey: string }) {
  const topic = topics.value.get(topicId(source, topicKey));
  const message = topic?.state.message;
  const act = (path: string) => post(path, { source, key: topicKey });

  return (
    <div class="page topic">
      <p class="crumb">
        <a href="/">Home</a>
      </p>
      <h1 class="title">
        {source} · {topicKey}
      </h1>
      {topic && message ? (
        <>
          <div class="state">
            <LevelTag level={message.level} />
            <span class="summary">{message.summary}</span>
            {topic.acknowledged && <span class="dim up">[Acknowledged]</span>}
            <span class="time">
              <When time={message.time} />
            </span>
          </div>
          {canAct.value && (
            <div class="actions">
              {!topic.acknowledged && <Button onClick={() => act("/api/acknowledge")}>Acknowledge</Button>}
              <Confirm onClick={() => act("/api/forget")}>Forget</Confirm>
            </div>
          )}
          <MessageBody message={message} />
          <div class="list facts">
            <Fact name="Signed by">{topic.state.signer}</Fact>
            <Fact name="Due">
              {topic.state.signer === "server" ? (
                <span class="bad-t up">
                  missed <When time={message.time} />
                </span>
              ) : message.due ? (
                <span class="up">
                  <When time={message.due} />
                </span>
              ) : (
                <span class="up">no deadline</span>
              )}
            </Fact>
            <TopicRule source={source} topicKey={topicKey} />
          </div>
        </>
      ) : loaded.value ? (
        <Empty>This topic is forgotten, or has no message yet</Empty>
      ) : (
        <Loading />
      )}
      <History source={source} topicKey={topicKey} />
    </div>
  );
}

function TopicRule({ source, topicKey }: { source: string; topicKey: string }) {
  const [rules, setRules] = useState<Rules | null>(null);
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    loadRules().then(setRules, fail);
  }, [source, topicKey]);
  if (!rules) return null;
  const current = rules.topics[source]?.[topicKey];
  const change = async (value: string) => {
    const keys = { ...rules.topics[source] };
    if (value) keys[topicKey] = value as Rule;
    else delete keys[topicKey];
    const topicRules = { ...rules.topics, [source]: keys };
    if (Object.keys(keys).length === 0) delete topicRules[source];
    const next = { ...rules, topics: topicRules };
    setSaving(true);
    try {
      await saveRules(next);
      setRules(next);
    } catch (error) {
      fail(error);
    } finally {
      setSaving(false);
    }
  };
  return (
    <Fact name="Notifies">
      <select
        aria-label="Notifications for this topic"
        disabled={!canAct.value || saving}
        value={current ?? ""}
        onChange={(event) => change(event.currentTarget.value)}
      >
        <option value="">as {source} ({ruleLabel(rules.sources[source] ?? rules.lowest)})</option>
        {RULES.map((rule) => (
          <option value={rule}>{ruleLabel(rule)}</option>
        ))}
      </select>
    </Fact>
  );
}

function History({ source, topicKey }: { source: string; topicKey: string }) {
  const [records, setRecords] = useState<RecordView[]>([]);
  const [more, setMore] = useState(false);
  const latest = topics.value.get(topicId(source, topicKey))?.state.seq;
  const load = async (before?: string) => {
    const { messages } = await get<{ messages: RecordView[] }>(`/api/history${query({ source, key: topicKey, before, limit: PAGE })}`);
    setRecords((shown) => (before ? [...shown, ...messages] : messages));
    setMore(messages.length === PAGE);
  };
  useEffect(() => {
    load().catch(fail);
  }, [source, topicKey, latest]);
  return (
    <Section title="History">
      <div class="rows-list">
        {records.map((record) => (
          <MessageRow key={record.seq} record={record} inTopic />
        ))}
      </div>
      {more && (
        <div class="more">
          <Button onClick={() => load(records.at(-1)!.message.time)}>Older</Button>
        </div>
      )}
    </Section>
  );
}
