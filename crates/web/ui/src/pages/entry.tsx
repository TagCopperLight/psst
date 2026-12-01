import { useEffect, useState } from "preact/hooks";

import { ApiError, get, post } from "../api";
import { logIn, pairWithExisting, register } from "../passkey";
import { Button, fail, now } from "../ui";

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
      {children}
    </div>
  );
}

export function Login({ done }: { done: () => void }) {
  return (
    <Frame>
      <h1>Welcome back</h1>
      <p class="dim">Your session ended. Your passkey opens a new one.</p>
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
        <p class="dim">On an iPhone, only the home screen app can notify you.</p>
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
            <Button onClick={() => register().then(done)}>Create a passkey on this device</Button>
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
  const minutes = Math.max(0, Math.ceil((pairing.expires * 1000 - Math.max(now.value, Date.now())) / 60_000));
  const command = `psst-web approve ${pairing.code}`;
  return (
    <Frame>
      <h1>Add this device</h1>
      <p>
        {expired
          ? "This code expired."
          : `Within ${minutes} min, type this code in Settings on a device already in psst.`}
      </p>
      <p class={`code ${expired ? "gone" : ""}`} aria-label="Code">
        <span>{pairing.code.slice(0, 4)}</span>
        <span>{pairing.code.slice(4)}</span>
      </p>
      {expired && (
        <Button class="primary" onClick={start}>
          New code
        </Button>
      )}
      <div class="first">
        <p class="dim small">First device? Run this in the web app's container:</p>
        <div class="command">
          <code>{command}</code>
          <Button onClick={() => navigator.clipboard.writeText(command)}>Copy</Button>
        </div>
      </div>
    </Frame>
  );
}
