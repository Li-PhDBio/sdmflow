//! Offline browser front end for the same modelling engine as the desktop application.
mod candidates;
mod connection;
mod downloads;
mod error;
mod gate;
mod geography;
mod inline;
mod inputs;
mod jobs;
mod listen;
mod maps;
mod models;
mod results;
mod storage;
mod workflow;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use error::{Fault, Result, blocking};
use jobs::{Queue, Record, Run};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Arc};
use storage::{Store, read_json};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

const VERSION: &str = env!("CARGO_PKG_VERSION");
type Asset = (&'static str, &'static str, &'static [u8]);
static ASSETS: &[Asset] = include!(concat!(env!("OUT_DIR"), "/assets.rs"));

#[derive(Clone)]
struct App {
    store: Store,
    queue: Queue,
    token: [u8; 32],
    limit: u64,
    uploads: Arc<Semaphore>,
    readers: Arc<Semaphore>,
    compute: Arc<Semaphore>,
    views: maps::Views,
}
async fn authorize(State(s): State<App>, req: Request, next: Next) -> Response {
    let value = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default();
    let hash: [u8; 32] = Sha256::digest(value.as_bytes()).into();
    if !bool::from(hash.ct_eq(&s.token)) {
        return Fault(
            StatusCode::UNAUTHORIZED,
            "SDMFLOW_AUTH".into(),
            "访问密钥无效，请重新登录".into(),
        )
        .into_response();
    }
    if matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) {
        return next.run(req).await;
    }
    match gate::admit(&s.store.root) {
        Ok(permit) => gate::protect(permit, next.run(req)).await,
        Err(e) => e.into_response(),
    }
}
async fn headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("content-security-policy",HeaderValue::from_static(
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"));
    res
}
fn static_file(name: &str) -> Response {
    match ASSETS.iter().find(|(n, _, _)| *n == name) {
        Some((_, mime, bytes)) => ([(header::CONTENT_TYPE, *mime)], *bytes).into_response(),
        None => Fault::missing().into_response(),
    }
}
// Apply this only to newly created browser projects. Old JSON omitted the original defaults.
fn apply_new_project_defaults(p: &mut sdmflow_desktop::project::Project) {
    p.parameters.maxnet_iterations = 5000;
    p.parameters.maxnet_restart = true;
}

async fn bootstrap(State(s): State<App>) -> Json<Value> {
    use sdmflow_desktop::project::{PROJECTION_METRICS, Project};
    let mut defaults = Project::default();
    apply_new_project_defaults(&mut defaults);
    let mut binary = vec![
        "GLM", "SRE", "CTA", "GAM", "RF", "RFd", "GBM", "XGBOOST", "MARS", "FDA", "ANN", "DNN",
        "MAXNET",
    ];
    if sdmflow_desktop::maxent_runner::installed() {
        binary.push("MAXENT");
    }
    let numeric = ["CTA", "DNN", "GAM", "GBM", "GLM", "MARS", "RF", "XGBOOST"];
    let cat = ["CTA", "DNN", "FDA", "MARS", "RF", "XGBOOST"];
    let mut ord = cat.to_vec();
    ord.extend(["GLM", "GAM"]);
    let models = json!({"presence":binary,"binary":binary,"count":numeric,"relative":numeric,
        "abundance":numeric,"multiclass":cat,"ordinal":ord});
    Json(
        json!({"version":VERSION,"defaults":defaults,"models":models,
        "metrics":PROJECTION_METRICS,"upload_limit":s.limit,"data_configured":s.store.data.is_some()}),
    )
}
async fn submit(State(s): State<App>, Json(body): Json<jobs::Request>) -> Result<Json<Run>> {
    blocking(move || Ok(Json(s.queue.submit(body)?))).await
}
async fn config(State(s): State<App>, Path(id): Path<String>) -> Result<Json<Value>> {
    let path = s.store.job(&id)?;
    blocking(move || {
        let r: Record = read_json(&path)?;
        Ok(Json(
            json!({"name":r.run.name,"kind":r.run.kind,"project":r.project,"source":r.run.source}),
        ))
    })
    .await
}
fn router(s: App) -> Router {
    let api = Router::new()
        .route("/bootstrap", get(bootstrap))
        .route("/connection", get(connection::info))
        .route("/connection/plan", post(connection::plan))
        .route("/files", get(inputs::files))
        .route("/upload", put(inputs::upload))
        .route("/preview", get(inputs::preview))
        .route("/raster", get(inputs::raster))
        .route("/example", post(inputs::sample))
        .route("/enmeval/lambdas", post(inline::lambdas))
        .route("/biomod/statistics", post(inline::statistics))
        .route("/runs/{id}/models", get(models::list))
        .route("/spatial-range", post(geography::range))
        .route("/areas", post(geography::area))
        .route("/landscape", post(geography::landscape))
        .route("/derived/file", get(geography::download))
        .route("/projects", get(inputs::projects).post(inputs::save))
        .route("/projects/{id}", get(inputs::project))
        .route(
            "/runs",
            get(async |State(s): State<App>| Json(s.queue.list())).post(submit),
        )
        .route(
            "/runs/{id}",
            get(async |State(s): State<App>, Path(id): Path<String>| s.queue.get(&id).map(Json)),
        )
        .route(
            "/runs/{id}/cancel",
            post(async |State(s): State<App>, Path(id): Path<String>| {
                s.queue.cancel(&id).map(Json)
            }),
        )
        .route("/runs/{id}/config", get(config))
        .route("/runs/{id}/summary", get(results::summary))
        .route("/runs/{id}/stages", get(workflow::list))
        .route("/runs/{id}/stages/{stage}", get(workflow::stage))
        .route("/runs/{id}/candidates", get(candidates::list))
        .route("/derived/archive", get(workflow::area))
        .route("/runs/{id}/table", get(downloads::table))
        .route("/runs/{id}/file", get(downloads::download))
        .route("/runs/{id}/archive", get(downloads::archive))
        .route("/runs/{id}/portable", get(downloads::portable))
        .route("/runs/{id}/map", get(maps::map))
        .route("/runs/{id}/regions", get(maps::regions))
        .layer(DefaultBodyLimit::max(2 << 20))
        .layer(middleware::from_fn_with_state(s.clone(), authorize));
    Router::new()
        .route("/", get(async || static_file("index.html")))
        .route(
            "/{name}",
            get(async |Path(name): Path<String>| static_file(&name)),
        )
        .route(
            "/api/health",
            get(async || Json(json!({"version":VERSION,"status":"ok"}))),
        )
        .nest("/api", api)
        .layer(middleware::from_fn(headers))
        .with_state(s)
}

fn workspace() -> PathBuf {
    std::env::var_os("SDMFLOW_WORK")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/storage/workspace".into())
}

fn settings() -> Result<App> {
    let folder = workspace();
    let data = std::env::var_os("SDMFLOW_DATA")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let store = Store::new(folder, data)?;
    let token = Sha256::digest(store.token()?.as_bytes()).into();
    let limit = std::env::var("SDMFLOW_UPLOAD_MIB")
        .unwrap_or_else(|_| "2048".into())
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=65536).contains(n))
        .ok_or_else(|| Fault::bad("SDMFLOW_LIMIT", "上传上限应为 1 至 65536 MiB"))?
        << 20;
    let queue = Queue::open(store.clone())?;
    Ok(App {
        store,
        queue,
        token,
        limit,
        uploads: Arc::new(Semaphore::new(4)),
        readers: Arc::new(Semaphore::new(3)),
        compute: Arc::new(Semaphore::new(3)),
        views: Default::default(),
    })
}

