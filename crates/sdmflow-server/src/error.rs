//! HTTP errors carry a stable code as well as a message for researchers.
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::fmt::Display;

pub type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug)]
pub struct Fault(pub StatusCode, pub String, pub String);

impl Fault {
    pub fn bad(code: &str, message: impl Display) -> Self {
        Self(
            StatusCode::BAD_REQUEST,
            code.to_owned(),
            message.to_string(),
        )
    }
    pub fn missing() -> Self {
        Self(
            StatusCode::NOT_FOUND,
            "SDMFLOW_NOT_FOUND".into(),
            "没有找到这项记录或文件".into(),
        )
    }
    pub fn conflict(msg: &str) -> Self {
        Self(StatusCode::CONFLICT, "SDMFLOW_CONFLICT".into(), msg.into())
    }
    pub fn internal(msg: impl Display) -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SDMFLOW_IO".into(),
            msg.to_string(),
        )
    }
    pub fn model(msg: impl Display) -> Self {
        let text = msg.to_string();
        let key = text
            .split([':', ' ', '\n'])
            .next()
            .filter(|k| k.starts_with("SDMFLOW_"))
            .unwrap_or("SDMFLOW_MODEL");
        Self(StatusCode::UNPROCESSABLE_ENTITY, key.into(), text)
    }
}
impl From<std::io::Error> for Fault {
    fn from(err: std::io::Error) -> Self {
        match err.kind() {
            std::io::ErrorKind::NotFound => Self::missing(),
            std::io::ErrorKind::AlreadyExists => Self::conflict("目标已存在，请选用新的名称"),
            _ => Self::internal(err),
        }
    }
}
impl From<serde_json::Error> for Fault {
    fn from(err: serde_json::Error) -> Self {
        Self::bad("SDMFLOW_JSON", err)
    }
}
impl From<csv::Error> for Fault {
    fn from(err: csv::Error) -> Self {
        Self::bad("SDMFLOW_CSV", err)
    }
}
impl From<Box<dyn std::error::Error>> for Fault {
    fn from(err: Box<dyn std::error::Error>) -> Self {
        Self::model(err)
    }
}
impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"code":self.1,"message":self.2}))).into_response()
    }
}
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let permit = crate::gate::current();
    tokio::task::spawn_blocking(move || {
        let _lease = permit;
        work()
    })
    .await
    .map_err(|_| Fault::internal("后台任务异常结束"))?
}
