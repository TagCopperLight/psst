# Mobile

The Android app that hosts the web app without browser chrome and delivers native Android notifications. Part of [PSST](../PSST.md).

## Requirements

1. Shows the web app's UI directly inside a native shell so the two never diverge.
2. Enrolls through the web app's device approval code without requiring a passkey inside the WebView, and stays signed in within the session length.
3. Receives notifications while closed over UnifiedPush, following the web app's notification rules and the device's own on/off toggle.
4. Renders native Android notifications with the psst icon, per-severity notification channels, inline actions, tap-to-open to the relevant topic or question, and automatic dismissal when resolved elsewhere.
5. Follows the device's read-only or acts permission: a read-only device never exposes mutating notification actions.

## Design

### Shell and WebView

The app is a thin native Kotlin shell hosting a full-screen WebView pointed at the user's `psst-web` address. It opens at once with what it last showed, even without a connection. It handles Android back-gesture navigation, which first closes an open panel, opens external links in the system browser, and deep-links straight to the right topic or question when opened from a notification.

### Enrollment and authentication

On first launch, the app asks for the `psst-web` address and requests a short enrollment code. Approving that code from an existing acting device (confirmed with a passkey) or from the web app's container CLI issues a session token directly to the app. The app injects that session into the WebView and reuses it for native actions such as acknowledging from a notification or registering push subscriptions. Removing the device from Settings ends its session and its notifications at once.

### Notifications

The app uses UnifiedPush rather than a persistent background socket. On enrollment (and whenever notifications are enabled), it registers an endpoint with the user's UnifiedPush distributor and sends that endpoint and its Web Push encryption keys to `psst-web`. `psst-web` delivers encrypted payloads through the same notification pipeline and rules as browsers ([WEB](WEB.md#notifications)).

When a push arrives, the app renders a native Android notification:

- **Channels**: separate Android notification channels by kind and level (`Question`, `Error`, `Warn`, `Info`) so sound, vibration, heads-up display, and Do Not Disturb bypass can be configured per severity.
- **Grouping and replacement**: one notification per topic, replaced by newer updates, and one per keyless question.
- **Actions**: topic notifications include an inline **Acknowledge** action when the device is allowed to act, sent directly to `psst-web`. The notification goes away at once, and comes back if the acknowledgement couldn't be sent.
- **Dismissal**: a silent dismissal push clears the notification once a question ends or a topic is acknowledged, forgotten, or back below the level that notifies.

### Widgets (planned)

Because the shell is native Kotlin and holds a device session, home-screen widgets can be added later directly against `psst-web`'s API without changing the WebView.

## Choices

- **Thin native shell with a WebView, not a separate native UI or bundled hybrid app.** Keeps the UI identical to `psst-web` with zero duplication and no APK rebuilds when the web UI changes, while still giving full access to native Android notifications and future widgets.
- **UnifiedPush over FCM or a foreground service.** Battery-friendly in Android Doze mode, self-hostable with no Google Play Services dependency, and reuses `psst-web`'s encrypted Web Push delivery.
- **Device-code pairing without an in-WebView passkey.** Android's WebView does not support WebAuthn reliably. Confirming the approval code with a passkey on an existing device already proves ownership, and the issued token works for both the WebView and native background actions.