const USAGE: &str =
    "用法：sdmflow-server [--port 端口 | health | token | port-pause | port-resume | --version]";
async fn start(port: Option<&str>) -> Result<()> {
    let listener = listen::bind(port).await?;
    let address = listener.local_addr()?;
    let info = connection::Connection::load(address.port())?;
    let app = settings()?;
    // A replacement must remain read-only until the operator commits the
    // healthy port mapping. After an interruption, only port-resume can clear it.
    listen::record(&app.store.root, address)?;
    println!("Sdmflow {VERSION} listening on {address}. Access token is stored in the workspace.");
    axum::serve(listener, router(app).layer(axum::Extension(info))).await?;
    Ok(())
}
#[tokio::main(flavor = "multi_thread", worker_threads = 3)]
async fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let port = match args.as_slice() {
        [] => None,
        [op, p] if op == "--port" => Some(p.as_str()),
        [arg] if arg.starts_with("--port=") => arg.strip_prefix("--port="),
        [op] if op == "port-pause" || op == "port-resume" => {
            let action = if op == "port-pause" {
                gate::pause
            } else {
                gate::resume
            };
            if let Err(e) = action(&workspace()) {
                eprintln!("{} {}", e.1, e.2);
                std::process::exit(1)
            }
            return;
        }
        [op] if op == "token" => {
            let Ok(token) = std::fs::read_to_string(workspace().join("access-token")) else {
                eprintln!("密钥尚未生成");
                std::process::exit(1)
            };
            println!("{}", token.trim());
            return;
        }
        [op] if op == "health" => std::process::exit(i32::from(!listen::probe(&workspace()))),
        [op] if op == "--version" => {
            println!("Sdmflow {VERSION}");
            return;
        }
        [op] if op == "--help" => {
            println!("{USAGE}");
            return;
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    if let Err(e) = start(port).await {
        eprintln!("{} {}", e.1, e.2);
        std::process::exit(1)
    }
}
#[cfg(test)]
mod project_defaults_027 {
    use super::*;
    use sdmflow_desktop::project::Project;

    #[test]
    fn new_projects_opt_into_longer_maxnet_fits_without_reinterpreting_old_runs() {
        let mut fresh = Project::default();
        apply_new_project_defaults(&mut fresh);
        let json = serde_json::to_value(&fresh).unwrap();
        assert_eq!(json["parameters"]["maxnet_iterations"], 5000);
        assert_eq!(json["parameters"]["maxnet_restart"], true);
        for (partial, limit, restart) in [
            (json!({}), 600, false),
            (json!({"maxnet_iterations":8000}), 8000, false),
            (json!({"maxnet_restart":true}), 600, true),
            (
                json!({"maxnet_iterations":5000,"maxnet_restart":false}),
                5000,
                false,
            ),
        ] {
            let p: Project = serde_json::from_value(json!({"parameters":partial})).unwrap();
            let reopened: Project =
                serde_json::from_value(serde_json::to_value(p).unwrap()).unwrap();
            assert_eq!(reopened.parameters.maxnet_iterations, limit);
            assert_eq!(reopened.parameters.maxnet_restart, restart);
        }
    }
}

#[cfg(test)]
mod workflow_tests;
