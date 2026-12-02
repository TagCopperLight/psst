import { useEffect, useState } from "preact/hooks";

import { ApiError, get, post } from "../api";
import { logIn, pairWithExisting, register } from "../passkey";
import { Button, fail } from "../ui";

const POLL = 2000;

const apple = () =>
  /iPhone|iPad|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const installed = () =>
  (navigator as Navigator & { standalone?: boolean }).standalone === true || matchMedia("(display-mode: standalone)").matches;

function guessName() {
  const agent = navigator.userAgent;
  const device = /iPhone/.test(agent)
    ? "iPhone"
    : /iPad/.test(agent) || apple()
      ? "iPad"
      : /Android/.test(agent)
        ? "Android"
        : /Mac/.test(agent)
          ? "Mac"
          : /Windows/.test(agent)
            ? "Windows"
            : /Linux/.test(agent)
              ? "Linux"
              : "Device";
  const browser = /Firefox\//.test(agent)
    ? "Firefox"
    : /Edg\//.test(agent)
      ? "Edge"
      : /Chrome\//.test(agent)
        ? "Chrome"
        : /Safari\//.test(agent)
          ? "Safari"
          : "";
  return [device, browser].filter(Boolean).join(" ");
}

export function Frame({ children }: { children?: preact.ComponentChildren }) {
  return (
    <div class="entry">
      <img class="entry-logo" src="/wordmark.svg" alt="psst" />
      {children && <div class="entry-body">{children}</div>}
    </div>
  );
}

export function Login({ done }: { done: () => void }) {
  return (
    <Frame>
      <h1>Welcome back</h1>
      <Button class="primary" onClick={() => logIn().then(done)}>
        Log in with passkey
      </Button>
    </Frame>
  );
}

interface Pairing {
  code: string;
  expires: number;
  approved?: boolean;
  passkeys?: boolean;
}

export function Pair({ done }: { done: () => void }) {
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [expired, setExpired] = useState(false);
  const needsInstall = apple() && !installed();
  const start = () =>
    post<Pairing>("/api/pair", { hint: guessName() }).then((started) => {
      setExpired(false);
      setPairing(started);
    }, fail);

  useEffect(() => {
    if (needsInstall) return;
    get<Pairing>("/api/pair").then(setPairing, start);
  }, []);
  useEffect(() => {
    if (!pairing || expired || pairing.approved) return;
    const timer = setInterval(() => {
      get<Pairing>("/api/pair").then(setPairing, (error) => {
        if (error instanceof ApiError && error.status === 404) setExpired(true);
      });
    }, POLL);
    return () => clearInterval(timer);
  }, [pairing?.code, expired, pairing?.approved]);

  if (needsInstall) {
    return (
      <Frame>
        <h1>Add psst to your home screen</h1>
        <ol class="steps">
          <li>Tap Share in Safari's toolbar.</li>
          <li>Choose Add to Home Screen.</li>
          <li>Open psst from your home screen.</li>
        </ol>
      </Frame>
    );
  }
  if (pairing?.approved) {
    return (
      <Frame>
        <h1>Approved</h1>
        {pairing.passkeys ? (
          <>
            <Button class="primary" onClick={() => pairWithExisting().then(done)}>
              Use your passkey
            </Button>
            <Button class="quiet" onClick={() => register().then(done)}>
              Create a passkey on this device instead
            </Button>
          </>
        ) : (
          <Button class="primary" onClick={() => register().then(done)}>
            Create passkey
          </Button>
        )}
      </Frame>
    );
  }
  if (!pairing) return <Frame />;
  const command = `psst-web approve ${pairing.code}`;
  return (
    <Frame>
      <h1>{expired ? "This code expired" : "Approve this code from Settings"}</h1>
      <p class={`code ${expired ? "gone" : ""}`} aria-label="Code">
        <span>{pairing.code.slice(0, 4)}</span>
        <span>{pairing.code.slice(4)}</span>
      </p>
      {expired ? (
        <Button class="primary" onClick={start}>
          New code
        </Button>
      ) : (
        <>
          <p class="or">or, for the first device</p>
          <div class="command">
            <code>{command}</code>
            <Button onClick={() => navigator.clipboard.writeText(command)}>Copy</Button>
          </div>
        </>
      )}
    </Frame>
  );
}
