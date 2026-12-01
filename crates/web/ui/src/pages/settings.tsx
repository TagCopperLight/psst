import { useEffect, useState } from "preact/hooks";

import { del, get, post } from "../api";
import { subscribed, supported, turnOff, turnOn } from "../notifications";
import { confirm } from "../passkey";
import { loadRules, ruleLabel, saveRules } from "../rules";
import { topicPath } from "../router";
import { canAct, me, sources } from "../state";
import { LEVELS, RULES, type DeviceRow, type Level, type Rule, type Rules } from "../types";
import { ago, Button, Confirm, done, Empty, Fact, fail, Loading, Section, Seg } from "../ui";

export function Settings() {
  return (
    <div class="page settings">
      <Section title="This device">
        <ThisDevice />
      </Section>
      <Section title="Devices">
        <Devices />
      </Section>
      <Section title="Notifications">
        <Notifications />
      </Section>
    </div>
  );
}

function ThisDevice() {
  const device = me.value!.device;
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    subscribed().then(setOn, fail);
  }, []);
  const toggle = async (wanted: boolean) => {
    if (wanted === on) return;
    try {
      await (wanted ? turnOn() : turnOff());
    } catch (error) {
      fail(error);
    }
    setOn(await subscribed());
  };
  return (
    <div class="list">
      <Fact name="Name">{device.name}</Fact>
      <Fact name="Can">
        <span class="up">{device.acts ? "read and act" : "only read"}</span>
      </Fact>
      <Fact name="Notifications">
        {!supported() ? (
          "not supported by this browser"
        ) : on === null ? (
          <Loading />
        ) : (
          <Seg label="Notifications on this device" options={[[false, "off"], [true, "on"]]} value={on} onChange={toggle} />
        )}
      </Fact>
    </div>
  );
}

function Devices() {
  const [listed, setListed] = useState<{ devices: DeviceRow[]; current: string } | null>(null);
  const reload = () => get<{ devices: DeviceRow[]; current: string }>("/api/devices").then(setListed, fail);
  useEffect(() => {
    reload();
  }, []);
  if (!listed) return <Loading />;
  const remove = async (device: DeviceRow) => {
    const credential = await confirm();
    const { itself } = await del<{ itself: boolean }>(`/api/devices/${device.id}`, { credential });
    if (itself) window.location.assign("/");
    else await reload();
  };
  return (
    <>
      <div class="rows-list">
        {listed.devices.map((device) => (
          <div class="row device">
            <span class="where">
              {device.name}
              {device.id === listed.current && <span class="dim"> · this device</span>}
            </span>
            <span class="what dim up">
              {device.acts ? "acts" : "reads"} · {device.notifies ? "notified" : "not notified"}
            </span>
            <span class="time">{ago(device.used * 1000)}</span>
            {canAct.value && <Confirm onClick={() => remove(device)}>Remove</Confirm>}
          </div>
        ))}
      </div>
      {canAct.value && <AddDevice added={reload} />}
    </>
  );
}

function AddDevice({ added }: { added: () => unknown }) {
  const [code, setCode] = useState("");
  const [name, setName] = useState<string | null>(null);
  const [acts, setActs] = useState(false);
  const [approved, setApproved] = useState<string | null>(null);
  const reset = () => {
    setCode("");
    setName(null);
    setActs(false);
    setApproved(null);
  };

  if (approved) {
    return (
      <div class="add">
        <p>Approved. {approved} now creates its passkey.</p>
        <Button onClick={reset}>Add another</Button>
      </div>
    );
  }
  if (name === null) {
    const next = async () => {
      const { hint } = await get<{ hint: string }>(`/api/pairings/${encodeURIComponent(code)}`);
      setName(hint);
    };
    return (
      <div class="add">
        <p class="dim">Open psst on the new device: it shows a code to type here.</p>
        <div class="inline">
          <input
            placeholder="Code"
            aria-label="Code shown on the new device"
            autocomplete="off"
            autocapitalize="characters"
            spellcheck={false}
            inputMode="text"
            maxLength={9}
            class="code-input"
            value={code}
            onInput={(event) => setCode(event.currentTarget.value.replace(/\s/g, "").toUpperCase())}
          />
          <Button disabled={code.length < 8} onClick={next}>
            Next
          </Button>
        </div>
      </div>
    );
  }
  const approve = async () => {
    const credential = await confirm();
    await post("/api/devices", { credential, code, name, acts });
    done(`Approved ${name}`);
    setApproved(name);
    await added();
  };
  return (
    <div class="add">
      <div class="list">
        <Fact name="Name">
          <input class="name-input" aria-label="Name" maxLength={40} value={name} onInput={(event) => setName(event.currentTarget.value)} />
        </Fact>
        <Fact name="It">
          <Seg label="What the new device can do" options={[[false, "only reads"], [true, "reads and acts"]]} value={acts} onChange={setActs} />
        </Fact>
      </div>
      <div class="actions">
        <Button class="primary" disabled={!name.trim()} onClick={approve}>
          Approve with passkey
        </Button>
        <Button onClick={reset}>Cancel</Button>
      </div>
    </div>
  );
}

