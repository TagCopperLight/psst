import { signal } from "@preact/signals";
import type { ButtonHTMLAttributes, ComponentChildren } from "preact";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";

import { get } from "./api";
import { Diff } from "./diff";
import { cover } from "./router";
import type { Body, Level, RecordView } from "./types";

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

export const clock = (time: string) => new Date(parseTime(time)).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

export const fullTime = (time: string) =>
  new Date(parseTime(time)).toLocaleString([], { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23" });

export function Section({ id, title, tools, children }: { id?: string; title: string; tools?: ComponentChildren; children: ComponentChildren }) {
  return (
    <section class="section" id={id}>
      <div class="section-head">
        <h2>{title}</h2>
        {tools && <div class="tools">{tools}</div>}
      </div>
      {children}
    </section>
  );
}

export interface Filter {
  label: string;
  control: ComponentChildren;
}

interface PageHeadProps {
  title: string;
  search: ComponentChildren;
  filters: Filter[];
  active: boolean;
  reset: () => unknown;
}

export function PageHead({ title, search, filters, active, reset }: PageHeadProps) {
  const head = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  useEffect(() => {
    const root = document.documentElement.style;
    const watch = new ResizeObserver(([entry]) => root.setProperty("--head", `${entry.borderBoxSize[0].blockSize}px`));
    watch.observe(head.current!);
    return () => {
      watch.disconnect();
      root.removeProperty("--head");
    };
  }, []);
  return (
    <div class="page-head" ref={head}>
      <h1 class="page-title nav-title">{title}</h1>
      <div class="filters">
        {search}
        <div class="filters-more">{filters.map((filter) => filter.control)}</div>
        <button type="button" class={`button icon filters-toggle ${active ? "on" : ""}`} aria-label="Filters" title="Filters" onClick={() => setOpen(true)}>
          <FiltersIcon />
        </button>
      </div>
      {open && (
        <Sheet label="Filters" close={close} bare>
          <div class="sheet-filters-head">
            <h2>Filters</h2>
            {active && (
              <button type="button" class="button quiet" onClick={reset}>
                Reset
              </button>
            )}
          </div>
          {filters.map((filter) => (
            <div class="field">
              <p class="field-label">{filter.label}</p>
              {filter.control}
            </div>
          ))}
          <Button class="primary sheet-done" onClick={close}>
            Done
          </Button>
        </Sheet>
      )}
    </div>
  );
}

export type Tone = Level | "ask";

export const Dot = ({ tone, hollow = false }: { tone: Tone; hollow?: boolean }) => (
  <span class={`dot ${tone} ${hollow ? "hollow" : ""}`} title={hollow ? `${tone}, acknowledged` : tone} />
);

export const Check = () => (
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path d="M4.5 10.5l3.5 3.5 7.5-8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

const FiltersIcon = () => (
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path d="M3 5h14M6 10h8M9 15h2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
  </svg>
);

export const Close = () => (
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path d="M5 5l10 10M15 5L5 15" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
  </svg>
);

export const Pen = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M4 16l1-4 8-8 3 3-8 8zM11.5 5.5l3 3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const Eye = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M2 10s3-5.5 8-5.5S18 10 18 10s-3 5.5-8 5.5S2 10 2 10z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
    <circle cx="10" cy="10" r="2.5" fill="none" stroke="currentColor" stroke-width="1.6" />
  </svg>
);

const TabIcon = ({ path }: { path: string }) => (
  <svg viewBox="0 0 20 20" width="21" height="21" aria-hidden="true">
    <path d={path} fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const HomeIcon = () => <TabIcon path="M3.5 9L10 3.5 16.5 9v7.5h-4.5v-4.5h-4v4.5H3.5z" />;
export const TopicsIcon = () => <TabIcon path="M4 5h.01M4 10h.01M4 15h.01M7.5 5H16.5M7.5 10H16.5M7.5 15H16.5" />;
export const TimelineIcon = () => <TabIcon path="M10 3a7 7 0 110 14 7 7 0 010-14M10 6.5V10l2.5 1.5" />;
export const SettingsIcon = () => <TabIcon path="M3.5 6.5h7M14.5 6.5h2M3.5 13.5h2M9.5 13.5h7M12.5 4.5a2 2 0 110 4 2 2 0 010-4M7.5 11.5a2 2 0 110 4 2 2 0 010-4" />;

export const Bell = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M5 8a5 5 0 0110 0v3l1.5 2.5h-13L5 11zM8.5 16a1.5 1.5 0 003 0" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const BellOff = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M5 8a5 5 0 0110 0v3l1.5 2.5h-13L5 11zM8.5 16a1.5 1.5 0 003 0M3 3l14 14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const Next = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M8 5l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const More = () => (
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path d="M5 10h.01M10 10h.01M15 10h.01" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" />
  </svg>
);

export const Trash = () => (
  <svg viewBox="0 0 20 20" width="16" height="16" aria-hidden="true">
    <path d="M4 6h12M8 6V4h4v2M6 6l1 10h6l1-10" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

export const Undo = () => (
  <svg viewBox="0 0 20 20" width="18" height="18" aria-hidden="true">
    <path d="M7.5 5L4 8.5 7.5 12M4.5 8.5h7a4 4 0 010 8H9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
);

const LinesIcon = () => (
  <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
    <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h7" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
  </svg>
);

const bodyLabel = (type: string) =>
  type === "text/x-diff" ? "diff" : type.startsWith("image/") ? "image" : type.startsWith("text/") ? "details" : "file";

export const BodyMark = ({ body }: { body?: Body }) =>
  body ? (
    <span class="body-mark" title={`Has ${bodyLabel(body.type)}`}>
      <LinesIcon />
      {bodyLabel(body.type)}
    </span>
  ) : null;

interface CardProps {
  tone: Tone;
  head: ComponentChildren;
  time: ComponentChildren;
  summary: string;
  href?: string;
  onClick?: () => unknown;
  action?: ComponentChildren;
  children?: ComponentChildren;
}

export function Card({ tone, head, time, summary, href, onClick, action, children }: CardProps) {
  return (
    <div class={`card tinted ${tone}`}>
      {href ? (
        <a class="card-link" href={href} aria-label={summary} />
      ) : (
        onClick && <button type="button" class="card-link" aria-label={summary} onClick={onClick} />
      )}
      <span class="card-top">
        <span class="card-head">{head}</span>
        <span class="card-time">{time}</span>
      </span>
      <p class="card-summary">{summary}</p>
      {action}
      {children && <div class="card-more">{children}</div>}
    </div>
  );
}

export const Strip = ({ bins }: { bins: (Tone | null)[] }) => (
  <span class="strip" aria-hidden="true">
    {bins.map((level) => (
      <i class={level ?? "none"} />
    ))}
  </span>
);

const narrow = matchMedia("(max-width: 700px), (max-height: 500px) and (pointer: coarse)");
export const phone = signal(narrow.matches);
narrow.addEventListener("change", (event) => (phone.value = event.matches));

export function Line({ title, detail, onClick, children }: { title: ComponentChildren; detail?: ComponentChildren; onClick?: () => unknown; children?: ComponentChildren }) {
  const inside = (
    <>
      <div class="line-text">
        <span class="line-title">{title}</span>
        {detail && <span class="line-detail">{detail}</span>}
      </div>
      {children && <div class="line-end">{children}</div>}
    </>
  );
  return onClick ? (
    <button type="button" class="line line-button" onClick={onClick}>
      {inside}
    </button>
  ) : (
    <div class="line">{inside}</div>
  );
}

export function Switch({ label, on, onChange, disabled = false }: { label: string; on: boolean; onChange: (on: boolean) => unknown; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={on} aria-label={label} class={`switch ${on ? "on" : ""}`} disabled={disabled} onClick={() => onChange(!on)}>
      <span />
    </button>
  );
}

export function Fact({ name, children }: { name: ComponentChildren; children: ComponentChildren }) {
  return (
    <>
      <dt>{name}</dt>
      <dd>{children}</dd>
    </>
  );
}

const decode = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0));

export function MessageBody({ record }: { record: RecordView }) {
  const body = record.message.body;
  if (!body) return null;
  if (body.digest) return <LateBody key={body.digest} path={`/api/bodies/${record.seq}/${body.digest}`} summary={record.message.summary} />;
  return <WholeBody body={body} summary={record.message.summary} />;
}

function LateBody({ path, summary }: { path: string; summary: string }) {
  const [body, setBody] = useState<Body | null>(null);
  const [failed, setFailed] = useState(false);
  const load = () => {
    setFailed(false);
    return get<Body>(path).then(setBody, () => setFailed(true));
  };
  useEffect(() => {
    load();
  }, []);
  if (body) return <WholeBody body={body} summary={summary} />;
  if (failed) {
    return (
      <div class="body-text body-late">
        <p>The details didn't load.</p>
        <Button onClick={load}>Retry</Button>
      </div>
    );
  }
  return (
    <div class="body-text body-late" aria-label="Loading">
      <i class="bone" />
      <i class="bone" />
      <i class="bone" />
    </div>
  );
}

function WholeBody({ body, summary }: { body: Body; summary: string }) {
  if (body.text !== undefined) return body.type === "text/x-diff" ? <Diff text={body.text} /> : <Text text={body.text} />;
  if (body.type.startsWith("image/")) return <img class="body-image" src={`data:${body.type};base64,${body.data}`} alt={summary} />;
  return <Download body={body} />;
}

const FOLDED_LINES = 16;
const FOLDED_LENGTH = 1200;

function Text({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  const lines = useMemo(() => text.trimEnd().split("\n"), [text]);
  const folded = phone.value && !open && (lines.length > FOLDED_LINES || text.length > FOLDED_LENGTH);
  return (
    <>
      <pre class={`body-text ${folded ? "folded" : ""}`}>{folded ? lines.slice(0, FOLDED_LINES).join("\n") : text}</pre>
      {folded && (
        <button type="button" class="button unfold" onClick={() => setOpen(true)}>
          Show all{lines.length > 1 && ` ${lines.length} lines`}
        </button>
      )}
    </>
  );
}

function Download({ body }: { body: Body }) {
  const href = useMemo(() => URL.createObjectURL(new Blob([decode(body.data!)], { type: body.type })), [body]);
  useEffect(() => () => URL.revokeObjectURL(href), [href]);
  return (
    <a class="button body-file" href={href} download="body">
      Download {body.type}
    </a>
  );
}

type Toast = { id: number; text: string; good: boolean };
const toasts = signal<Toast[]>([]);
let toastId = 0;

const dismiss = (id: number) => (toasts.value = toasts.value.filter((one) => one.id !== id));

function toast(text: string, good: boolean) {
  const id = ++toastId;
  toasts.value = [...toasts.value, { id, text, good }];
  if (good) setTimeout(() => dismiss(id), 6000);
}

export const fail = (error: unknown) => toast(error instanceof Error ? error.message : String(error), false);
export const done = (text: string) => toast(text, true);

export const Toasts = () => (
  <div class="toasts">
    {toasts.value.map((one) =>
      one.good ? (
        <div class="toast" role="status" key={one.id}>
          {one.text}
        </div>
      ) : (
        <div class="toast bad" role="alert" key={one.id}>
          <button type="button" title="Dismiss" onClick={() => dismiss(one.id)}>
            {one.text}
          </button>
        </div>
      ),
    )}
  </div>
);

type ButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "onClick"> & {
  onClick: () => Promise<unknown> | unknown;
};

export function Button({ onClick, disabled, children, class: extra, ...props }: ButtonProps) {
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
    <button type="button" {...props} class={`button ${extra ?? ""}`} disabled={Boolean(disabled) || busy} aria-busy={busy} onClick={run}>
      {children}
    </button>
  );
}

export function Confirm({ onClick, children }: { onClick: () => Promise<unknown> | unknown; children: ComponentChildren }) {
  const [asking, setAsking] = useState(false);
  if (!asking) {
    return (
      <button type="button" class="button danger" onClick={() => setAsking(true)}>
        {children}
      </button>
    );
  }
  return (
    <span class="confirm">
      <Button class="danger sure" onClick={onClick}>
        Confirm {children}
      </Button>
      <button type="button" class="button" onClick={() => setAsking(false)}>
        Cancel
      </button>
    </span>
  );
}

export function Loading({ children = <p class="empty">Loading</p> }: { children?: ComponentChildren }) {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setShown(true), 150);
    return () => clearTimeout(timer);
  }, []);
  return shown ? <>{children}</> : null;
}

