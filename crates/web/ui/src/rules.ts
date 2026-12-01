import { get, put } from "./api";
import { confirm } from "./passkey";
import type { Rule, Rules } from "./types";

export const loadRules = () => get<Rules>("/api/rules");

export async function saveRules(rules: Rules) {
  const credential = await confirm();
  await put("/api/rules", { credential, rules });
}

export const ruleLabel = (rule: Rule) => (rule === "mute" ? "muted" : `${rule} and up`);
