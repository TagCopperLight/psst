# Server

Where messages are kept and every state is held. Part of [PSST](../PSST.md).

## Requirements

1. Its settings fit in one file, so any config tool can write them.
2. Its data is one folder.
3. It keeps every message.

## Design

The server runs in a container, behind a reverse proxy that serves HTTPS.

The settings hold the address the server listens on, each source's name with its public key, the view keys no view can remove ([VIEWS](VIEWS.md#the-cli)), and what wakes an acknowledged topic up: any new message, the default, or only one of a higher level ([PROTOCOL](PROTOCOL.md#topics)).

The data folder holds one database with every message, topic state, question, outcome and device key. It also holds the server's key, made on first start: every source needs its public half, which the server prints when it starts.