export const SkeletonCards = ({ count }: { count: number }) => (
  <div class="cards" aria-label="Loading">
    {Array.from({ length: count }, () => (
      <div class="card tinted skeleton">
        <span class="card-top">
          <i class="bone bone-head" />
          <i class="bone bone-time" />
        </span>
        <i class="bone bone-summary" />
      </div>
    ))}
  </div>
);

export const SkeletonRows = ({ count }: { count: number }) => (
  <div class="bone-rows" aria-label="Loading">
    {Array.from({ length: count }, () => (
      <div class="bone-row">
        <i class="bone bone-head" />
        <i class="bone bone-summary" />
      </div>
    ))}
  </div>
);

export const Empty = ({ children }: { children: ComponentChildren }) => <p class="empty">{children}</p>;

function usePopover() {
  const [open, setOpen] = useState(false);
  const [up, setUp] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    const menu = box.current?.querySelector<HTMLElement>(".picker-menu");
    if (!open || !menu || getComputedStyle(menu).position !== "absolute") return setUp(false);
    const button = box.current!.getBoundingClientRect();
    const bar = document.querySelector("nav");
    const floor = bar && getComputedStyle(bar).position === "fixed" ? bar.getBoundingClientRect().top : innerHeight;
    const below = floor - button.bottom;
    setUp(menu.offsetHeight + 8 > below && button.top > below);
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const away = (event: Event) => box.current?.contains(event.target as Node) || setOpen(false);
    const key = (event: KeyboardEvent) => event.key === "Escape" && setOpen(false);
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", key);
    box.current?.querySelector<HTMLElement>("[aria-selected=true], [role=menuitemradio]")?.focus({ preventScroll: true });
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", key);
    };
  }, [open]);
  const move = (event: KeyboardEvent) => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = [...box.current!.querySelectorAll<HTMLElement>("[role=option], [role^=menuitem]")];
    const at = items.indexOf(document.activeElement as HTMLElement);
    items[(at + (event.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus();
  };
  return { open, setOpen, up, box, move };
}

export function Picker<T>({ label, options, value, onChange, disabled = false }: { label: string; options: [T, string][]; value: T; onChange: (value: T) => unknown; disabled?: boolean }) {
  const { open, setOpen, up, box, move } = usePopover();
  const current = options.find(([option]) => option === value)?.[1] ?? "";
  if (disabled) return <span class="picker-value">{current}</span>;
  return (
    <span class="picker" ref={box}>
      <button type="button" class="picker-button" aria-label={label} aria-haspopup="listbox" aria-expanded={open} onClick={() => setOpen(!open)}>
        {options.map(([option, text]) => (
          <span class={`picker-label ${option === value ? "on" : ""}`} aria-hidden={option !== value}>
            {text}
          </span>
        ))}
      </button>
      {open && (
        <span class={`picker-menu ${up ? "up" : ""}`} role="listbox" aria-label={label} onKeyDown={move}>
          <span class="picker-options" ref={hint} onScroll={(event) => hint(event.currentTarget)}>
          {options.map(([option, text]) => (
            <button
              type="button"
              role="option"
              aria-selected={option === value}
              onClick={() => {
                setOpen(false);
                if (option !== value) onChange(option);
              }}
            >
              {text}
            </button>
          ))}
          </span>
        </span>
      )}
    </span>
  );
}

export function Menu({ label, face, children }: { label: string; face?: ComponentChildren; children: (close: () => void) => ComponentChildren }) {
  const { open, setOpen, up, box, move } = usePopover();
  return (
    <span class="picker" ref={box}>
      <button type="button" class={`button menu-button ${face ? "" : "icon"}`} aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
        {face}
        <More />
      </button>
      {open && phone.value && (
        <Sheet label={label} close={() => setOpen(false)} bare>
          <div class="sheet-menu" role="menu" aria-label={label}>
            {children(() => setOpen(false))}
          </div>
        </Sheet>
      )}
      {open && !phone.value && (
        <span class={`picker-menu menu ${up ? "up" : ""}`} role="menu" aria-label={label} onKeyDown={move}>
          <span class="picker-options">{children(() => setOpen(false))}</span>
        </span>
      )}
    </span>
  );
}

function hint(list: HTMLElement | null) {
  if (!list) return;
  list.classList.toggle("above", list.scrollTop > 0);
  list.classList.toggle("below", list.scrollTop + list.clientHeight < list.scrollHeight - 1);
}

const FOCUSABLE = "a[href], button:not(:disabled), input, [tabindex='0']";

function scrolled(target: EventTarget | null, root: HTMLElement) {
  let node = target instanceof HTMLElement ? target : null;
  while (node) {
    if (node.scrollTop > 0) return true;
    if (node === root) break;
    node = node.parentElement;
  }
  return root.scrollTop > 0;
}

export function Sheet({ label, close, bare = false, children }: { label: string; close: () => unknown; bare?: boolean; children: ComponentChildren }) {
  const closing = useRef(close);
  closing.current = close;
  const sheet = useRef<HTMLDivElement>(null);
  const backdrop = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    if (!sheet.current?.contains(document.activeElement)) sheet.current?.focus();
    const uncover = cover(() => closing.current());
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") closing.current();
      if (event.key !== "Tab" || !sheet.current) return;
      const inside = [...sheet.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
      const edge = event.shiftKey ? inside[0] : inside.at(-1);
      if (document.activeElement === edge || !sheet.current.contains(document.activeElement)) {
        event.preventDefault();
        (event.shiftKey ? inside.at(-1) : inside[0])?.focus();
      }
    };
    document.addEventListener("keydown", key);
    document.body.classList.add("sheet-open");
    return () => {
      uncover();
      document.removeEventListener("keydown", key);
      document.body.classList.remove("sheet-open");
      opener?.focus({ preventScroll: true });
    };
  }, []);
  useEffect(() => {
    const el = sheet.current;
    const bg = backdrop.current;
    if (!el || !bg) return;
    let startY = 0;
    let startTime = 0;
    let canDrag = false;
    let dragging = false;
    let dy = 0;
    let timer = 0;
    const onStart = (event: TouchEvent) => {
      if (!phone.value || event.touches.length !== 1) return;
      startY = event.touches[0].clientY;
      startTime = Date.now();
      canDrag = !scrolled(event.target, el);
      dragging = false;
      dy = 0;
    };
    const onMove = (event: TouchEvent) => {
      if (!canDrag || event.touches.length !== 1) return;
      const delta = event.touches[0].clientY - startY;
      if (!dragging) {
        if (delta < -6) {
          canDrag = false;
          return;
        }
        if (delta <= 6) return;
        dragging = true;
        el.style.transition = "none";
        bg.style.transition = "none";
      }
      dy = Math.max(0, delta);
      event.preventDefault();
      el.style.transform = `translateY(${dy}px)`;
      bg.style.opacity = String(Math.max(0, 1 - dy / Math.max(el.offsetHeight, 1)));
    };
    const onEnd = (event: TouchEvent) => {
      if (!dragging) return;
      dragging = false;
      canDrag = false;
      const velocity = dy / Math.max(1, Date.now() - startTime);
      if (event.type === "touchend" && (dy > 80 || (velocity > 0.45 && dy > 24))) {
        el.style.transition = "transform 160ms ease";
        el.style.transform = "translateY(100%)";
        bg.style.transition = "opacity 160ms ease";
        bg.style.opacity = "0";
        timer = window.setTimeout(() => closing.current(), 160);
      } else {
        el.style.transition = "transform 180ms ease";
        el.style.transform = "";
        bg.style.transition = "opacity 180ms ease";
        bg.style.opacity = "";
      }
    };
    el.addEventListener("touchstart", onStart, { passive: true });
    el.addEventListener("touchmove", onMove, { passive: false });
    el.addEventListener("touchend", onEnd);
    el.addEventListener("touchcancel", onEnd);
    return () => {
      clearTimeout(timer);
      el.removeEventListener("touchstart", onStart);
      el.removeEventListener("touchmove", onMove);
      el.removeEventListener("touchend", onEnd);
      el.removeEventListener("touchcancel", onEnd);
    };
  }, []);
  return (
    <div class="sheet-layer">
      <div class="sheet-backdrop" ref={backdrop} onClick={close} />
      <div class={`sheet ${bare ? "bare" : ""}`} role="dialog" aria-modal="true" aria-label={label} tabIndex={-1} ref={sheet}>
        <div class="sheet-handle" aria-hidden="true" />
        {!bare && (
          <button type="button" class="sheet-close" aria-label="Close" onClick={close}>
            <Close />
          </button>
        )}
        {children}
      </div>
    </div>
  );
}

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
