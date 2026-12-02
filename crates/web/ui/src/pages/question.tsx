import { useState } from "preact/hooks";

import { AnswerForm } from "../answer";
import { Crumb } from "../rows";
import { loaded, questionId, questions } from "../state";
import { Fact, Loading, MessageBody, When } from "../ui";

type Ended = { summary: string; how: string };

export function Question({ source, id }: { source: string; id: string }) {
  const record = questions.value.get(questionId(source, id));
  const [ended, setEnded] = useState<Ended | null>(null);

  if (ended) {
    return (
      <div class="page question">
        <Crumb source={source} />
        <h1 class="page-title">{ended.summary}</h1>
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
        {loaded.value ? <p class="result">This question was answered, dismissed or replaced.</p> : <Loading />}
      </div>
    );
  }
  const message = record.message;
  return (
    <div class="page question">
      <Crumb source={source} topicKey={message.key} />
      <h1 class="page-title">{message.summary}</h1>
      <dl class="facts">
        <Fact name="Asked">
          <When time={message.time} />
        </Fact>
        {message.form?.expires && (
          <Fact name="Ends">
            <When time={message.form.expires} />
          </Fact>
        )}
      </dl>
      <MessageBody message={message} />
      <AnswerForm record={record} done={(how) => setEnded({ summary: message.summary, how })} />
    </div>
  );
}
