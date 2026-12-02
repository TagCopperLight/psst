import { useState } from "preact/hooks";

import { post } from "./api";
import { canAct, forgetQuestion, me } from "./state";
import type { RecordView } from "./types";
import { Button, Confirm, Seg } from "./ui";

export function AnswerForm({ record, done }: { record: RecordView; done?: (how: string) => void }) {
  const [chosen, setChosen] = useState<Record<number, string>>({});
  const message = record.message;
  const form = message.form!;
  const picked = form.items.map((_, index) => chosen[index]);
  const complete = picked.every(Boolean);
  const send = async (path: string, extra: object, how: string) => {
    await post(path, { source: record.source, question: message.id, ...extra });
    done?.(how);
    forgetQuestion(record.source, message.id);
  };

  const acts = canAct.value;
  const chosenCount = picked.filter(Boolean).length;
  return (
    <form class="panel answer" onSubmit={(event) => event.preventDefault()}>
      <div class="line answer-head">
        <span class="answer-title">{acts ? "Your answer" : "Choices"}</span>
        {acts && form.items.length > 1 && (
          <span class="line-detail">
            {chosenCount} of {form.items.length} chosen
          </span>
        )}
      </div>
      {form.items.map((item, index) => (
        <div class="line">
          <div class="line-text">
            <span class="line-title answer-label">{item.label}</span>
          </div>
          <div class="line-end">
            {acts ? (
              <Seg<string> label={item.label} options={item.choices.map((choice) => [choice, choice])} value={chosen[index] ?? ""} onChange={(choice) => setChosen({ ...chosen, [index]: choice })} />
            ) : (
              <span class="line-value">{item.choices.join(" · ")}</span>
            )}
          </div>
        </div>
      ))}
      <div class="line answer-foot">
        {acts ? (
          <>
            <Confirm onClick={() => send("/api/dismiss", {}, "Dismissed. The source learns no one answered.")}>Dismiss</Confirm>
            <Button class="primary" disabled={!complete} onClick={() => send("/api/answer", { choices: picked }, "Answered. The source acts on it and reports back.")}>
              Answer
            </Button>
          </>
        ) : (
          <span class="line-detail">
            {me.value?.device.acts ? "Answering waits for the connection to come back." : "This device only reads. Answer from a device that acts."}
          </span>
        )}
      </div>
    </form>
  );
}
