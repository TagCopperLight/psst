import { useState } from "preact/hooks";

import { post } from "../api";
import { topicPath } from "../router";
import { canAct, forgetQuestion, loaded, me, questionId, questions } from "../state";
import type { RecordView } from "../types";
import { Button, Confirm, Loading, MessageBody, When } from "../ui";

type Ended = { summary: string; how: string };

export function Question({ source, id }: { source: string; id: string }) {
  const record = questions.value.get(questionId(source, id));
  const [ended, setEnded] = useState<Ended | null>(null);

  if (ended) {
    return (
      <div class="page question">
        <Crumb source={source} />
        <h1 class="title">{ended.summary}</h1>
        <p class="result">{ended.how}</p>
        <p class="more">
          <a href="/">Back home</a>
        </p>
      </div>
    );
  }
  if (!record) {
    return (
      <div class="page question">
        <Crumb source={source} />
        {loaded.value ? <p class="result">[Ended] This question was answered, dismissed or replaced.</p> : <Loading />}
      </div>
    );
  }
  const finish = (how: string) => {
    setEnded({ summary: record.message.summary, how });
    forgetQuestion(source, id);
  };
  return <Open record={record} finish={finish} />;
}

function Crumb({ source, topic }: { source: string; topic?: string }) {
  return (
    <p class="crumb">
      <a href="/">Home</a> / {source}
      {topic && (
        <>
          {" / "}
          <a href={topicPath(source, topic)}>{topic}</a>
        </>
      )}
    </p>
  );
}

function Open({ record, finish }: { record: RecordView; finish: (how: string) => void }) {
  const [chosen, setChosen] = useState<Record<number, string>>({});
  const message = record.message;
  const form = message.form!;
  const source = record.source;
  const acts = canAct.value;
  const picked = form.items.map((_, index) => chosen[index]);
  const complete = picked.every(Boolean);
  const send = async (path: string, extra: object, how: string) => {
    await post(path, { source, question: message.id, ...extra });
    finish(how);
  };

  return (
    <div class="page question">
      <Crumb source={source} topic={message.key} />
      <h1 class="title">{message.summary}</h1>
      <p class="dim">
        Asked <When time={message.time} />
        {form.expires && (
          <>
            {" · ends "}
            <When time={form.expires} />
          </>
        )}
      </p>
      <MessageBody message={message} />
      {acts ? (
        <form class="form" onSubmit={(event) => event.preventDefault()}>
          {form.items.map((item, index) => (
            <fieldset class="item">
              <legend>{item.label}</legend>
              <div class="choices">
                {item.choices.map((choice) => (
                  <label class="choice">
                    <input
                      type="radio"
                      name={`item-${index}`}
                      value={choice}
                      checked={chosen[index] === choice}
                      onChange={() => setChosen({ ...chosen, [index]: choice })}
                    />
                    <span>{choice}</span>
                  </label>
                ))}
              </div>
            </fieldset>
          ))}
          {!complete && <p class="dim small hint">Pick an answer for each item.</p>}
          <div class="actions">
            <Button
              class="primary"
              disabled={!complete}
              onClick={() =>
                send("/api/answer", { choices: picked }, "[Answered] The source acts on it and reports back.")
              }
            >
              {complete ? `Answer: ${picked.join(", ")}` : "Answer"}
            </Button>
            <Confirm onClick={() => send("/api/dismiss", {}, "[Dismissed] The source learns no one answered.")}>
              Dismiss
            </Confirm>
          </div>
        </form>
      ) : (
        <>
          <div class="form">
            {form.items.map((item) => (
              <div class="item">
                <p class="legend">{item.label}</p>
                <p class="choices dim up">
                  {item.choices.map((choice) => (
                    <span>{choice}</span>
                  ))}
                </p>
              </div>
            ))}
          </div>
          <p class="dim note">
            {me.value?.device.acts
              ? "Answering waits for the connection to come back."
              : "This device only reads. Answer from a device that acts."}
          </p>
        </>
      )}
    </div>
  );
}
