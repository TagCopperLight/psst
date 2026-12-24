import { useEffect, useRef, useState } from "preact/hooks";

import { del, follow, get, post } from "../api";
import { subscribed, supported, turnOff, turnOn } from "../notifications";
import { confirm } from "../passkey";
import { RULES_PATH, RULE_OR_DEFAULT_OPTIONS, ruleLabel, saveRules, withTopicRule } from "../rules";
import { Where } from "../rows";
import { canAct, sources } from "../state";
import { LEVELS, type DeviceRow, type Level, type Rule, type Rules } from "../types";
import { ago, Bell, BellOff, Button, Eye, done, fail, Line, Loading, Pen, Picker, Section, Seg, Sheet, Next, phone, Switch, Trash } from "../ui";

const access = (acts: boolean) => (acts ? "Reads and acts" : "Only reads");

export function Settings() {
  const [listed, setListed] = useState<Listed | null>(null);
  const reload = () => follow<Listed>("/api/devices", setListed).catch(fail);
  useEffect(() => {
    reload();
  }, []);
  return (
    <div class="page settings">
      <h1 class="page-title nav-title">Settings</h1>
      <ThisDevice changed={reload} />
      <Devices listed={listed} reload={reload} />
      <Notifications />
    </div>
  );
}

function ThisDevice({ changed }: { changed: () => unknown }) {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    if (supported()) subscribed().then(setOn, fail);
  }, []);
  const toggle = async (wanted: boolean) => {
    try {
      await (wanted ? turnOn() : turnOff());
    } catch (error) {
      fail(error);
    }
    setOn(await subscribed());
    await changed();
  };
  return (
    <Section title="This device">
      <div class="panel">
        <Line title="Notifications" detail={!supported() && "This browser can't show them"}>
          {supported() && on !== null && <Switch label="Notifications on this device" on={on} onChange={toggle} />}
        </Line>
      </div>
    </Section>
  );
}

interface Listed {
  devices: DeviceRow[];
  current: string;
}

function Devices({ listed, reload }: { listed: Listed | null; reload: () => unknown }) {
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<DeviceRow | null>(null);
  return (
    <Section title="Devices" tools={canAct.value && <Button onClick={() => setAdding(true)}>Add a device</Button>}>
      {listed ? (
        <div class="panel">
          {listed.devices.map((device) => (
            <Line
              title={
                <>
                  <span class="line-name">{device.name}</span>
                  {device.id === listed.current && <span class="here" role="img" aria-label="This device" title="This device" />}
                </>
              }
              detail={`Active ${ago(device.used * 1000)}`}
            >
              <Marks device={device} />
              {canAct.value && (
                <Button class="icon line-icon" aria-label={`Remove ${device.name}`} title="Remove" onClick={() => setRemoving(device)}>
                  <Trash />
                </Button>
              )}
            </Line>
          ))}
        </div>
      ) : (
        <Loading />
      )}
      {adding && <AddDevice close={() => setAdding(false)} added={reload} />}
      {removing && <RemoveDevice device={removing} itself={removing.id === listed?.current} close={() => setRemoving(null)} removed={reload} />}
    </Section>
  );
}

function RemoveDevice({ device, itself, close, removed }: { device: DeviceRow; itself: boolean; close: () => unknown; removed: () => unknown }) {
  const remove = async () => {
    const credential = await confirm();
    const answer = await del<{ itself: boolean }>(`/api/devices/${device.id}`, { credential });
    if (answer.itself) return window.location.assign("/");
    done(`Removed ${device.name}`);
    close();
    await removed();
  };
  return (
    <Sheet label={`Remove ${device.name}`} close={close}>
      <h2 class="sheet-heading">Remove {device.name}?</h2>
      <p class="sheet-text">{itself ? "This is the device you're using: it gets logged out." : "It gets logged out and stops getting notifications."} Adding it back takes a new code.</p>
      <Button class="danger sure sheet-done" onClick={remove}>
        Remove with passkey
      </Button>
    </Sheet>
  );
}

function Marks({ device }: { device: DeviceRow }) {
  const reach = device.notifies ? "Notified" : "Not notified";
  return (
    <span class="marks">
      <span class="mark" role="img" aria-label={access(device.acts)} title={access(device.acts)}>
        {device.acts ? <Pen /> : <Eye />}
      </span>
      <span class="mark" role="img" aria-label={reach} title={reach}>
        {device.notifies ? <Bell /> : <BellOff />}
      </span>
    </span>
  );
}

