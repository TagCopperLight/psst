# Views

How views read messages and act on them. Part of [PSST](../PSST.md).

## Requirements

1. Every rule about how and when a message reaches someone belongs to a view.
2. A change made by one view reaches every other view as it happens.
3. A view does only what its key allows.

## Design

### What the server offers

The server gives each view a live feed of what changes: new messages, topic states, acknowledgements, forgotten topics and question outcomes. A view can also list the topics and the questions still open, page through a source's history, and search it.

A view acts on the server with four actions: **acknowledge** or **forget** a topic, **answer** or **dismiss** a question ([PROTOCOL](PROTOCOL.md)).

### Keys

Each view has a key pair, and logs in by signing a challenge from the server. The web app uses a passkey on each device, and the other views hold a key file. A view key either only reads, or also acts.

A view that acts can add a device and remove one. The server keeps the keys of devices added this way in its database.

### The CLI

The CLI is a program of its own, with the server's address and its key file in its settings. The server's settings can also list view keys, usually the CLI's. Those views always act and no view removes them, so they approve the first device, and get access back once every device is lost.

### The server's own events

The server is a source too, for what happens to it: a device added or removed, a message it refused, a view whose login it refused. Every view sees these events, so a device added behind the user's back shows up like any other message.

## Choices

- **Views add devices, the settings add sources.** Devices come and go more often than sources, and a device being added is in the hand of whoever adds it. The settings keep only the views that must always work.
