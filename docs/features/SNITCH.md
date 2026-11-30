# Snitch

The source that speaks for programs that don't know psst. It runs the scripts its settings list, and they talk to psst through it. It runs as root on each machine, with its own key, and sends through the relay. Part of [PSST](../PSST.md).

## Requirements

1. A program reports through the snitch without a line of code for psst.
2. Only the scripts the snitch starts speak through it.
3. A script sits in one place: what runs, as whom, when, and what handles its answers.
4. A script touches only its own topics.
5. The snitch knows no tool: what's specific to one is a script.

## Design

### Scripts

```toml
[[script]]
name = "drift"
user = "root"
when = "weekly"
run = "/etc/psst/scripts/drift"
answer = "/etc/psst/scripts/drift-answer"
```

- `user` is required, so a script that runs as root always says so.
- `when` takes systemd's calendar syntax, and a run missed while the machine was off happens when the snitch starts. A script without `when` runs all the time, and the snitch starts it again when it exits.
- `answer` handles the outcomes of questions whose run has already exited.
- `run` and `answer` are shell command lines. A script whose `user` isn't the snitch's own runs through `setpriv`, with that user's groups.
- A script that ends with an error is reported as a warning from the snitch.

### Commands

The snitch gives each run a secret, in an environment variable, that lives as long as the run. Scripts talk to the snitch with two commands, which pass the secret back:

- `snitch send` sends a message;
- `snitch ask` asks a question, and with `--wait`, waits for the outcome and prints it.

The snitch refuses a command without a live secret, so a program it didn't start can't speak with its key. It puts the script's name in front of every key, so `drift` writes only under `drift/`. A question asked without a key goes on the script's name, so the next run's question replaces it.

### Answers

A run waiting with `--wait` gets its outcome. Otherwise the snitch runs `answer` with the outcome on stdin, as a run of its own, so the handler can `snitch send` what it did. The snitch confirms the outcome once the run has it or the handler has exited.

### Scripts it ships

Two scripts come with the snitch, as `snitch journal` and `snitch containers`, and work like any other:

- **journal** follows the systemd journal. It reports every unit that fails, at error, until the unit next succeeds, and the entries of the programs its own settings name. The journal priority gives the level: debug as debug, info and notice as info, warning as warn, error and worse as error. A unit started by a timer gets its due time from the timer's next run, plus a margin, so changing the timer moves it.
- **containers** follows Docker's events. A container that turns unhealthy, restarts in a loop or runs out of memory sets its topic to error, and back to info once it's healthy.

## Choices

- **The snitch starts its scripts.** A socket open to every program would let any of them speak with the snitch's key.
- **The journal and containers are scripts.** The snitch stays free of any tool, and replacing them changes nothing else.
- **Scripts carry their schedule.** A script reads in one place, though the machine's timers could run it.
