# Views

How views read messages and act on them. Part of [PSST](../PSST.md).

## Requirements

1. Every rule about how and when a message reaches someone belongs to a view, including who reaches the view and from which device.
2. A change made by one view reaches every other view as it happens.
3. A view does only what its key allows.

## Design

### What the server offers

The server gives each view a live feed of what changes: new messages, topic states, acknowledgements, forgotten topics and question outcomes. A view can also list the topics and the questions still open, and page through every message, newest first, filtered by source, key, lowest level and text, and sum up each topic's activity as its worst level in each slice of a time span. The server numbers messages in the order it takes them, so a view that was away asks for everything after the last number it saw.

A view acts on the server with five actions: **acknowledge**, **unacknowledge** or **forget** a topic, **answer** or **dismiss** a question ([PROTOCOL](PROTOCOL.md)).

### Keys

Each view has an Ed25519 key pair, and logs in by signing a challenge from the server. The server's settings list each view's public key under its name, and whether it only reads or also acts.

### The views

- **The CLI** is a program of its own, with the server's address and its key file in its settings.
- **The web app** runs in its own container and serves browsers, on a computer or a phone ([WEB](WEB.md)).

### The server's own events

The server is a source too, for what happens to it: a message it refused (under `sources`), a view whose login it refused (under `views`). Every view sees these events like any other topic.
