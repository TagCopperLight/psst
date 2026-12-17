#!/usr/bin/env python3
import json
import os
import subprocess
import sys
import tomllib

from dataclasses import dataclass, field

from snitch import Report, send

UNIT_FAILED = "d9b373ed55a64feb8242e02dbe79a49c"
UNIT_STARTED = "39f53479d3a045ac8e11786248231fbf"
UNIT_SUCCEEDED = "7ad2d189f7e94e70a38c781354912448"
RECOVERED = "Recovered"
TIMER_MARGIN = 3600
LOG_LINES = 50
MAX_BODY = 16384
RESULTS = {
    "exit-code": "exited with an error",
    "signal": "killed by a signal",
    "core-dump": "crashed",
    "timeout": "timed out",
    "watchdog": "stopped answering its watchdog",
    "start-limit-hit": "restarted too often",
}


@dataclass
class Program:
    keys: list[str] = field(default_factory=list)
    timer: str | None = None


class Journal:
    def __init__(
        self,
        programs: dict[str, list[str] | Program],
        failed: set[str],
        unit_log=None,
        save=None,
        units: dict[str, str | None] | None = None,
        every_unit: bool = True,
    ):
        self.programs = {
            name: spec if isinstance(spec, Program) else Program(spec)
            for name, spec in programs.items()
        }
        self.units = units or {}
        self.every_unit = every_unit
        self.failed = failed
        self.unit_log = unit_log or (lambda unit, invocation: None)
        self.save = save or (lambda failed: None)

    def key(self, unit: str) -> str | None:
        if unit in self.units:
            return self.units[unit]
        return f"units/{unit.removesuffix('.service')}" if self.every_unit else None

    def start(self, failed_now: set[str], active_state) -> list[Report]:
        failed_now = {unit for unit in failed_now if self.key(unit)}
        reports = [
            Report("error", self.key(unit), "Failed", body=self.unit_log(unit, None))
            for unit in sorted(failed_now)
        ]
        for unit in sorted(self.failed - failed_now):
            if active_state(unit) != "activating":
                self.failed.remove(unit)
                if self.key(unit):
                    reports.append(Report("info", self.key(unit), RECOVERED))
        self.failed |= failed_now
        self.save(self.failed)
        return reports

    def read(self, entry: dict) -> tuple[Report, str | None] | None:
        field = lambda name: text(entry.get(name))
        unit = field("UNIT")
        if unit is not None:
            key = self.key(unit)
            if key is None:
                return None
            message_id = field("MESSAGE_ID")
            if message_id == UNIT_FAILED:
                self.failed.add(unit)
                self.save(self.failed)
                result = field("UNIT_RESULT")
                summary = f"Failed: {RESULTS.get(result, result)}" if result else "Failed"
                body = self.unit_log(unit, field("INVOCATION_ID"))
                return Report("error", key, summary, body=body), unit
            done = message_id == UNIT_SUCCEEDED or (
                message_id == UNIT_STARTED and field("JOB_RESULT") == "done"
            )
            if done and unit in self.failed:
                self.failed.remove(unit)
                self.save(self.failed)
                return Report("info", key, RECOVERED), None
            return None
        identifier = field("SYSLOG_IDENTIFIER")
        message = field("MESSAGE")
        if identifier not in self.programs or message is None:
            return None
        program = self.programs[identifier]
        key = None
        if program.keys:
            parts = [field(name) for name in program.keys]
            if None in parts:
                return None
            key = "/".join(parts)
        summary, body = split_message(message)
        report = Report(level(field("PRIORITY")), key, summary, body=body)
        return report, program.timer


def level(priority: str | None) -> str:
    match priority:
        case "7":
            return "debug"
        case "5" | "6" | None:
            return "info"
        case "4":
            return "warn"
        case _:
            return "error"


def split_message(message: str) -> tuple[str, str | None]:
    lines = message.splitlines()
    for index, line in enumerate(lines):
        if line.strip():
            rest = "\n".join(lines[index + 1 :]).strip()
            return line.strip(), tail(rest) if rest else None
    return "(empty)", None


def text(value) -> str | None:
    if isinstance(value, list):
        return bytes(value).decode(errors="replace")
    return value


def systemctl(*args: str) -> str:
    return subprocess.run(["systemctl", *args], capture_output=True, text=True, check=True).stdout


def failed_units() -> set[str]:
    listed = systemctl("list-units", "--state=failed", "--plain", "--no-legend")
    return {line.split()[0] for line in listed.splitlines() if line.strip()}


def active_state(unit: str) -> str:
    return systemctl("show", unit, "--property=ActiveState", "--value").strip()


def load_failed(path: str) -> set[str]:
    try:
        with open(path) as file:
            return set(json.load(file))
    except FileNotFoundError:
        return set()


def save_failed(path: str, failed: set[str]) -> None:
    written = f"{path}.new"
    with open(written, "w") as file:
        json.dump(sorted(failed), file)
    os.replace(written, path)


def next_timer_run(unit: str) -> float | None:
    try:
        if unit.endswith(".timer"):
            timer = unit
        else:
            timers = systemctl("show", unit, "--property=TriggeredBy", "--value").split()
            timer = next((t for t in timers if t.endswith(".timer")), None)
        if timer is None:
            return None
        shown = systemctl("show", timer, "--property=NextElapseUSecRealtime", "--value", "--timestamp=unix")
    except subprocess.CalledProcessError:
        return None
    seconds = shown.strip().removeprefix("@")
    return float(seconds) if seconds.isdigit() else None


def tail(text: str) -> str:
    if len(text) <= MAX_BODY:
        return text
    trimmed = text[-MAX_BODY:]
    newline = trimmed.find("\n")
    return trimmed[newline + 1 :] if newline != -1 else trimmed


def read_unit_log(unit: str, invocation: str | None) -> str | None:
    queries = []
    if invocation:
        queries.append([f"_SYSTEMD_INVOCATION_ID={invocation}"])
    queries.append([f"--unit={unit}"])
    for selector in queries:
        ran = subprocess.run(
            ["journalctl", *selector, "--no-pager", f"--lines={LOG_LINES}", "--output=cat"],
            capture_output=True,
            text=True,
            check=False,
        )
        if ran.returncode == 0 and ran.stdout.strip():
            return tail(ran.stdout.strip())
    return None


def main() -> None:
    settings = {}
    if len(sys.argv) > 1:
        with open(sys.argv[1], "rb") as file:
            settings = tomllib.load(file)
    programs = {
        p["identifier"]: Program(p.get("key", []), p.get("timer"))
        for p in settings.get("program", [])
    }
    units = {u["name"]: u.get("key") for u in settings.get("unit", [])}
    state = os.path.join(os.environ["STATE_DIRECTORY"], "journal.json")
    journal = Journal(
        programs,
        load_failed(state),
        read_unit_log,
        lambda failed: save_failed(state, failed),
        units,
        settings.get("every_unit", True),
    )
    for report in journal.start(failed_units(), active_state):
        send(report)
    follow = subprocess.Popen(
        ["journalctl", "--follow", "--output=json", "--lines=0"], stdout=subprocess.PIPE, text=True
    )
    for line in follow.stdout:
        read = journal.read(json.loads(line))
        if read is None:
            continue
        report, unit = read
        if unit is not None:
            next_run = next_timer_run(unit)
            report.due = next_run + TIMER_MARGIN if next_run is not None else None
        send(report)
    sys.exit(f"journalctl stopped with {follow.wait()}")


if __name__ == "__main__":
    main()
