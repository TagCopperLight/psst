# Views

How views read messages and act on them. Part of [PSST](../PSST.md).

## Requirements

1. Every rule about how and when a message reaches someone belongs to a view.
2. A change made by one view reaches every other view as it happens.
3. A view does only what its key allows.

## Design

### What the server offers

The server gives each view a live feed of what changes: new messages, topic states, acknowledgements, forgotten topics and question outcomes. A view can also search the history.

A view acts on the server with four actions: **acknowledge** or **forget** a topic, **answer** or **dismiss** a question ([PROTOCOL](PROTOCOL.md)).

### Keys

Each view has a key pair. The web app uses a passkey on each device, and the other views hold a key file. A view key either only reads, or also acts.

A view that acts can add a device and remove one. The server keeps view keys in its database.

### The built-in CLI

The CLI on the server's machine is a view that's always there. It talks to the server through a local socket, so being the server's user on its machine is its proof, and no view can remove it. It approves the first device, and gets access back if every device is lost. A CLI on another machine is an ordinary view with its own key.

### The server's own events

The server is a source too, for what happens to it: a device added or removed, a message dropped for a bad signature. Every view sees these events, so a device added behind the user's back shows up like any other message.

### Push

Push is a view. It follows the feed and sends Web Push to the devices that subscribed, by its own rules: which levels ping, how often an open topic is reminded, what's snoozed. Another push view could follow other rules, without the server knowing.

## Choices

- **View keys live in the database, source keys in the settings.** Devices come and go more often than sources, and a device being added is in the hand of whoever adds it.
