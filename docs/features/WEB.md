# Web app

The view that serves browsers and sends notifications to phones. Part of [PSST](../PSST.md).

## Requirements

1. It works the same on a computer and on a phone, Android or iPhone.
2. It notifies a device while the app is closed, including for what happened while the web app was stopped or cut from the server.
3. Opening the app or a notification never asks to log in on a device used within the session length, 30 days by default.
4. A device does only what its approval allows, and never more than the web app's key.
5. Adding or removing a device asks for a passkey, even inside a session.

## Design

The web app runs in its own container, next to the server's, and answers `/health` like the server ([SERVER](SERVER.md#design)). It is a view, with its own key in the server's settings ([VIEWS](VIEWS.md#keys)), and keeps a live feed open even when no browser is. Browsers talk only to it. It is also a source, under the same key: it reports a device added under the device's key at warn until someone acknowledges it, the same key at info once it's removed, and, without a key, a refused passkey and a change to the notification rules.

### Devices

A passkey proves it's you, and a device has a session. One passkey, synced by a password manager, serves every device. A session lasts the session length, and each use starts it again; when it ends, the device logs in again with any of your passkeys. A device either only reads or also acts, chosen when it's approved. Removing a device ends its session and its notifications at once. To add a device, the new browser shows a short code, valid ten minutes. On a logged-in device that acts, you type the code, name the new device (filled in from its browser), choose whether it reads or acts, and confirm with your passkey. The new browser then signs in with your passkey, or creates its own when it can't reach yours. A native mobile client ([MOBILE](MOBILE.md)) skips that second passkey step and receives its session directly upon approval, since the approving device already confirmed with a passkey. On an iPhone, the browser first asks to be added to the home screen and opened from there, since only that app can notify and it doesn't share Safari's storage. The first device, and any device once all are lost, is approved by a command run in the web app's container, and creates the first passkey.

### Notifications

A question always notifies. Any other message notifies when its level reaches the lowest level that notifies, warn by default, and, on a topic, only when it raises the topic's level or wakes it up after an acknowledgement. A missed due time counts like any other message. Rules for a source or a topic set a different lowest level or mute it; a topic's rule wins over its source's, which wins over the lowest level. Muting stops notifications only, the questions' included: the topic still shows on every page. The rules are the same for every device, and each device turns its notifications on or off. Browsers and native mobile clients using UnifiedPush ([MOBILE](MOBILE.md)) both register standard encrypted Web Push subscriptions and share the same delivery pipeline.

A topic has one notification on a device, which a newer one replaces, and a question without a key has its own. Its title holds the kind (level or question), source and topic key, its body the summary, and tapping it opens its topic, or the question when it has no key. A question's notification goes away once the question ends, and a topic's once it's acknowledged, forgotten, or back below the level that notifies, except on an iPhone, whose Safari refuses a push that shows nothing. The web app remembers the last change it handled, and when it starts again or gets the server back, it catches up and notifies as if it had seen everything happen.

### Pages

People open the app because a notification arrived, to check that everything is fine, to find out what happened before something broke, or to manage devices and notifications:

- **Home** shows only what needs someone: whether the web app reaches the server, the open questions, the problems no one has acknowledged, and keyless warnings or errors from the last 24 hours.
- **Topics**: every topic grouped by source, with its latest message and a strip of its worst level over the last seven days, where an open question shows as a question, filtered by text, source, problems or acknowledged problems. Within a source, topics under the same parent key fold into one row with their count and worst level; it opens on demand, or by itself while one of them needs someone.
- **Question**: a keyless question's items and choices, answered whole or dismissed. A question with a key is answered on its topic's page.
- **Topic**: its latest message in full, the form while it is an open question, its due time, acknowledge or unacknowledge and forget, its rule, its worst level over the last thirty days, and its history.
- **Timeline**: every message, newest first, with search and a filter by source and level; debug shows only when asked for. Consecutive identical messages from one topic on one day share a row; questions never do. Opening a message shows it in full beside the list.
- **Settings**: the devices, the lowest level that notifies, every source and topic rule, and this device's notifications.

A device that only reads sees the same pages without the actions, and changes only its own notifications. A page opens at once with what the device last loaded, then updates from the web app, and acknowledging waits for that update. A device without a connection still opens the pages it last loaded, marked as not connected, without the actions. Losing its session erases what the device kept.

### Settings and data

Its settings file holds what it needs before any page loads: its name, the server's address, the address it listens on, the address browsers open it at, and the session length. The settings page holds what only changes how it behaves, such as what notifies, and only a device that acts changes it, without a passkey: such a device can already acknowledge and answer, and the change is reported. Its data is one folder: its key, made on first start with the public half printed for the server's settings, the passkeys, the devices with their sessions and notification subscriptions, the keys it sends notifications with, the saved settings, and the last change it handled.

## Choices

- **A code, not a link.** Whoever holds a link gets in, while a code shown on the new device proves you hold both.
- **Approval from the container.** Whoever has a shell on the web app's machine can already read everything, so it costs no security and nothing can lock you out.
- **One passkey for every device.** A device is known by its approval and its session, so a passkey only proves it's you, and one synced passkey saves making one per device. The code still guards adding a device: holding the passkey alone gets no new browser in.
- **The summary travels in the notification.** Notifications pass through Apple's or Google's servers encrypted, and showing the summary saves opening the app for most of them.
