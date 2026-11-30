import subprocess
import time
from dataclasses import dataclass


@dataclass
class Report:
    level: str
    key: str | None
    summary: str
    body: str | None = None
    due: float | None = None


def command(report: Report, now: float) -> list[str]:
    args = ["snitch", "send", "--level", report.level]
    if report.key is not None:
        args += ["--key", report.key]
    if report.due is not None:
        args += ["--due-in", f"{max(0, int(report.due - now))}s"]
    if report.body is not None:
        args += ["--body", "-"]
    return args + ["--", report.summary]


def send(report: Report) -> None:
    subprocess.run(command(report, time.time()), input=report.body, text=True, check=True)
