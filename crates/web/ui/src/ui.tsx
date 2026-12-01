import { signal } from "@preact/signals";
import type { ButtonHTMLAttributes, ComponentChildren } from "preact";
import { useEffect, useState } from "preact/hooks";

import type { Level, Message } from "./types";

export const now = signal(Date.now());
setInterval(() => (now.value = Date.now()), 30_000);

export const parseTime = (time: string) => Date.parse(time.replace(/(\.\d{3})\d+/, "$1"));

export function ago(time: string | number) {
  const at = typeof time === "number" ? time : parseTime(time);
  const seconds = Math.round((Math.max(now.value, Date.now()) - at) / 1000);
  const size = Math.abs(seconds);
  const text =
    size < 60
      ? `${size}s`
      : size < 3600
        ? `${Math.floor(size / 60)}m`
        : size < 86400
          ? `${Math.floor(size / 3600)}h`
          : `${Math.floor(size / 86400)}d`;
  return seconds < 0 ? `in ${text}` : `${text} ago`;
}

export function When({ time }: { time: string }) {
  const at = parseTime(time);
  return (
    <time dateTime={time} title={new Date(at).toLocaleString()}>
      {ago(at)}
    </time>
  );
}

export function Section({ id, title, tools, children }: { id?: string; title: string; tools?: ComponentChildren; children: ComponentChildren }) {
  return (
    <section class="section" id={id}>
      <div class="section-head">
        <h2>[{title}]</h2>
        {tools && <div class="tools">{tools}</div>}
      </div>
      {children}
    </section>
  );
}

export const LevelTag = ({ level }: { level: Level | "ask" }) => <span class={`level ${level}`}>{level}</span>;

export function Fact({ name, children }: { name: string; children: ComponentChildren }) {
  return (
    <div class="kv">
      <span class="k">{name}</span>
      <span class="v">{children}</span>
    </div>
  );
}

const decode = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0));

export function MessageBody({ message }: { message: Message }) {
  const content = message.body;
  if (!content) return null;
  if (content.type.startsWith("image/")) {
    return <img class="body-image" src={`data:${content.type};base64,${content.data}`} alt={message.summary} />;
  }
  const data = decode(content.data);
  if (content.type.startsWith("text/")) {
    const text = new TextDecoder().decode(data);
    if (content.type === "text/x-diff") {
      return (
        <pre class="body-text">
          {text.replace(/\n$/, "").split("\n").map((line) => (
            <span class={line.startsWith("@@") ? "diff-hunk" : line.startsWith("+") ? "diff-add" : line.startsWith("-") ? "diff-del" : ""}>
              {line}
              {"\n"}
            </span>
          ))}
        </pre>
      );
    }
    return <pre class="body-text">{text}</pre>;
  }
  const href = URL.createObjectURL(new Blob([data], { type: content.type }));
  return (
    <a class="button" href={href} download="body">
      Download {content.type}
    </a>
  );
}

type Toast = { id: number; text: string; good: boolean };
const toasts = signal<Toast[]>([]);
let toastId = 0;

function toast(text: string, good: boolean) {
  const id = ++toastId;
  toasts.value = [...toasts.value, { id, text, good }];
  setTimeout(() => (toasts.value = toasts.value.filter((one) => one.id !== id)), 6000);
}

export const fail = (error: unknown) => toast(error instanceof Error ? error.message : String(error), false);
export const done = (text: string) => toast(text, true);

export const Toasts = () => (
  <div class="toasts" role="status">
    {toasts.value.map((one) => (
      <div class={`toast ${one.good ? "good" : ""}`} key={one.id}>
        {one.text}
      </div>
    ))}
  </div>
);

type ButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onClick"> & {
  onClick: () => Promise<unknown> | unknown;
};

export function Button({ onClick, disabled, children, ...props }: ButtonProps) {
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      await onClick();
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };
  return (
    <button type="button" {...props} disabled={Boolean(disabled) || busy} aria-busy={busy} onClick={run}>
      {children}
    </button>
  );
}

export function Confirm({ onClick, children }: { onClick: () => Promise<unknown> | unknown; children: ComponentChildren }) {
  const [asking, setAsking] = useState(false);
  if (!asking) {
    return (
      <button type="button" class="danger" onClick={() => setAsking(true)}>
        {children}
      </button>
    );
  }
  return (
    <span class="confirm">
      <Button class="danger sure" onClick={onClick}>
        Confirm {children}
      </Button>
      <button type="button" onClick={() => setAsking(false)}>
        Cancel
      </button>
    </span>
  );
}

export function Loading() {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setShown(true), 150);
    return () => clearTimeout(timer);
  }, []);
  return shown ? <p class="empty">Loading</p> : null;
}

export const Empty = ({ children }: { children: ComponentChildren }) => <p class="empty">{children}</p>;

export function Seg<T>({ label, options, value, onChange }: { label: string; options: [T, string][]; value: T; onChange: (value: T) => unknown }) {
  return (
    <span class="seg" role="radiogroup" aria-label={label}>
      {options.map(([option, text]) => (
        <button type="button" role="radio" aria-checked={option === value} class={option === value ? "on" : ""} onClick={() => onChange(option)}>
          {text}
        </button>
      ))}
    </span>
  );
}
