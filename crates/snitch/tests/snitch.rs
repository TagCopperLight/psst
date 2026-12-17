use std::{
    os::unix::process::CommandExt, path::Path, process::Command as Blocking, time::Duration,
};

use psst_e2e::{TestServer, messages};
use psst_protocol::{Reply, Request};
use tokio::process::Command;

const FORM: &str = r#"{"items":[{"label":"apply","choices":["yes","no"]}]}"#;

fn user() -> String {
    let output = Blocking::new("id").arg("-un").output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().into()
}

struct Snitch(std::process::Child);

impl Drop for Snitch {
    fn drop(&mut self) {
        let group = format!("-{}", self.0.id());
        Blocking::new("kill")
            .args(["-KILL", "--", &group])
            .status()
            .unwrap();
        self.0.wait().unwrap();
    }
}

fn start(server: &TestServer, scripts: &str) -> Snitch {
    let dir = server.dir.path();
    let settings = dir.join("snitch.toml");
    let text = format!(
        "name = \"laptop\"\nkey = {:?}\nserver = {:?}\nserver_key = {:?}\nsocket = {:?}\nstate = {:?}\n{scripts}",
        dir.join("laptop.key"),
        server.url,
        server.server_key.to_openssh().unwrap(),
        dir.join("snitch.sock"),
        dir.join("snitch"),
    );
    std::fs::write(&settings, text).unwrap();
    let bin = Path::new(env!("CARGO_BIN_EXE_snitch")).parent().unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let child = Blocking::new(env!("CARGO_BIN_EXE_snitch"))
        .arg("serve")
        .arg(&settings)
        .env("PATH", path)
        .process_group(0)
        .spawn()
        .unwrap();
    Snitch(child)
}

fn script(name: &str, run: &str, answer: Option<&str>) -> String {
    let answer = answer
        .map(|a| format!("answer = {a:?}\n"))
        .unwrap_or_default();
    format!(
        "[[script]]\nname = {name:?}\nuser = {:?}\nrun = {run:?}\ntopics = [{name:?}]\n{answer}",
        user()
    )
}

