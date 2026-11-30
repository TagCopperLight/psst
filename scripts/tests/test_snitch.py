import unittest

from snitch import Report, command


class SnitchTest(unittest.TestCase):
    def test_a_report_becomes_a_snitch_send_command(self):
        report = Report("error", "units/backup.service", "backup failed", body="log", due=1060.5)
        self.assertEqual(
            command(report, 1000),
            ["snitch", "send", "--level", "error", "--key", "units/backup.service",
             "--due-in", "60s", "--body", "-", "--", "backup failed"],
        )

    def test_a_note_has_no_key(self):
        self.assertEqual(command(Report("info", None, "hi"), 0), ["snitch", "send", "--level", "info", "--", "hi"])
