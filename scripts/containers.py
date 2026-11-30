#!/usr/bin/env python3
import json
import select
import subprocess
import sys
import time
from dataclasses import dataclass, field

from snitch import Report, send

LOOP_WINDOW = 300
LOOP_DEATHS = 3


@dataclass
class Container:
    deaths: list[float] = field(default_factory=list)
    broken: bool = False
    up_since: float | None = None


class Containers:
    def __init__(self):
        self.containers: dict[str, Container] = {}

    def read(self, event: dict, now: float) -> Report | None:
        name = event.get("Actor", {}).get("Attributes", {}).get("name")
        if name is None:
            return None
        container = self.containers.setdefault(name, Container())
        match event.get("Action"):
            case "oom":
                level, summary = "error", f"{name} ran out of memory"
            case "health_status: unhealthy":
                level, summary = "error", f"{name} is unhealthy"
            case "health_status: healthy" if container.broken:
                level, summary = "info", f"{name} is healthy"
            case "die":
                container.up_since = None
                container.deaths = [d for d in container.deaths if now - d <= LOOP_WINDOW] + [now]
                if len(container.deaths) < LOOP_DEATHS:
                    return None
                level, summary = "error", f"{name} is restarting in a loop"
            case "start":
                container.up_since = now
                return None
            case _:
                return None
        container.broken = level == "error"
        return Report(level, name, summary)

    def next_settled(self) -> float | None:
        ups = [c.up_since for c in self.containers.values() if c.broken and c.up_since is not None]
        return min(ups) + LOOP_WINDOW if ups else None

    def settle(self, now: float) -> list[Report]:
        settled = []
        for name, container in self.containers.items():
            if container.broken and container.up_since is not None and now - container.up_since >= LOOP_WINDOW:
                container.broken = False
                container.deaths = []
                settled.append(Report("info", name, f"{name} is running again"))
        return settled


def main() -> None:
    events = subprocess.Popen(
        ["docker", "events", "--filter", "type=container", "--format", "{{json .}}"],
        stdout=subprocess.PIPE,
        text=True,
    )
    containers = Containers()
    while True:
        settled = containers.next_settled()
        timeout = None if settled is None else max(0, settled - time.monotonic())
        ready, _, _ = select.select([events.stdout], [], [], timeout)
        if not ready:
            for report in containers.settle(time.monotonic()):
                send(report)
            continue
        line = events.stdout.readline()
        if not line:
            sys.exit(f"docker events stopped with {events.wait()}")
        report = containers.read(json.loads(line), time.monotonic())
        if report is not None:
            send(report)


if __name__ == "__main__":
    main()
