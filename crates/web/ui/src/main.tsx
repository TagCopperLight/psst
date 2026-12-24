import { render } from "preact";
import { useEffect, useState } from "preact/hooks";

import { follow, forgetKept, get, listen, refused, unreachable } from "./api";
import { Home } from "./pages/home";
import { Frame, Login, Pair } from "./pages/entry";
import { Question } from "./pages/question";
import { Settings } from "./pages/settings";
import { Timeline } from "./pages/timeline";
import { Topic } from "./pages/topic";
import { Topics } from "./pages/topics";
import { endSession } from "./notifications";
import { location } from "./router";
import { connected, cut, events, load, loaded, me, needed, opened, recallState, resync, synced } from "./state";
import type { Me } from "./types";
import { Button, Dot, fail, HomeIcon, phone, SettingsIcon, TimelineIcon, Toasts, TopicsIcon } from "./ui";
import { keepUpdated } from "./update";
import "@fontsource/instrument-serif/400.css";
import "@fontsource/instrument-serif/400-italic.css";
import "@fontsource-variable/geist";
import "@fontsource-variable/geist-mono";
import "./style.css";

type Gate = { kind: "checking" } | { kind: "in" } | { kind: "login" } | { kind: "pair" } | { kind: "unreachable" };

function App() {
  return (
    <>
      <Gated />
      <Toasts />
    </>
  );
}

function Gated() {
  const [gate, setGate] = useState<Gate>({ kind: "checking" });
  const check = () =>
    follow<Me>("/api/me", (found, fresh) => {
      me.value = found;
      connected.value = fresh ? found.connected : true;
      setGate({ kind: "in" });
    }).catch((error) => {
      if (refused(error)) {
        forgetKept().catch(console.error);
        endSession();
        setGate({ kind: error.body.next === "login" ? "login" : "pair" });
      } else setGate((now) => (now.kind === "in" ? now : { kind: "unreachable" }));
    });
  useEffect(() => {
    recallState().catch(console.error);
    check();
  }, []);
  useEffect(() => {
    if (gate.kind !== "in") return;
    const quiet = (error: unknown) => {
      if (refused(error)) check();
      else if (!unreachable(error)) fail(error);
    };
    load().catch(quiet);
    return listen({
      handlers: events,
      opened() {
        opened.value += 1;
        resync().catch(quiet);
      },
      waking: () => (synced.value = false),
      closed: () => get("/api/me").catch(quiet),
    });
  }, [gate.kind]);

  switch (gate.kind) {
    case "checking":
      return <Frame />;
    case "login":
      return <Login done={check} />;
    case "pair":
      return <Pair done={check} />;
    case "unreachable":
      return (
        <Frame>
          <h1>psst is unreachable</h1>
          <Button class="primary" onClick={check}>
            Retry
          </Button>
        </Frame>
      );
    case "in":
      return <Shell />;
  }
}

const NAV = [
  ["/", "Home", HomeIcon],
  ["/topics", "Topics", TopicsIcon],
  ["/timeline", "Timeline", TimelineIcon],
  ["/settings", "Settings", SettingsIcon],
] as const;

const section = (path: string) => (path.startsWith("/topic/") ? "/topics" : path);

function Shell() {
  const path = location.value.path;
  const nav = (
    <nav>
      {NAV.map(([href, label, Icon]) => (
        <a href={href} class={section(path) === href ? "active" : ""}>
          {phone.value && (
            <span class="tab-icon">
              <Icon />
              {href === "/" && needed.value && <Dot tone={needed.value} />}
            </span>
          )}
          {label}
        </a>
      ))}
    </nav>
  );
  return (
    <>
      <header class="top">
        <a class="brand" href="/" aria-label="psst home">
          <img src="/wordmark.svg" alt="" />
        </a>
        {!phone.value && nav}
      </header>
      {cut.value && (
        <p class="cut" role="status">
          <span>{cut.value}</span>
        </p>
      )}
      {!cut.value && !synced.value && <div class="syncing" role="status" aria-label="Updating" />}
      <main class={cut.value && loaded.value ? "dimmed" : undefined}>
        <Page path={path} />
      </main>
      {phone.value && nav}
    </>
  );
}

function Page({ path }: { path: string }) {
  if (path === "/") return <Home />;
  if (path === "/topics") return <Topics />;
  if (path === "/timeline") return <Timeline />;
  if (path === "/settings") return <Settings />;
  const topic = path.match(/^\/topic\/([^/]+)\/(.+)$/);
  if (topic) return <Topic source={decodeURIComponent(topic[1])} topicKey={decodeURIComponent(topic[2])} />;
  const question = path.match(/^\/question\/([^/]+)\/([0-9a-f-]+)$/);
  if (question) return <Question source={decodeURIComponent(question[1])} id={question[2]} />;
  return <p class="empty">Nothing here</p>;
}

keepUpdated().catch(console.error);
render(<App />, document.getElementById("app")!);
