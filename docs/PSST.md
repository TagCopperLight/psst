# psst

psst is a server that gathers the messages of apps, scripts and machines, and lets views read them and answer the source that sent them.

## Requirements

1. Sources and views know only the server, never each other.
2. The server holds every state, so every view shows the same one.
3. Messages under one key describe one thing, and the latest gives its state.
4. A source is known by its key: the server takes a message as a source's only when that source signed it.
5. An answer reaches only the source that asked.

## Concepts

- **Source**: anything that sends messages, such as an app, a script or a snitch.
- **View**: anything that reads messages and answers them, such as the web app or the CLI.
- **Level**: how important a message is: debug, info, warn or error.
- **Topic**: one thing a source reports on under a key. Its latest message gives its state, and can say when the next one is due.
- **Relay**: psst's service on each machine. It carries its sources' messages to the server, keeps them while the machine is offline, and holds answers until their source collects them.
- **Snitch**: a source that speaks for programs that don't know psst. It turns their logs and container events into messages, and runs the scripts that ask questions for them.

## How it fits together

```mermaid
flowchart LR
    tools["Logs, containers"] -.-> snitch
    subgraph sources["Sources"]
        apps["Apps"]
        scripts["Scripts"]
        snitch["Snitch"]
    end
    subgraph views["Views"]
        web["Web app"]
        popups["Popups"]
        cli["CLI"]
    end
    sources -- "messages" --> relay["Relay"]
    relay -- "answers" --> sources
    relay -- "messages" --> server[("Server")]
    server -- "answers" --> relay
    sources -. "direct" .-> server
    server -- "messages" --> views
    views -- "answers" --> server
```

## Features

| File                             | What it covers                                     |
| -------------------------------- | -------------------------------------------------- |
| [PROTOCOL](features/PROTOCOL.md) | Messages, topics, questions and how they're delivered |
| [VIEWS](features/VIEWS.md)       | What views get from the server, their keys, push      |
| [RELAY](features/RELAY.md)       | Carrying a machine's messages and outcomes            |
| [SNITCH](features/SNITCH.md)     | The journal, containers and question jobs             |
| [SERVER](features/SERVER.md)     | Settings and stored data                              |
