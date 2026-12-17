import unittest

from containers import LOOP_WINDOW, PROJECT, SERVICE, Containers, topic


def event(action: str) -> dict:
    return {"Action": action, "Actor": {"Attributes": {"name": "web"}}}


def inspected(name: str, labels: dict | None, health: str | None) -> dict:
    state = {"Status": "running"} | ({"Health": {"Status": health}} if health else {})
    return {"Name": f"/{name}", "Config": {"Labels": labels}, "State": state}


class ContainersTest(unittest.TestCase):
    def test_three_quick_deaths_are_a_restart_loop_until_it_stays_up(self):
        containers = Containers()
        self.assertIsNone(containers.read(event("die"), 0))
        self.assertIsNone(containers.read(event("die"), 10))
        looping = containers.read(event("die"), 20)
        self.assertEqual((looping.level, looping.key, looping.summary), ("error", "containers/web", "Restarting in a loop"))
        containers.read(event("start"), 30)
        self.assertEqual(containers.next_settled(), 30 + LOOP_WINDOW)
        settled = containers.settle(30 + LOOP_WINDOW)[0]
        self.assertEqual((settled.level, settled.summary), ("info", "Running again"))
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
        self.assertEqual((ok.level, ok.summary, ok.body), ("info", "Healthy again", None))

    def test_compose_containers_take_their_project_and_service_as_key(self):
        labelled = {"Action": "oom", "Actor": {"Attributes": {"name": "app-db-1", PROJECT: "app", SERVICE: "db"}}}
        self.assertEqual(Containers().read(labelled, 0).key, "containers/app-db")

    def test_keys_never_repeat_a_word_the_project_and_service_share(self):
        cases = {
            ("immich", "immich-server"): "containers/immich-server",
            ("caddy", "caddy"): "containers/caddy",
            ("hop-web", "web"): "containers/hop-web",
            ("gateway", "caddy"): "containers/gateway-caddy",
        }
        for (project, service), key in cases.items():
            self.assertEqual(topic("c-1", {PROJECT: project, SERVICE: service}), key)

    def test_at_start_every_running_container_reports_its_state(self):
        containers = Containers(lambda name: f"logs for {name}")
        reports = containers.start(
            [
                inspected("app-db-1", {PROJECT: "app", SERVICE: "db"}, "healthy"),
                inspected("app-web-1", {PROJECT: "app", SERVICE: "web"}, "unhealthy"),
                inspected("plain", None, None),
            ]
        )
        self.assertEqual(
            [(r.level, r.key, r.summary, r.body) for r in reports],
            [
                ("info", "containers/app-db", "Healthy", None),
                ("error", "containers/app-web", "Unhealthy", "logs for app-web-1"),
                ("info", "containers/plain", "Running", None),
            ],
        )
        back = {"Action": "health_status: healthy", "Actor": {"Attributes": {"name": "app-web-1"}}}
        self.assertEqual(containers.read(back, 0).summary, "Healthy again")

    def test_a_restart_reports_only_containers_whose_state_changed(self):
        saved = []
        first = Containers(save=lambda reported: saved.append(dict(reported)))
        first.start([inspected("app-db-1", {PROJECT: "app", SERVICE: "db"}, "healthy"), inspected("plain", None, None)])
        again = Containers(lambda name: "logs", dict(saved[-1]))
        reports = again.start(
            [
                inspected("app-db-1", {PROJECT: "app", SERVICE: "db"}, "unhealthy"),
                inspected("plain", None, None),
                inspected("new", None, None),
            ]
        )
        self.assertEqual([(r.key, r.summary) for r in reports], [("containers/app-db", "Unhealthy"), ("containers/new", "Running")])
