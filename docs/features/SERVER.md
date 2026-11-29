# Server

Where messages are kept and every state is held. Part of [PSST](../PSST.md).

## Requirements

1. Its settings fit in one file, so any config tool can write them.
2. Its data is one folder.
3. It keeps every message.

## Design

The settings hold the address the server listens on and each source's name with its public key. Every rule about notifying lives in views, so there's nothing else to set.

The data folder holds one database with every message, topic state, question, outcome and view key, and the socket the built-in CLI talks through ([VIEWS](VIEWS.md#the-built-in-cli)).
