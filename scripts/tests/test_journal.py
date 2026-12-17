import unittest

from journal import UNIT_FAILED, UNIT_STARTED, UNIT_SUCCEEDED, Journal, Program, level


def journal() -> Journal:
    return Journal({"restic": Program(["REPO"], "restic.timer")}, set())


class JournalTest(unittest.TestCase):
    def test_a_failed_unit_stays_an_error_until_it_succeeds(self):
        seen = []
        reader = Journal({"restic": ["REPO"]}, set(), lambda unit, inv: (seen.append((unit, inv)), "boom")[1])
        failed = {
            "UNIT": "backup.service",
            "MESSAGE_ID": UNIT_FAILED,
            "UNIT_RESULT": "exit-code",
            "INVOCATION_ID": "abc123",
        }
        report, unit = reader.read(failed)
        self.assertEqual((report.level, report.key, report.body, unit), ("error", "units/backup", "boom", "backup.service"))
        self.assertEqual(report.summary, "Failed: exited with an error")
        self.assertEqual(seen, [("backup.service", "abc123")])
        self.assertIsNone(reader.read({"UNIT": "other.service", "MESSAGE_ID": UNIT_SUCCEEDED}))
        back = {"UNIT": "backup.service", "MESSAGE_ID": UNIT_STARTED, "JOB_RESULT": "done"}
        recovered, timer = reader.read(back)
        self.assertEqual((recovered.level, recovered.summary, timer), ("info", "Recovered", None))
        self.assertIsNone(reader.read(back))

    def test_it_remembers_the_units_it_reported_failed(self):
        saved = []
        reader = Journal({}, set(), save=lambda failed: saved.append(set(failed)))
        reader.read({"UNIT": "backup.service", "MESSAGE_ID": UNIT_FAILED})
        reader.read({"UNIT": "backup.service", "MESSAGE_ID": UNIT_SUCCEEDED})
        self.assertEqual(saved, [{"backup.service"}, set()])

    def test_at_start_it_reports_failed_units_and_recoveries_it_missed(self):
        saved = []
        reader = Journal({}, {"gone.service", "busy.service", "still.service"}, save=saved.append)
        states = {"gone.service": "inactive", "busy.service": "activating"}
        reports = reader.start({"still.service", "new.service"}, states.get)
        self.assertEqual(
            [(r.level, r.key) for r in reports],
            [("error", "units/new"), ("error", "units/still"), ("info", "units/gone")],
        )
        self.assertEqual(saved, [{"busy.service", "still.service", "new.service"}])
        recovered, _ = reader.read({"UNIT": "busy.service", "MESSAGE_ID": UNIT_SUCCEEDED})
        self.assertEqual((recovered.level, recovered.key), ("info", "units/busy"))

    def test_listed_units_move_to_their_key_or_go_unreported(self):
        units = {"apply.service": "deploys", "backup.service": None}
        reader = Journal({}, set(), units=units)
        report, _ = reader.read({"UNIT": "apply.service", "MESSAGE_ID": UNIT_FAILED})
        self.assertEqual(report.key, "deploys")
        self.assertIsNone(reader.read({"UNIT": "backup.service", "MESSAGE_ID": UNIT_FAILED}))
        reports = reader.start({"apply.service", "backup.service"}, {}.get)
        self.assertEqual([r.key for r in reports], ["deploys"])

    def test_without_every_unit_only_listed_units_report(self):
        reader = Journal({}, set(), units={"probe.service": "runs"}, every_unit=False)
        self.assertIsNone(reader.read({"UNIT": "other.service", "MESSAGE_ID": UNIT_FAILED}))
        report, _ = reader.read({"UNIT": "probe.service", "MESSAGE_ID": UNIT_FAILED})
        self.assertEqual(report.key, "runs")

    def test_named_programs_report_with_their_key_fields(self):
        entry = {"SYSLOG_IDENTIFIER": "restic", "PRIORITY": "4", "REPO": "nas", "MESSAGE": "slow\n\nmore\nlines"}
        report, unit = journal().read(entry)
        self.assertEqual((report.level, report.summary, report.key), ("warn", "slow", "nas"))
        self.assertEqual((report.body, unit), ("more\nlines", "restic.timer"))
        self.assertIsNone(journal().read({"SYSLOG_IDENTIFIER": "sshd", "MESSAGE": "hi"}))

    def test_a_message_in_bytes_is_decoded(self):
        entry = {"SYSLOG_IDENTIFIER": "restic", "REPO": "nas", "MESSAGE": list(b"done")}
        self.assertEqual(journal().read(entry)[0].summary, "done")

    def test_journal_priorities_become_levels(self):
        levels = [level(p) for p in ["7", "6", "5", "4", "3", "0", None]]
        self.assertEqual(levels, ["debug", "info", "info", "warn", "error", "error", "info"])
