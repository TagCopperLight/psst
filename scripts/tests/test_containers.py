import unittest

from containers import LOOP_WINDOW, Containers


def event(action: str) -> dict:
    return {"Action": action, "Actor": {"Attributes": {"name": "web"}}}


class ContainersTest(unittest.TestCase):
    def test_three_quick_deaths_are_a_restart_loop_until_it_stays_up(self):
        containers = Containers()
        self.assertIsNone(containers.read(event("die"), 0))
        self.assertIsNone(containers.read(event("die"), 10))
        looping = containers.read(event("die"), 20)
        self.assertEqual((looping.level, looping.key), ("error", "web"))
        containers.read(event("start"), 30)
        self.assertEqual(containers.next_settled(), 30 + LOOP_WINDOW)
        self.assertEqual(containers.settle(30 + LOOP_WINDOW)[0].level, "info")
        self.assertIsNone(containers.next_settled())

    def test_deaths_spread_out_are_no_loop(self):
        containers = Containers()
        for minute in range(4):
            self.assertIsNone(containers.read(event("die"), minute * LOOP_WINDOW))

    def test_health_turns_a_container_red_and_back(self):
        containers = Containers(lambda name: f"logs for {name}")
        self.assertIsNone(containers.read(event("health_status: healthy"), 0))
        bad = containers.read(event("health_status: unhealthy"), 0)
        self.assertEqual((bad.level, bad.body), ("error", "logs for web"))
        ok = containers.read(event("health_status: healthy"), 0)
        self.assertEqual((ok.level, ok.body), ("info", None))
