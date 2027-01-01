//! CLI integration tests use only ephemeral loopback listeners and disposable workspaces.
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};
pub fn server(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sdmflow-server"));
    for key in [
        "SDMFLOW_PORT",
        "SDMFLOW_INSTANCE",
        "SDMFLOW_HOST_PORT",
        "SDMFLOW_HOST_BIND",
        "SDMFLOW_DATA",
        "SDMFLOW_BIND",
    ] {
        command.env_remove(key);
    }
    command.env("SDMFLOW_WORK", root);
    command
}
pub fn available() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
pub struct Instance {
    proc: Child,
    addr: SocketAddr,
    pub token: String,
}
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
}
impl Instance {
    pub fn start(mut command: Command, addr: SocketAddr, path: &Path) -> Self {
        let mut s = Self {
            proc: command.stdout(Stdio::null()).spawn().unwrap(),
            addr,
            token: String::new(),
        };
        for _ in 0..150 {
            if let Some(state) = s.proc.try_wait().unwrap() {
                panic!("server terminated during startup: {state}")
            }
            if let Ok(key) = std::fs::read_to_string(path.join("access-token")) {
                s.token = key.trim().to_owned();
                if TcpStream::connect_timeout(&addr, Duration::from_millis(50)).is_ok() {
                    return s;
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("expected custom port {addr}");
    }
    pub fn request(
        &self,
        method: &str,
        uri: &str,
        data: Option<Value>,
        auth: bool,
    ) -> (u16, Value) {
        let mut c = TcpStream::connect(self.addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let body = data.map(|v| v.to_string()).unwrap_or_default();
        let header = if auth {
            format!("Authorization: Bearer {}\r\n", self.token)
        } else {
            String::new()
        };
        write!(c,"{method} {uri} HTTP/1.0\r\nHost: localhost\r\n{header}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
        let mut response = String::new();
        c.read_to_string(&mut response).unwrap();
        assert!(!response.contains(&self.token));
        let (head, payload) = response.split_once("\r\n\r\n").unwrap();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(payload).unwrap_or(Value::Null))
    }
}
pub fn managed(root: &Path, addr: SocketAddr) -> Command {
    let mut cmd = server(root);
    cmd.env("SDMFLOW_BIND", "127.0.0.1:8080")
        .env("SDMFLOW_PORT", addr.port().to_string())
        .env("SDMFLOW_HOST_PORT", "18080")
        .env("SDMFLOW_HOST_BIND", "127.0.0.1")
        .env("SDMFLOW_INSTANCE", "research-1");
    cmd
}
