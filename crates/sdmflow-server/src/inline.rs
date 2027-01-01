//! Small, authenticated computations. Refuse excess requests before parsing
//! their JSON. Do not spend a map or archive reader on an unfinished body.
use crate::{
    App,
    error::{Fault, Result, blocking},
};
use axum::{
    Json,
    extract::{FromRequest, Request},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use std::time::Duration;
use tokio::sync::OwnedSemaphorePermit;

pub(crate) struct Input<T>(T, OwnedSemaphorePermit);

impl<T: DeserializeOwned + Send> FromRequest<App> for Input<T> {
    type Rejection = Response;
    async fn from_request(request: Request, state: &App) -> std::result::Result<Self, Response> {
        let permit = state.compute.clone().try_acquire_owned().map_err(|_| {
            Fault(
                StatusCode::TOO_MANY_REQUESTS,
                "SDMFLOW_COMPUTE_BUSY".into(),
                "即时分析并发已满，请稍后再试".into(),
            )
            .into_response()
        })?;
        let body = tokio::time::timeout(
            Duration::from_secs(15),
            Json::<T>::from_request(request, state),
        )
        .await
        .map_err(|_| {
            Fault(
                StatusCode::REQUEST_TIMEOUT,
                "SDMFLOW_BODY_TIMEOUT".into(),
                "15 秒内未完成即时分析输入，请检查连接后重试".into(),
            )
            .into_response()
        })?;
        let Json(value) = body.map_err(IntoResponse::into_response)?;
        Ok(Self(value, permit))
    }
}
pub(crate) async fn statistics(
    Input(req, permit): Input<sdmflow_engine::biomod_stats::Request>,
) -> Result<Json<sdmflow_engine::biomod_stats::Report>> {
    blocking(move || {
        let _permit = permit;
        sdmflow_engine::biomod_stats::evaluate(&req)
            .map(Json)
            .map_err(Fault::model)
    })
    .await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LambdaText {
    text: String,
}

pub(crate) async fn lambdas(
    Input(doc, permit): Input<LambdaText>,
) -> Result<Json<sdmflow_engine::maxent::lambdas::Parsed>> {
    blocking(move || {
        let _permit = permit;
        sdmflow_engine::maxent::lambdas::parse(&doc.text)
            .map(Json)
            .map_err(Fault::model)
    })
    .await
}
