//! Authenticated deployment information. No host administration API or shell execution.
use crate::{
    App,
    error::{Fault, Result},
    listen::{number, option},
};
use axum::{Extension, Json, extract::State};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::Ipv4Addr;

#[derive(Clone)]
pub(crate) struct Connection {
    listen: u16,
    deployment: Option<Deployment>,
}
#[derive(Clone)]
struct Deployment {
    instance: String,
    port: u16,
    loopback: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ports {
    host_port: u16,
    listen_port: u16,
}
fn invalid() -> Fault {
    Fault::bad(
        "SDMFLOW_DEPLOYMENT",
        "部署元数据不完整或无效，请检查容器名和映射地址、端口",
    )
}
impl Connection {
    pub(crate) fn load(listen: u16) -> Result<Self> {
        let config = (
            option("SDMFLOW_INSTANCE")?,
            option("SDMFLOW_HOST_PORT")?,
            option("SDMFLOW_HOST_BIND")?,
        );
        let deployment = match config {
            (None, None, None) => None,
            (Some(instance), Some(port), Some(ip)) => {
                if instance.len() > 128
                    || !instance
                        .as_bytes()
                        .first()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    || !instance
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
                {
                    return Err(invalid());
                }
                let host = ip.parse::<Ipv4Addr>().map_err(|_| invalid())?;
                Some(Deployment {
                    instance,
                    port: number(&port)?,
                    loopback: host.is_loopback(),
                })
            }
            _ => return Err(invalid()),
        };
        Ok(Self { listen, deployment })
    }
    fn describe(&self, active: usize) -> Value {
        let d = self.deployment.as_ref();
        json!({"managed":d.is_some(),"instance":d.map(|m|&m.instance),
          "host_port":d.map(|m|m.port),"listen_port":self.listen,
          "loopback_only":d.map(|m|m.loopback),"active_jobs":active})
    }
}

pub(crate) async fn info(State(s): State<App>, Extension(c): Extension<Connection>) -> Json<Value> {
    Json(c.describe(s.queue.active_jobs()))
}

pub(crate) async fn plan(
    State(s): State<App>,
    Extension(c): Extension<Connection>,
    Json(p): Json<Ports>,
) -> Result<Json<Value>> {
    if p.host_port == 0 || p.listen_port == 0 {
        return Err(Fault::bad("SDMFLOW_PORT", "端口必须为 1 至 65535 的整数"));
    }
    let d = c
        .deployment
        .as_ref()
        .ok_or_else(|| Fault::conflict("当前实例没有部署元数据，请按实际启动方式配置端口"))?;
    let active = s.queue.active_jobs();
    if active != 0 {
        return Err(Fault::conflict("仍有排队或运行中的任务，结束后再调整端口"));
    }
    if d.port == p.host_port && c.listen == p.listen_port {
        return Err(Fault::conflict("端口没有变化"));
    }
    let mut result = c.describe(active);
    result["new_host_port"] = json!(p.host_port);
    result["new_listen_port"] = json!(p.listen_port);
    result["changed"] = json!(true);
    result["command"] = json!(format!(
        "./deploy.sh --name {} --change-port {} --listen-port {}",
        d.instance, p.host_port, p.listen_port
    ));
    Ok(Json(result))
}