function AddDevice({ close, added }: { close: () => unknown; added: () => unknown }) {
  const [code, setCode] = useState("");
  const [name, setName] = useState<string | null>(null);
  const [acts, setActs] = useState(false);
  const [approved, setApproved] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => field.current?.focus(), [name === null]);

  const next = async () => {
    const { hint } = await get<{ hint: string }>(`/api/pairings/${encodeURIComponent(code)}`);
    setName(hint);
  };
  const approve = async () => {
    const credential = await confirm();
    await post("/api/devices", { credential, code, name, acts });
    done(`Approved ${name}`);
    setApproved(true);
    await added();
  };

  return (
    <Sheet label="Add a device" close={close}>
      <h2 class="sheet-heading">Add a device</h2>
      {approved ? (
        <>
          <p class="sheet-text">{name} is approved. It now creates its passkey.</p>
          <Button class="primary sheet-done" onClick={close}>
            Done
          </Button>
        </>
      ) : name === null ? (
        <>
          <p class="sheet-text">Open psst on the new device. It shows a code to type here.</p>
          <div class="field">
            <p class="field-label">Code</p>
            <input
              ref={field}
              class="code-input"
              aria-label="Code shown on the new device"
              autocomplete="off"
              autocapitalize="characters"
              spellcheck={false}
              maxLength={9}
              value={code}
              onInput={(event) => setCode(event.currentTarget.value.replace(/\s/g, "").toUpperCase())}
            />
          </div>
          <Button class="primary sheet-done" disabled={code.length < 8} onClick={next}>
            Next
          </Button>
        </>
      ) : (
        <>
          <div class="field">
            <p class="field-label">Name</p>
            <input ref={field} aria-label="Name" maxLength={40} value={name} onInput={(event) => setName(event.currentTarget.value)} />
          </div>
          <div class="field">
            <p class="field-label">Access</p>
            <Seg label="What the new device can do" options={[[false, "Only reads"], [true, "Reads and acts"]]} value={acts} onChange={setActs} />
          </div>
          <Button class="primary sheet-done" disabled={!name.trim()} onClick={approve}>
            Approve with passkey
          </Button>
        </>
      )}
    </Sheet>
  );
}

function Notifications() {
  const [saved, setSaved] = useState<Rules | null>(null);
  const [draft, setDraft] = useState<Rules | null>(null);
  const [editing, setEditing] = useState<{ source: string; key: string } | null>(null);
  const edited = useRef(false);
  const reload = () =>
    follow<Rules>(RULES_PATH, (rules) => {
      setSaved(rules);
      setDraft((old) => (old && edited.current ? old : structuredClone(rules)));
    }).catch(fail);
  useEffect(() => {
    reload();
  }, []);
  if (!saved || !draft) return <Loading />;
  const acts = canAct.value;
  const dirty = JSON.stringify(saved) !== JSON.stringify(draft);
  edited.current = dirty;
  const names = [...new Set([...sources.value, ...Object.keys(saved.sources)])].sort();
  const change = (edit: (next: Rules) => void) => {
    const next = structuredClone(draft);
    edit(next);
    setDraft(next);
  };
  const setSource = (source: string, rule: Rule | "") =>
    change((next) => {
      if (rule) next.sources[source] = rule;
      else delete next.sources[source];
    });
  const topicRules = Object.entries(draft.topics).flatMap(([source, keys]) => Object.entries(keys).map(([key, rule]) => ({ source, key, rule })));

  return (
    <Section title="Notifications">
      {!acts && <p class="section-note">Only a device that acts can change these.</p>}
      <div class="panel">
        <Line title="Default">
          <Picker<Level>
            label="Lowest level that notifies"
            disabled={!acts}
            options={LEVELS.map((level) => [level, ruleLabel(level)])}
            value={draft.lowest}
            onChange={(lowest) => setDraft({ ...draft, lowest })}
          />
        </Line>
      </div>

      <h3 class="sub">Sources</h3>
      <div class="panel">
        {names.length === 0 && <Line title="No source yet" />}
        {names.map((source) => (
          <Line title={source}>
            <Picker<Rule | "">
              label={`Notifications from ${source}`}
              disabled={!acts}
              options={RULE_OR_DEFAULT_OPTIONS}
              value={draft.sources[source] ?? ""}
              onChange={(rule) => setSource(source, rule)}
            />
          </Line>
        ))}
      </div>

      <h3 class="sub">Topics</h3>
      <div class="panel">
        {topicRules.length === 0 && <Line title="No topic rule" detail="Set one from a topic's page" />}
        {topicRules.map(({ source, key, rule }) => (
          phone.value ? (
            <Line title={<Where source={source} topicKey={key} link={false} />} onClick={acts ? () => setEditing({ source, key }) : undefined}>
              <span class="line-value">{ruleLabel(rule)}</span>
              {acts && <Next />}
            </Line>
          ) : (
            <Line title={<Where source={source} topicKey={key} />}>
              <Picker<Rule | "">
                label={`Notifications for ${source} ${key}`}
                disabled={!acts}
                options={RULE_OR_DEFAULT_OPTIONS}
                value={rule}
                onChange={(value) => setDraft(withTopicRule(draft, source, key, value))}
              />
            </Line>
          )
        ))}
      </div>

      {editing && (
        <Sheet label={`Notifications for ${editing.key}`} close={() => setEditing(null)}>
          <h2 class="sheet-heading">Notifications</h2>
          <p class="sheet-text">
            <Where source={editing.source} topicKey={editing.key} />
          </p>
          <div class="field">
            <Seg<Rule | "">
              label={`Notifications for ${editing.source} ${editing.key}`}
              options={RULE_OR_DEFAULT_OPTIONS}
              value={draft.topics[editing.source]?.[editing.key] ?? ""}
              onChange={(value) => setDraft(withTopicRule(draft, editing.source, editing.key, value))}
            />
          </div>
          <Button class="primary sheet-done" onClick={() => setEditing(null)}>
            Done
          </Button>
        </Sheet>
      )}
      {dirty && (
        <div class="savebar">
          <p>Unsaved</p>
          <Button onClick={() => setDraft(structuredClone(saved))}>Undo</Button>
          <Button
            class="primary"
            onClick={async () => {
              await saveRules(draft);
              done("Saved the notification rules");
              await reload();
            }}
          >
            Save
          </Button>
        </div>
      )}
    </Section>
  );
}
