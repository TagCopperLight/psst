import { get, put } from "./api";
import { LEVELS, type Level, type Rule, type Rules } from "./types";

export const loadRules = () => get<Rules>("/api/rules");

export const saveRules = (rules: Rules) => put("/api/rules", { rules });

export const LEVEL_NAMES: Record<Level, string> = { debug: "Debug", info: "All", warn: "Problems", error: "Errors" };

export const ruleLabel = (rule: Rule) => (rule === "mute" ? "muted" : LEVEL_NAMES[rule].toLowerCase());

export const RULE_OPTIONS = [...LEVELS, "mute" as const].map((rule): [Rule, string] => [rule, ruleLabel(rule)]);

export const RULE_OR_DEFAULT_OPTIONS: [Rule | "", string][] = [["", "default"], ...RULE_OPTIONS];

export function withTopicRule(rules: Rules, source: string, key: string, rule: Rule | ""): Rules {
  const keys = { ...rules.topics[source] };
  if (rule) keys[key] = rule;
  else delete keys[key];
  const topics = { ...rules.topics, [source]: keys };
  if (Object.keys(keys).length === 0) delete topics[source];
  return { ...rules, topics };
}