function Notifications() {
  const [saved, setSaved] = useState<Rules | null>(null);
  const [draft, setDraft] = useState<Rules | null>(null);
  const reload = () =>
    loadRules().then((rules) => {
      setSaved(rules);
      setDraft(structuredClone(rules));
    }, fail);
  useEffect(() => {
    reload();
  }, []);
  if (!saved || !draft) return <Loading />;
  const acts = canAct.value;
  const dirty = JSON.stringify(saved) !== JSON.stringify(draft);
  const names = [...new Set([...sources.value, ...Object.keys(saved.sources)])].sort();
  const setSource = (source: string, rule: string) => {
    const next = structuredClone(draft);
    if (rule) next.sources[source] = rule as Rule;
    else delete next.sources[source];
    setDraft(next);
  };
  const dropTopic = (source: string, key: string) => {
    const next = structuredClone(draft);
    delete next.topics[source][key];
    if (Object.keys(next.topics[source]).length === 0) delete next.topics[source];
    setDraft(next);
  };
  const topicRules = Object.entries(draft.topics).flatMap(([source, keys]) =>
    Object.entries(keys).map(([key, rule]) => ({ source, key, rule })),
  );

  return (
    <>
      <p class="dim intro">A question always notifies, unless its source or topic is muted. The rules are the same on every device.</p>
      <div class="list">
        <Fact name="Notifies from">
          <select
            aria-label="Lowest level that notifies"
            disabled={!acts}
            value={draft.lowest}
            onChange={(event) => setDraft({ ...draft, lowest: event.currentTarget.value as Level })}
          >
            {LEVELS.map((level) => (
              <option value={level}>{level} and up</option>
            ))}
          </select>
        </Fact>
      </div>
      <h3 class="sub">Sources</h3>
      <div class="list">
        {names.length === 0 && <Empty>No source yet</Empty>}
        {names.map((source) => (
          <Fact name={source}>
            <select
              aria-label={`Notifications from ${source}`}
              disabled={!acts}
              value={draft.sources[source] ?? ""}
              onChange={(event) => setSource(source, event.currentTarget.value)}
            >
              <option value="">default ({ruleLabel(draft.lowest)})</option>
              {RULES.map((rule) => (
                <option value={rule}>{ruleLabel(rule)}</option>
              ))}
            </select>
          </Fact>
        ))}
      </div>
      <h3 class="sub">Topics</h3>
      <div class="list">
        {topicRules.length === 0 && <Empty>Set a topic's rule from its page</Empty>}
        {topicRules.map(({ source, key, rule }) => (
          <div class="kv">
            <a class="k" href={topicPath(source, key)}>
              {source} · {key}
            </a>
            <span class="v">
              {ruleLabel(rule)}
              {acts && (
                <Button class="danger" onClick={() => dropTopic(source, key)}>
                  Drop
                </Button>
              )}
            </span>
          </div>
        ))}
      </div>
      {dirty && (
        <div class="actions">
          <Button
            class="primary"
            onClick={async () => {
              await saveRules(draft);
              done("Saved the notification rules");
              await reload();
            }}
          >
            Save with passkey
          </Button>
          <Button onClick={() => setDraft(structuredClone(saved))}>Undo</Button>
        </div>
      )}
    </>
  );
}
