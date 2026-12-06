# Desktop

The Linux desktop view that sits in the system tray and shows native notifications over D-Bus. Part of [PSST](../PSST.md).

## Requirements

1. It connects directly to the server as a view, with its own Ed25519 key, and reconnects on its own.
2. Notifications show the psst icon, the level or question kind with source and key in the title, and the message summary in the body.
3. A notification closes automatically once its question ends or its topic is acknowledged, forgotten, or back below the level that notifies.
4. The tray icon reflects whether the daemon is connected and whether any question, error, or warning needs attention.

## Design

`psst-desktop` runs as a user session service. It opens a `ViewClient` connection to the server, syncs the current open questions and topics into the tray on first start without re-notifying past state, and notifies on live events and on changes that happened while disconnected.

### Notifications

Notifications go directly to `org.freedesktop.Notifications` over the session D-Bus with the embedded psst icon in `image-data` and urgency mapped by kind and level (low for debug/info, normal for warn, critical for error and question).

- When `web` is set, clicking a notification opens the topic, question, or timeline page in the browser via `xdg-open`.
- Topic notifications include an **Acknowledge** action that sends `Request::Acknowledge` directly to the server.

### System tray

The tray uses the StatusNotifierItem protocol (`ksni`), rendering the embedded psst icon with a status dot when disconnected or when questions, errors, or warnings are open. Its menu shows the current status, opens the web app when `web` is set, toggles local notification muting, and quits.

### Settings

By default `psst-desktop` reads `~/.config/psst/desktop.toml` (or a path passed on the command line):

```toml
server = "wss://psst.example.com"
name = "laptop"
key = "desktop.key"
web = "https://psst.example.com"
lowest = "warn"

[sources]
noisy-host = "mute"

[topics.server]
backup = "error"
```

`key` is resolved relative to the settings file's directory. `web`, `lowest`, `sources`, and `topics` are optional; `lowest` defaults to `warn`, and rules follow the same precedence as [WEB](WEB.md#notifications).
