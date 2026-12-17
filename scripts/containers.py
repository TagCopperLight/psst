#!/usr/bin/env python3
import json
import os
import select
import subprocess
import sys
import time
from dataclasses import dataclass, field

from snitch import Report, send

LOOP_WINDOW = 300
LOOP_DEATHS = 3
LOG_LINES = 30
MAX_BODY = 16384
RECONNECT_TRIES = 3
RECONNECT_DELAY = 5
STABLE_AFTER = 60
PROJECT = "com.docker.compose.project"
SERVICE = "com.docker.compose.service"


def topic(name: str, labels: dict) -> str:
    project, service = labels.get(PROJECT), labels.get(SERVICE)
    if not (project and service):
        return f"containers/{name}"
    if service == project or project.endswith(f"-{service}"):
        return f"containers/{project}"
    return f"containers/{project}-{service.removeprefix(f'{project}-')}"


@dataclass
class Container:
    key: str
    deaths: list[float] = field(default_factory=list)
    broken: bool = False
    up_since: float | None = None


class Containers:
    def __init__(self, container_log=None, reported: dict[str, str] | None = None, save=None):
        self.containers: dict[str, Container] = {}
        self.container_log = container_log or (lambda name: None)
        self.reported = reported if reported is not None else {}
        self.save = save or (lambda reported: None)

    def start(self, found: list[dict]) -> list[Report]:
        reports = []
        for inspected in found:
            name = inspected["Name"].removeprefix("/")
            container = self.containers.setdefault(name, Container(topic(name, inspected["Config"]["Labels"] or {})))
            state = inspected["State"]
            match state["Status"], (state.get("Health") or {}).get("Status"):
                case "restarting", _:
                    level, summary = "error", "Restarting in a loop"
                case _, "unhealthy":
                    level, summary = "error", "Unhealthy"
                case _, "healthy":
                    level, summary = "info", "Healthy"
                case _:
                    level, summary = "info", "Running"
            container.broken = level == "error"
            if self.reported.get(container.key) != summary:
                reports.append(self.report(name, container, level, summary))
        return reports

    def read(self, event: dict, now: float) -> Report | None:
        attributes = event.get("Actor", {}).get("Attributes", {})
        name = attributes.get("name")
        if name is None:
            return None
        container = self.containers.setdefault(name, Container(topic(name, attributes)))
        match event.get("Action"):
            case "oom":
                level, summary = "error", "Ran out of memory"
            case "health_status: unhealthy":
                level, summary = "error", "Unhealthy"
            case "health_status: healthy" if container.broken:
                level, summary = "info", "Healthy again"
            case "die":
                container.up_since = None
                container.deaths = [d for d in container.deaths if now - d <= LOOP_WINDOW] + [now]
                if len(container.deaths) < LOOP_DEATHS:
                    return None
                level, summary = "error", "Restarting in a loop"
            case "start":
                container.up_since = now
                return None
            case _:
                return None
        return self.report(name, container, level, summary)

    def report(self, name: str, container: Container, level: str, summary: str) -> Report:
        container.broken = level == "error"
        body = self.container_log(name) if container.broken else None
        self.reported[container.key] = summary
        self.save(self.reported)
        return Report(level, container.key, summary, body=body)

    def next_settled(self) -> float | None:
        ups = [c.up_since for c in self.containers.values() if c.broken and c.up_since is not None]
        return min(ups) + LOOP_WINDOW if ups else None

    def settle(self, now: float) -> list[Report]:
        settled = []
        for name, container in self.containers.items():
            if container.broken and container.up_since is not None and now - container.up_since >= LOOP_WINDOW:
                container.broken = False
                container.deaths = []
                settled.append(self.report(name, container, "info", "Running again"))
        return settled


def tail(text: str) -> str:
    if len(text) <= MAX_BODY:
        return text
    trimmed = text[-MAX_BODY:]
    newline = trimmed.find("\n")
    return trimmed[newline + 1 :] if newline != -1 else trimmed


def read_container_log(name: str) -> str | None:
    ran = subprocess.run(
        ["docker", "logs", "--tail", str(LOG_LINES), name],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        check=False,
    )
    if ran.returncode == 0 and ran.stdout.strip():
        return tail(ran.stdout.strip())
    return None


def running() -> list[dict]:
    docker = lambda *args: subprocess.run(["docker", *args], capture_output=True, text=True, check=True).stdout
    ids = docker("ps", "--quiet").split()
    return json.loads(docker("inspect", *ids)) if ids else []


def load_reported(path: str) -> dict[str, str]:
    try:
        with open(path) as file:
            return json.load(file)
    except FileNotFoundError:
        return {}


def save_reported(path: str, reported: dict[str, str]) -> None:
    written = f"{path}.new"
    with open(written, "w") as file:
        json.dump(reported, file, sort_keys=True)
    os.replace(written, path)


def main() -> None:
    state = os.path.join(os.environ["STATE_DIRECTORY"], "containers.json")
    containers = Containers(read_container_log, load_reported(state), lambda reported: save_reported(state, reported))
    for report in containers.start(running()):
        send(report)
    disconnects = 0
    while True:
        started = time.monotonic()
        events = subprocess.Popen(
            ["docker", "events", "--filter", "type=container", "--format", "{{json .}}"],
            stdout=subprocess.PIPE,
            text=True,
        )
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
                code = events.wait()
                if time.monotonic() - started >= STABLE_AFTER:
                    disconnects = 0
                disconnects += 1
                if disconnects >= RECONNECT_TRIES:
                    sys.exit(f"docker events stopped with {code}")
                time.sleep(RECONNECT_DELAY)
                break
            report = containers.read(json.loads(line), time.monotonic())
            if report is not None:
                send(report)


if __name__ == "__main__":
    main()
