use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use psst_protocol::check_health;

fn answering(answer: &'static str) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let read = stream.read(&mut request).unwrap();
        assert!(String::from_utf8_lossy(&request[..read]).starts_with("GET /health "));
        stream.write_all(answer.as_bytes()).unwrap();
    });
    address
}

#[test]
fn a_200_is_healthy() {
    check_health(answering("HTTP/1.1 200 OK\r\n\r\nok")).unwrap();
}

#[test]
fn any_other_status_fails_with_the_reason() {
    let error = check_health(answering(
        "HTTP/1.1 503 Service Unavailable\r\n\r\nthe database is locked",
    ))
    .unwrap_err()
    .to_string();
    assert!(error.contains("503"), "{error}");
    assert!(error.contains("the database is locked"), "{error}");
}
