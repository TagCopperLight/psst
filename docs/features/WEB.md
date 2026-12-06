# Web app

The view that serves browsers and sends notifications to phones. Part of [PSST](../PSST.md).

## Requirements

1. It works the same on a computer and on a phone, Android or iPhone.
2. It notifies a device while the app is closed, including for what happened while the web app was stopped or cut from the server.
3. Opening the app or a notification never asks to log in on a device used within the session length, 30 days by default.
4. A device does only what its approval allows, and never more than the web app's key.
5. Adding or removing a device asks for a passkey, even inside a session.

## Design

The web app runs in its own container, next to the server's, and answers `/health` like the server ([SERVER](SERVER.md#design)). It is a view, with its own key in the server's settings ([VIEWS](VIEWS.md#keys)), and keeps a live feed open even when no browser is. Browsers talk only to it. It is also a source, under the same key, so every view sees what happens to it like any other message.

### Devices

A passkey proves it's you, and a device has a session. One passkey, synced by a password manager, serves every device. A session lasts the session length, and each use starts it again. When it ends, the device logs in again with any of your passkeys.

A device either only reads or also acts, chosen when it's approved. Removing a device ends its session and its notifications at once.

### Adding a device

1. On an iPhone, the new browser first asks you to add the app to the home screen and open it from there, since only that app can notify and it doesn't share Safari's storage.
2. The new browser shows a short code and waits. The code lasts ten minutes.
3. On a logged-in device that acts, you type the code, name the new device, which comes filled in from its browser, choose whether it reads or acts, and confirm with your passkey.
4. The new browser signs in with your passkey and gets its session. A browser that can't reach your passkey creates one of its own instead.

The first device, and any device once all are lost, is approved by a command run in the web app's container instead of step 3. The first device creates the first passkey.

### Notifications

A question always notifies. Any other message notifies when its level reaches the lowest level that notifies, warn by default, and, on a topic, only when it raises the topic's level or wakes it up after an acknowledgement. A missed due time counts like any other message.

Rules for a source or a topic either set a different lowest level or mute it. A topic's rule wins over its source's, which wins over the lowest level. Muting stops notifications only, the questions' included: the topic still shows on every page.

The rules are the same for every device, and each device turns its notifications on or off. A topic has one notification on a device, which a newer one replaces, and a question without a key has its own. A notification puts the kind (level or question), source, and topic key in its title and the message's summary in its body, and tapping it opens its topic, or the question when it has no key. A question's notification goes away once the question ends, and a topic's once it's acknowledged, forgotten, or back below the level that notifies, except on an iPhone, whose Safari refuses a push that shows nothing.

The web app remembers the last change it handled. When it starts again or gets the server back, it catches up on everything since, and notifies as if it had seen it happen.

### Pages

People open the app for four reasons: a notification arrived, to check that everything is fine, to find out what happened before something broke, and to manage devices and notifications. The pages follow them:

- **Home** shows only what needs someone: whether the web app reaches the server, the open questions, the problems no one has acknowledged, and recent keyless warnings or errors from the last 24 hours.
- **Topics**: every topic grouped by source, each with its latest message and a strip of its worst level over the last seven days, where an open question shows as a question, filtered by text, source, problems or acknowledged problems.
- **Question**: its items and choices, answered whole or dismissed, for a question without a key. A question with a key is answered on its topic's page.
- **Topic**: its latest message in full, with the form to answer it while it is an open question, its due time, acknowledge or unacknowledge and forget, its worst level over the last thirty days, and its history.
- **Timeline**: every message, newest first, keyed or not, with search and a filter by source and level. Debug messages show only when asked for. Consecutive identical messages from one topic on one day share a row, with the same body and signer; questions never do. A message on a topic links to it, and opening any message shows it in full beside the list.
- **Settings**: the devices, the lowest level that notifies, every source and topic rule, and this device's notifications. A topic's rule can also be set from its page.

A device that only reads sees the same pages without the actions, and changes only its own notifications.

A device without a connection still opens the app and the pages it last loaded, marked as not connected, without the actions.

### What it reports

As a source, the web app reports a device added, under the device's key at warn until someone acknowledges it, and the same key at info once it's removed. It also reports, without a key, a refused passkey and a change to the notification rules.

### Settings

Its settings file holds what it needs before any page loads: its name, the server's address, the address it listens on, the address browsers open it at, and the session length. It makes its key on first start, in its data folder, and prints the public half for the server's settings. The settings page holds what only changes how it behaves, such as what notifies, and saves it in its data folder. Only a device that acts changes them. It needs no passkey: a device that acts can already acknowledge and answer, so a passkey here would guard nothing more, and the change is reported like any other.

### Data

Its data is one folder: its key, the passkeys, the devices with their sessions and notification subscriptions, the keys it sends notifications with, the settings saved from the settings page, and the last change it handled.

## Choices

- **A code, not a link.** Whoever holds a link gets in, while a code shown on the new device proves you hold both.
- **Approval from the container.** Whoever has a shell on the web app's machine can already read everything, so it costs no security and nothing can lock you out.
- **One passkey for every device.** A device is known by its approval and its session, so a passkey only proves it's you, and one synced passkey saves making one per device. The code still guards adding a device: holding the passkey alone gets no new browser in.
- **The summary travels in the notification.** Notifications pass through Apple's or Google's servers encrypted, and showing the summary saves opening the app for most of them.
