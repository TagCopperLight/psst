# Snitch

The source that speaks for programs that don't know psst. It runs as root on each machine, with its own key, and sends through the relay. Part of [PSST](../PSST.md).

## Requirements

1. A program reports through the snitch without a line of code for psst.
2. A job sits in one place: when it runs, what it asks, and what it does with the answer.
3. The snitch knows no tool: what's specific to one is a script its settings name.
4. Only jobs ask questions, never logs.

## Design

### The journal

The snitch follows the systemd journal and reports:

- every unit that fails, at error, until the unit next succeeds;
- entries from the programs its settings name, with the fields that make their key.

The journal priority gives the level: debug as debug, info and notice as info, warning as warn, error and worse as error. A unit started by a timer gets its deadline from the timer's next run, plus a margin, so changing the timer moves the deadline.

### Containers

The snitch follows Docker's events. A container that turns unhealthy, restarts in a loop or runs out of memory sets its topic, keyed by its name, to error, and back to info once it's healthy.

### Jobs

A job asks a question on a schedule and acts on the answer:

```toml
[[job]]
name = "drift"
when = "weekly"
ask = "/etc/psst/jobs/drift-ask"
answer = "/etc/psst/jobs/drift-answer"
```

`when` takes systemd's calendar syntax, and a run missed while the machine was off happens when the snitch starts. `ask` prints a form, which the snitch sends as a question on the job's name. When the outcome comes, the snitch runs `answer` with it on stdin. The next run replaces a question left unanswered.

Mothership's weekly review, for example: `drift-ask` turns `mothership scan --json` into a form, and `drift-answer` turns the choices into `mothership review --answers`. Neither mothership nor the snitch knows the other.

## Choices

- **Jobs carry their schedule.** A job reads in one place, though the machine's timers could run it.
