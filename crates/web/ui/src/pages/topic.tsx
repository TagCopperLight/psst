import { useEffect, useState } from "preact/hooks";

import { MONTH, useActivity } from "../activity";
import { AnswerForm } from "../answer";
import { follow, post } from "../api";
import { useHistory } from "../history";
import { AckButton, Crumb, KeyTitle, MessageList, tone, toneName } from "../rows";
import { RULES_PATH, ruleLabel, saveRules, RULE_OR_DEFAULT_OPTIONS, withTopicRule } from "../rules";
import { canAct, loaded, topicId, topics } from "../state";
import type { Rule, Rules } from "../types";
import { Bell, BellOff, Card, Empty, fail, Loading, Menu, MessageBody, Section, SkeletonRows, Strip, Trash, When } from "../ui";

export function Topic({ source, topicKey }: { source: string; topicKey: string }) {
  const id = topicId(source, topicKey);
  const topic = topics.value.get(id);
  const message = topic?.state.message;
  const asking = topic && tone(topic.state) === "ask";
  const activity = useActivity(MONTH);

  return (
    <div class="page topic">
      <Crumb source={source} />
      <div class="page-head-row">
        <h1 class="page-title">
          <KeyTitle value={topicKey} />
        </h1>
        {topic && <TopicTools source={source} topicKey={topicKey} />}
      </div>
      {topic && message ? (
        <>
          <Card
            tone={tone(topic.state)}
            head={
              <>
                <span class="tag">{toneName(topic.state)}</span>
                {topic.acknowledged && <span class="tag">acknowledged</span>}
              </>
            }
            time={
              <>
                <When time={message.time} />
                {asking && message.form?.expires ? (
                  <>
                    {" · ends "}
                    <When time={message.form.expires} />
                  </>
                ) : (
                  message.due && (
                    <>
                      {" · next "}
                      <When time={message.due} />
                    </>
                  )
                )}
              </>
            }
            summary={message.summary}
            action={<AckButton topic={topic} />}
          />
          {message.body && (
            <div class="topic-body">
              <MessageBody record={topic.state} />
            </div>
          )}
          {asking && <AnswerForm key={message.id} record={topic.state} />}
        </>
      ) : loaded.value ? (
        <Empty>This topic is forgotten, or has no message yet</Empty>
      ) : (
        <Loading />
      )}
      {activity && (
        <Section title="Last 30 days">
          <Strip bins={activity.bins(id)} />
        </Section>
      )}
      <History source={source} topicKey={topicKey} />
    </div>
  );
}

function TopicTools({ source, topicKey }: { source: string; topicKey: string }) {
  const [rules, setRules] = useState<Rules | null>(null);
  const [forgetting, setForgetting] = useState(false);
  useEffect(() => {
    follow<Rules>(RULES_PATH, setRules).catch(fail);
  }, [source, topicKey]);
  if (!rules) return null;
  const rule = rules.topics[source]?.[topicKey] ?? "";
  const face = rule && (
    <span class="rule-face">
      {rule === "mute" ? <BellOff /> : <Bell />}
      {ruleLabel(rule)}
    </span>
  );
  const change = async (value: Rule | "") => {
    const next = withTopicRule(rules, source, topicKey, value);
    try {
      await saveRules(next);
      setRules(next);
    } catch (error) {
      fail(error);
    }
  };
  return (
    <div class="page-tools">
      {!canAct.value && face}
      {canAct.value && (
        <Menu label="Topic actions" face={face}>
          {(close) => (
            <>
              <p class="menu-label">Notifies</p>
              {RULE_OR_DEFAULT_OPTIONS.map(([value, text]) => (
                <button
                  type="button"
                  role="menuitemradio"
                  aria-checked={value === rule}
                  onClick={() => {
                    close();
                    if (value !== rule) change(value);
                  }}
                >
                  {text}
                </button>
              ))}
              <hr class="menu-line" />
              <button
                type="button"
                role="menuitem"
                class={`menu-danger ${forgetting ? "sure" : ""}`}
                onClick={() => (forgetting ? post("/api/forget", { source, key: topicKey }).then(close, fail) : setForgetting(true))}
              >
                <Trash />
                {forgetting ? "Confirm" : "Forget topic"}
              </button>
            </>
          )}
        </Menu>
      )}
    </div>
  );
}

function History({ source, topicKey }: { source: string; topicKey: string }) {
  const { records, end } = useHistory({ source, key: topicKey }, topics.value.get(topicId(source, topicKey))?.state.seq);
  return (
    <Section title="History">
      {records ? (
        <MessageList records={records} inTopic />
      ) : (
        <Loading>
          <SkeletonRows count={5} />
        </Loading>
      )}
      {end}
    </Section>
  );
}
