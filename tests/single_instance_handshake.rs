#![cfg(target_os = "windows")]

use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
fn single_instance_handshake() {
    let server = match gmtext::single_instance::acquire_or_forward(&[]) {
        gmtext::single_instance::InstanceRole::Primary(server) => server,
        gmtext::single_instance::InstanceRole::ForwardedToPrimary => {
            eprintln!("existing instance, skipping");
            return;
        }
    };
    let path = PathBuf::from(r"C:\资料 目录\double click.txt");
    let second = gmtext::single_instance::acquire_or_forward(std::slice::from_ref(&path));
    assert!(matches!(
        second,
        gmtext::single_instance::InstanceRole::ForwardedToPrimary
    ));
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(request) = server.drain_requests().into_iter().next() {
            assert_eq!(request.paths, vec![path]);
            assert!(request.focus);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for forwarded request"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(server);
    let reacquired = gmtext::single_instance::acquire_or_forward(&[]);
    assert!(matches!(
        reacquired,
        gmtext::single_instance::InstanceRole::Primary(_)
    ));
}
