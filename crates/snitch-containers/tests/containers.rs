use std::{collections::HashMap, time::Duration};

use psst_protocol::Level;
use snitch_containers::{Actor, Containers, Event, LOOP_WINDOW};
use tokio::time::Instant;

fn event(action: &str) -> Event {
    let attributes = HashMap::from([("name".to_string(), "web".to_string())]);
    Event {
        action: action.into(),
        actor: Actor { attributes },
    }
}

#[test]
fn three_quick_deaths_are_a_restart_loop_until_it_stays_up() {
    let mut containers = Containers::default();
    let start = Instant::now();
    assert!(containers.read(&event("die"), start).is_none());
    assert!(
        containers
            .read(&event("die"), start + Duration::from_secs(10))
            .is_none()
    );
    let looping = containers
        .read(&event("die"), start + Duration::from_secs(20))
        .unwrap();
    assert_eq!(
        (looping.level, looping.key.as_deref()),
        (Level::Error, Some("web"))
    );

    let up = start + Duration::from_secs(30);
    containers.read(&event("start"), up);
    assert_eq!(containers.next_settled(), Some(up + LOOP_WINDOW));
    let settled = containers.settle(up + LOOP_WINDOW);
    assert_eq!(settled[0].level, Level::Info);
    assert_eq!(containers.next_settled(), None);
}

#[test]
fn health_turns_a_container_red_and_back() {
    let mut containers = Containers::default();
    let now = Instant::now();
    assert!(
        containers
            .read(&event("health_status: healthy"), now)
            .is_none()
    );
    let unhealthy = containers
        .read(&event("health_status: unhealthy"), now)
        .unwrap();
    assert_eq!(unhealthy.level, Level::Error);
    let healthy = containers
        .read(&event("health_status: healthy"), now)
        .unwrap();
    assert_eq!(healthy.level, Level::Info);
}
