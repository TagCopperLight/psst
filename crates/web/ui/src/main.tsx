import { render } from "preact";
import { useEffect, useState } from "preact/hooks";

import { ApiError, get, listen } from "./api";
import { Home } from "./pages/home";
import { Frame, Login, Pair } from "./pages/entry";
import { Question } from "./pages/question";
import { Settings } from "./pages/settings";
import { Timeline } from "./pages/timeline";
import { Topic } from "./pages/topic";
import { Topics } from "./pages/topics";
import { location } from "./router";
import { connected, cut, events, load, loaded, me } from "./state";
import type { Me } from "./types";
import { Button, fail, phone, Toasts } from "./ui";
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
    get<Me>("/api/me").then(
      (found) => {
        me.value = found;
        connected.value = found.connected;
        setGate({ kind: "in" });
      },
      (error) => {
        if (error instanceof ApiError && error.status === 401) setGate({ kind: error.body.next === "login" ? "login" : "pair" });
        else setGate({ kind: "unreachable" });
      },
    );
  useEffect(() => {
    check();
  }, []);
  useEffect(() => {
    if (gate.kind !== "in") return;
    load().catch((error) => {
      if (!(error instanceof ApiError && error.status === 503)) fail(error);
    });
    listen(events, () =>
      get("/api/me").catch((error) => {
        if (error instanceof ApiError && error.status === 401) check();
      }),
    );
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
  ["/", "Home"],
  ["/topics", "Topics"],
  ["/timeline", "Timeline"],
  ["/settings", "Settings"],
] as const;

const section = (path: string) => (path.startsWith("/topic/") ? "/topics" : path);

function Shell() {
  const path = location.value.path;
  const nav = (
    <nav>
      {NAV.map(([href, label]) => (
        <a href={href} class={section(path) === href ? "active" : ""}>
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

if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js", { scope: "/" }).catch(console.error);
render(<App />, document.getElementById("app")!);
