# Server

Where messages are kept and every state is held. Part of [PSST](../PSST.md).

## Requirements

1. Its settings fit in one file, so any config tool can write them.
2. Its data is one folder.
3. It keeps every message.

## Design

The server runs in a container, behind a reverse proxy that serves HTTPS. It answers `/health` only when it can read its database, and the image checks that address, so the container shows unhealthy when the server stops answering.

The settings hold the address the server listens on, each source's name with its public key, each view's name with its public key and whether it acts ([VIEWS](VIEWS.md#keys)), and what wakes an acknowledged topic up: any new message, the default, or only one of a higher level ([PROTOCOL](PROTOCOL.md#topics)).

The data folder holds one database with every message, topic state, question and outcome. It also holds the server's key, made on first start: every source needs its public half, which the server prints when it starts.
