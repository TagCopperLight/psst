use psst_protocol::{Body, Form, Item, Level, Message, PrivateKey, Signed, generate_key};

fn key() -> (PrivateKey, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (generate_key(&dir.path().join("key")).unwrap(), dir)
}

#[test]
fn check_refuses_a_summary_on_two_lines() {
    assert!(Message::new(Level::Info, "one\ntwo").check().is_err());
}

#[test]
fn a_body_travels_as_base64() {
    let mut message = Message::new(Level::Info, "diff");
    message.body = Some(Body {
        media_type: "image/png".into(),
        data: vec![0, 159, 255],
    });
    let json = serde_json::to_string(&message).unwrap();
    assert!(json.contains(r#""data":"AJ//""#));
    assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), message);
}

#[test]
fn unknown_fields_are_refused() {
    let mut json = serde_json::to_value(Message::new(Level::Info, "hello")).unwrap();
    json["colour"] = "red".into();
    assert!(serde_json::from_value::<Message>(json).is_err());
}

#[test]
fn opens_what_it_signed() {
    let (key, _dir) = key();
    let message = Message::new(Level::Warn, "disk almost full");
    let signed = Signed::sign("laptop", &key, &message).unwrap();
    assert_eq!(signed.open(key.public_key()).unwrap(), message);
}

#[test]
fn refuses_a_changed_payload() {
    let (key, _dir) = key();
    let mut signed = Signed::sign("laptop", &key, &Message::new(Level::Info, "ok")).unwrap();
    signed.payload = signed.payload.replace("info", "error");
    assert_eq!(
        signed.open(key.public_key()).unwrap_err().to_string(),
        "bad signature"
    );
}

#[test]
fn refuses_another_key() {
    let ((key, _a), (other, _b)) = (key(), key());
    let signed = Signed::sign("laptop", &key, &Message::new(Level::Info, "ok")).unwrap();
    assert!(signed.open(other.public_key()).is_err());
}

#[test]
fn an_answer_takes_one_listed_choice_per_item() {
    let item = |label: &str| Item {
        label: label.into(),
        choices: vec!["yes".into(), "no".into()],
    };
    let form = Form {
        items: vec![item("apply"), item("reboot")],
        expires: None,
    };
    let answer = |choices: &[&str]| {
        form.check_answer(&choices.iter().map(|c| c.to_string()).collect::<Vec<_>>())
    };
    assert!(answer(&["yes", "no"]).is_ok());
    assert!(answer(&["yes"]).is_err());
    assert!(answer(&["yes", "maybe"]).is_err());
}
