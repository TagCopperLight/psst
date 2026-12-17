# Snitch

The source that speaks for programs that don't know psst. It runs the scripts its settings list, and they talk to psst through it. It runs as root on each machine, with its own key, and sends through the relay. Part of [PSST](../PSST.md).

## Requirements

1. A program reports through the snitch without a line of code for psst.
2. Only the scripts the snitch starts speak through it.
3. A script sits in one place: what runs, as whom, when, and what handles its answers.
4. A script touches only its own topics.
5. The snitch knows no tool: what's specific to one is a script.

## Design

The snitch's settings name it as a source and hold its key, the server's public key, the address it sends to, which is the relay's socket unless they say otherwise, and its scripts.

### Scripts

```toml
[[script]]
name = "drift"
user = "root"
when = "weekly"
run = "/etc/psst/scripts/drift"
answer = "/etc/psst/scripts/drift-answer"
topics = ["drift"]
```

- `user` is required, so a script that runs as root always says so. A script whose `user` isn't the snitch's own runs through `setpriv`, with that user's groups.
- `when` takes systemd's calendar syntax, and a run missed while the machine was off happens when the snitch starts. A newly listed script waits for its first scheduled time. A script without `when` runs all the time, and the snitch starts it again when it exits.
- `topics` lists the topics the script writes under: the first part of each key it sends must be one of them. No two scripts list the same topic, and none lists `snitch`.
- `run` and `answer` are shell command lines. `answer` handles the outcomes of questions whose run has already exited.
- Each script gets a folder of its own for the state it keeps, owned by its `user` and named in `STATE_DIRECTORY`.
- A script that ends with an error is reported as a warning under `snitch/<name>`, with the tail of its stderr as the body. It recovers to info on the same topic once a run succeeds, or once a long-running script stays up cleanly.

### Commands

The snitch gives each run a secret, in an environment variable, that lives as long as the run. Scripts talk to the snitch with two commands, which pass the secret back: `snitch send` sends a message, and `snitch ask` asks a question under a key it must give and, with `--wait`, waits for the outcome and prints it. The snitch refuses a command without a live secret, so a program it didn't start can't speak with its key. It refuses a key outside the script's topics, so `drift` writes only to `drift` and the keys under it. A question replaces the open one on its key, so a script that asks the same question at each run reuses its key, and gives different questions different keys.

A run waiting with `--wait` gets its outcome. Otherwise the snitch runs `answer` with the outcome on stdin, as a run of its own, so the handler can `snitch send` what it did. The snitch confirms the outcome once the run has it or the handler has exited.

### Scripts it ships

Two scripts come with psst, for convenience: a machine copies the ones it wants next to its own, and they speak through `snitch send` like any other.

- **The journal script** follows the systemd journal. It reports every system unit that fails, at error under `units/<unit>`, with its recent journal output as the body, until the unit next succeeds, so only failing units get a topic. Its settings can move a unit to another key, or leave it out when its program reports its own failures; they can also limit it to the units they list. It remembers the units it reported across restarts. At start it reports the units already failed and the recovery of those that came back while it wasn't running; other entries written meanwhile are missed. It also reports the entries of the programs its own settings name, on the key their entry's fields give, turning lines after the first into the body. The journal priority gives the level: debug as debug, info and notice as info, warning as warn, error and worse as error. A failed unit started by a timer, or a program whose entry names a `timer`, gets its due time from the timer's next run, plus an hour, so changing the timer moves it.
- **The containers script** follows Docker's events, retrying briefly if Docker restarts. Each container's topic is `containers/<project>-<service>` for a Compose service, without repeating a word the two share, or `containers/<name>` otherwise. At start it reports each running container whose state changed since it last reported it, so a restart stays quiet. A container that turns unhealthy, runs out of memory, or exits three times within five minutes sets its topic to error, with its recent container logs as the body. It goes back to info once it's healthy, or once it has stayed up five minutes.

## Choices

- **The snitch starts its scripts.** A socket open to every program would let any of them speak with the snitch's key.
- **The journal and containers are scripts.** The snitch stays free of any tool, and replacing them changes nothing else.
- **Scripts list their topics.** Keys name what they report, like `backups/photos`, rather than the script that saw it, and the settings still keep two scripts off each other's topics.
- **Scripts carry their schedule.** A script reads in one place, though the machine's timers could run it.
