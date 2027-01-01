//! Resolve the actual HTTP socket once, independently of Docker's host port.
use crate::{
    error::{Fault, Result},
    storage::{read_json, write_json},
};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};
const RECORD: &str = ".listener.json";
fn bad() -> Fault {
    Fault::bad("SDMFLOW_PORT", "监听端口须为 1 到 65535 的十进制整数")
}
pub(crate) fn number(raw: &str) -> Result<u16> {
    if raw.is_empty() || !raw.bytes().all(|v| v.is_ascii_digit()) {
        return Err(bad());
    }
    raw.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad)
}
pub(crate) fn option(name: &str) -> Result<Option<String>> {
    match env::var(name) {
        Ok(s) => Ok(Some(s)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(Fault::bad(
            "SDMFLOW_SETTING",
            format!("{name} 不是有效文本"),
        )),
    }
}
pub(crate) async fn bind(flag: Option<&str>) -> Result<tokio::net::TcpListener> {
    let address = option("SDMFLOW_BIND")?.unwrap_or_else(|| "0.0.0.0:8080".into());
    let (host, old) = address
        .rsplit_once(':')
        .filter(|(host, _)| !host.is_empty())
        .ok_or_else(|| {
            Fault::bad(
                "SDMFLOW_BIND",
                "SDMFLOW_BIND 格式应为地址和端口，如 0.0.0.0:8080 或 [::]:8080",
            )
        })?;
    let fallback = number(old)?;
    let from_env = option("SDMFLOW_PORT")?;
    let port = flag
        .or(from_env.as_deref())
        .map(number)
        .transpose()?
        .unwrap_or(fallback);
    let endpoint = format!("{host}:{port}");
    tokio::net::TcpListener::bind(&endpoint).await.map_err(|e| {
        Fault::bad(
            "SDMFLOW_BIND",
            format!("无法监听 {endpoint}，请检查端口占用与权限 ({e})"),
        )
    })
}
pub(crate) fn record(root: &Path, bound: SocketAddr) -> Result<()> {
    write_json(&root.join(RECORD), &bound)
}
pub(crate) fn probe(root: &Path) -> bool {
    let Ok(mut addr) = read_json::<SocketAddr>(&root.join(RECORD)) else {
        return false;
    };
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => addr.set_ip(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(ip) if ip.is_unspecified() => addr.set_ip(Ipv6Addr::LOCALHOST.into()),
        _ => {}
    }
    check(addr).unwrap_or(false)
}
fn check(addr: SocketAddr) -> std::io::Result<bool> {
    let wait = Duration::from_secs(2);
    let mut c = TcpStream::connect_timeout(&addr, wait)?;
    c.set_read_timeout(Some(wait))?;
    c.set_write_timeout(Some(wait))?;
    c.write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut line = String::new();
    BufReader::new(c).read_line(&mut line)?;
    Ok(line.starts_with("HTTP/1.1 200 "))
}
