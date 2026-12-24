export const LEVELS = ["debug", "info", "warn", "error"] as const;
export type Level = (typeof LEVELS)[number];
export const RULES = ["mute", ...LEVELS] as const;
export type Rule = (typeof RULES)[number];

export interface Body {
  type: string;
  text?: string;
  data?: string;
  digest?: string;
}

export interface Item {
  label: string;
  choices: string[];
}

export interface Form {
  items: Item[];
  expires?: string;
}

export interface Message {
  id: string;
  time: string;
  level: Level;
  key?: string;
  due?: string;
  form?: Form;
  summary: string;
  body?: Body;
}

export interface RecordView {
  seq: number;
  source: string;
  signer: string;
  message: Message;
}

export interface TopicView {
  source: string;
  key: string;
  acknowledged: boolean;
  forgotten: boolean;
  state: RecordView;
}

export interface Outcome {
  source: string;
  question: string;
}

export interface Rules {
  lowest: Level;
  sources: Record<string, Rule>;
  topics: Record<string, Record<string, Rule>>;
}

export interface Me {
  device: { id: string; name: string; acts: boolean };
  vapid: string;
  connected: boolean;
}

export interface DeviceRow {
  id: string;
  name: string;
  acts: boolean;
  added: number;
  used: number;
  notifies: boolean;
}

export const rank = (level: Level) => LEVELS.indexOf(level);

export const isLoud = (level: Level) => rank(level) >= rank("warn");

export const isProblem = (topic: TopicView) => isLoud(topic.state.message.level);

export const worstFirst = (a: TopicView, b: TopicView) =>
  rank(b.state.message.level) - rank(a.state.message.level) || b.state.message.time.localeCompare(a.state.message.time);

export interface ActivityView {
  source: string;
  key: string;
  bins: (Level | null)[];
}
