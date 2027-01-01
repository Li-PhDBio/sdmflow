mod common;
use common::*;
use serde_json::json;
use std::{net::TcpListener, process::Stdio};
#[test]
fn operator_selects_the_actual_listener_and_health_follows_it() {
    let root = tempfile::tempdir().unwrap();
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = available();
    let mut cmd = server(root.path());
    cmd.env("SDMFLOW_BIND", occupied.local_addr().unwrap().to_string())
        .env(
            "SDMFLOW_PORT",
            occupied.local_addr().unwrap().port().to_string(),
        )
        .args(["--port", &port.port().to_string()]);
    let s = Instance::start(cmd, port, root.path());
    assert_eq!(s.request("GET", "/api/health", None, false).0, 200);
    assert!(
        server(root.path())
            .arg("health")
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn read_and_preview_are_authorized_and_never_rebind_a_live_service() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let plan = "/api/connection/plan";
    let body = json!({"host_port":19090,"listen_port":8123});
    assert_eq!(app.request("GET", "/api/connection", None, false).0, 401);
    assert_eq!(app.request("POST", plan, Some(body.clone()), false).0, 401);
    let (status, before) = app.request("GET", "/api/connection", None, true);
    assert_eq!(status, 200);
    assert_eq!(
        before,
        json!({"managed":true,"instance":"research-1","loopback_only":true,
        "host_port":18080,"listen_port":addr.port(),"active_jobs":0})
    );
    let (status, reply) = app.request("POST", plan, Some(body), true);
    assert_eq!(status, 200);
    assert_eq!(
        reply["command"],
        "./deploy.sh --name research-1 --change-port 19090 --listen-port 8123"
    );
    assert_eq!(reply["changed"], true);
    assert_eq!(app.request("GET", "/api/connection", None, true).1, before);
    assert_eq!(
        app.request(
            "POST",
            plan,
            Some(json!({"host_port":18080,"listen_port":addr.port()})),
            true
        )
        .0,
        409
    );
    for request in [
        json!({"host_port":0,"listen_port":8071}),
        json!({"host_port":1,"listen_port":65536}),
        json!({"host_port":1.3,"listen_port":2}),
        json!({"host_port":"81","listen_port":2}),
        json!({"host_port":1,"listen_port":2,"bind":"0.0.0.0"}),
    ] {
        assert!((400..500).contains(&app.request("POST", plan, Some(request), true).0));
    }
}
#[test]
fn manual_legacy_bind_reports_no_imaginary_host_mapping() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let mut cmd = server(tmp.path());
    cmd.env("SDMFLOW_BIND", addr.to_string());
    let app = Instance::start(cmd, addr, tmp.path());
    let (status, about) = app.request("GET", "/api/connection", None, true);
    assert_eq!(status, 200);
    assert_eq!(about["listen_port"], addr.port());
    assert_eq!(about["managed"], false);
    assert!(about["host_port"].is_null() && about["instance"].is_null());
    assert_eq!(
        app.request(
            "POST",
            "/api/connection/plan",
            Some(json!({"host_port":55,"listen_port":9001})),
            true
        )
        .0,
        409
    );
}
#[test]
fn rejected_configuration_never_creates_the_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("invalid");
    for val in ["0", "-1", "65536", "1e3", "1.5", "+80", "", " 80"] {
        let status = server(&target)
            .env("SDMFLOW_PORT", val)
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success() && !target.exists());
    }
    for name in ["-wrong", "a b", "a;b", "a\n", "x$(date)"] {
        let status = managed(&target, available())
            .env("SDMFLOW_INSTANCE", name)
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(!status.success() && !target.exists())
    }
}

#[test]
fn an_operator_can_drain_and_resume_without_losing_or_disclosing_the_token() {
    let dir = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(dir.path(), addr), addr, dir.path());
    assert!(
        server(dir.path())
            .arg("port-pause")
            .status()
            .unwrap()
            .success()
    );
    let (status, res) = app.request("POST", "/api/example", Some(json!({})), true);
    assert_eq!(status, 409);
    assert_eq!(res["code"], "SDMFLOW_PORT_PAUSED");
    assert_eq!(app.request("GET", "/api/health", None, false).0, 200);
    assert!(
        !server(dir.path())
            .arg("port-pause")
            .status()
            .unwrap()
            .success()
    );
    assert!(
        server(dir.path())
            .arg("port-resume")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        app.request("POST", "/api/example", Some(json!({})), true).0,
        200
    );
    assert_eq!(app.request("GET", "/api/connection", None, true).0, 200);
}

#[test]
fn restarted_service_rejects_writes_until_port_migration_is_committed() {
    let dir = tempfile::tempdir().unwrap();
    let addr = available();
    let first = Instance::start(managed(dir.path(), addr), addr, dir.path());
    assert!(
        server(dir.path())
            .arg("port-pause")
            .status()
            .unwrap()
            .success()
    );
    drop(first);
    let other = available();
    let next = Instance::start(managed(dir.path(), other), other, dir.path());
    assert_eq!(next.request("GET", "/api/health", None, false).0, 200);
    assert_eq!(
        next.request("POST", "/api/example", Some(json!({})), true)
            .0,
        409
    );
    assert!(
        server(dir.path())
            .arg("port-resume")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        next.request("POST", "/api/example", Some(json!({})), true)
            .0,
        200
    );
}

#[test]
fn a_stalled_migration_remains_read_only_even_when_its_timestamp_is_old() {
    let dir = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(dir.path(), addr), addr, dir.path());
    assert!(
        server(dir.path())
            .arg("port-pause")
            .status()
            .unwrap()
            .success()
    );
    // Simulate a deployment controller stalled past the previous 180 s window.
    std::fs::write(dir.path().join(".port-lease"), 1_u64.to_le_bytes()).unwrap();
    assert_eq!(
        app.request("POST", "/api/example", Some(json!({})), true).0,
        409
    );
    assert!(
        server(dir.path())
            .arg("port-resume")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(
        app.request("POST", "/api/example", Some(json!({})), true).0,
        200
    );
}