async fn eventually<T>(mut check: impl AsyncFnMut() -> Option<T>) -> T {
    for _ in 0..100 {
        if let Some(found) = check().await {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("never happened");
}

#[tokio::test(flavor = "multi_thread")]
async fn scripts_report_and_ask_only_under_their_own_topics() {
    let server = psst_e2e::start().await;
    let out = server.dir.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let scripts = [
        script(
            "hello",
            &format!(
                "snitch send --key python/disk 'stray' || touch {}/refused; snitch send --key hello/greet 'hello from a script'; exec sleep 600",
                out.display()
            ),
            None,
        ),
        script(
            "python",
            &format!(
                "PYTHONPATH={} python3 -c \"from snitch import Report, send; send(Report('warn', 'python/disk', 'disk full', body='sda1'))\"; exec sleep 600",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts").display()
            ),
            None,
        ),
        script(
            "drift",
            &format!("echo '{FORM}' | snitch ask --form - --key drift/hosts --wait 'apply drift?' > {}/waited.json; exec sleep 600", out.display()),
            None,
        ),
        script(
            "reboot",
            &format!("echo '{FORM}' | snitch ask --form - --key reboot/now --expires-in 3d 'reboot?'; exec sleep 600"),
            Some(&format!("cat > {}/answered.json", out.display())),
        ),
    ]
    .concat();
    let _snitch = start(&server, &scripts);
    let mut view = server.view().await;

    let history = Request::History {
        source: Some("laptop".into()),
        key: Some("hello/greet".into()),
        level: None,
        text: None,
        before: None,
        limit: 5,
    };
    let hello = eventually(async || messages(&mut view, history.clone()).await.pop()).await;
    assert_eq!(hello.summary, "hello from a script");
    assert!(out.join("refused").exists());
    let history = Request::History {
        source: Some("laptop".into()),
        key: Some("python/disk".into()),
        level: None,
        text: None,
        before: None,
        limit: 5,
    };
    let disk = eventually(async || messages(&mut view, history.clone()).await.pop()).await;
    assert_eq!(
        (disk.level, disk.summary.as_str()),
        (psst_protocol::Level::Warn, "disk full")
    );
    assert_eq!(disk.body.unwrap().data, b"sda1");

    let questions = eventually(async || {
        let open = messages(&mut view, Request::Questions).await;
        (open.len() == 2).then_some(open)
    })
    .await;
    let mut keys: Vec<_> = questions.iter().map(|q| q.key.clone().unwrap()).collect();
    keys.sort();
    assert_eq!(keys, ["drift/hosts", "reboot/now"]);
    let reboot = questions
        .iter()
        .find(|q| q.key.as_deref() == Some("reboot/now"))
        .unwrap();
    let left = reboot.form.as_ref().unwrap().expires.unwrap() - jiff::Timestamp::now();
    assert!(
        left > jiff::SignedDuration::from_hours(71) && left < jiff::SignedDuration::from_hours(73)
    );
    for question in &questions {
        let answer = Request::Answer {
            source: "laptop".into(),
            question: question.id,
            choices: vec!["yes".into()],
        };
        assert_eq!(view.request(answer).await.unwrap(), Reply::Done);
    }
    for file in ["waited.json", "answered.json"] {
        let path = out.join(file);
        let outcome = eventually(async || {
            std::fs::read_to_string(&path)
                .ok()
                .filter(|t| !t.is_empty())
        })
        .await;
        assert!(
            outcome.contains(r#""choices":["yes"]"#),
            "{file}: {outcome}"
        );
    }
}

#[tokio::test]
async fn refuses_a_program_it_didnt_start() {
    let output = Command::new(env!("CARGO_BIN_EXE_snitch"))
        .args(["send", "sneaky"])
        .env("PSST_SNITCH", "guessed")
        .env("PSST_SNITCH_SOCKET", "/nonexistent")
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_script_reports_under_snitch_key_and_recovers() {
    let server = psst_e2e::start().await;
    let marker = server.dir.path().join("failed-once");
    let run = format!(
        "if [ ! -f {p:?} ]; then touch {p:?}; echo 'docker socket vanished' >&2; exit 1; fi; exit 0",
        p = marker
    );
    let scripts = script("broken", &run, None);
    let _snitch = start(&server, &scripts);
    let mut view = server.view().await;
    let history = Request::History {
        source: Some("laptop".into()),
        key: Some("snitch/broken".into()),
        level: None,
        text: None,
        before: None,
        limit: 5,
    };
    let warning = eventually(async || {
        messages(&mut view, history.clone())
            .await
            .into_iter()
            .find(|m| m.level == psst_protocol::Level::Warn)
    })
    .await;
    assert_eq!(warning.key.as_deref(), Some("snitch/broken"));
    assert_eq!(warning.summary, "The script stopped with an error (exit 1)");
    let body = warning.body.expect("failing script has a body");
    assert_eq!(body.media_type, "text/plain");
    assert_eq!(body.data, b"docker socket vanished");

    let recovered = eventually(async || {
        messages(&mut view, history.clone())
            .await
            .into_iter()
            .find(|m| m.level == psst_protocol::Level::Info)
    })
    .await;
    assert_eq!(recovered.summary, "The script runs again");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_script_keeps_state_in_its_own_folder() {
    let server = psst_e2e::start().await;
    let scripts = script(
        "keeper",
        "echo kept > \"$STATE_DIRECTORY/kept\"; exec sleep 600",
        None,
    );
    let _snitch = start(&server, &scripts);
    let kept = server.dir.path().join("snitch/scripts/keeper/kept");
    let text = eventually(async || std::fs::read_to_string(&kept).ok()).await;
    assert_eq!(text, "kept\n");
}
