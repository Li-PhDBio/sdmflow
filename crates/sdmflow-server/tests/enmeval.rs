//! End-to-end contract including the authenticated job API and export index.
mod common;
use common::*;
use serde_json::{Value, json};
use std::{fs, thread, time::Duration};

fn complete(app: &Instance, body: &Value) -> (String, Value) {
    let (status, run) = app.request("POST", "/api/runs", Some(body.clone()), true);
    assert_eq!(status, 200, "{run}");
    let path = format!("/api/runs/{}", run["id"].as_str().unwrap());
    for _ in 0..500 {
        let (_, job) = app.request("GET", &path, None, true);
        if job["status"] == "completed" {
            let (code, summary) = app.request("GET", &format!("{path}/summary"), None, true);
            assert_eq!(code, 200, "{summary}");
            return (path, summary);
        }
        assert_ne!(job["status"], "failed", "{job}");
        thread::sleep(Duration::from_millis(20));
    }
    panic!("no completed evaluation")
}

#[test]
fn presence_background_job_runs_and_roundtrips_through_authenticated_endpoints() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let mut csv = String::from("species,a,b,presence\n");
    for i in 0..60 {
        csv.push_str(&format!(
            "one,{i},{},{}\n",
            i * 7 % 17,
            u8::from(i % 3 == 2)
        ));
    }
    fs::write(tmp.path().join("uploads/records.csv"), csv).unwrap();
    let body = json!({"name":"独立评估","kind":"enmeval","project":{"observations":"uploads/records.csv","response":"binary",
      "table_columns":["a","b"],"enmeval":{"partitions":"randomkfold","kfolds":4,"algorithm":"bioclim","null_iterations":3}}});
    assert_eq!(
        app.request("POST", "/api/runs", Some(body.clone()), false)
            .0,
        401
    );
    let (path, summary) = complete(&app, &body);
    assert_eq!(summary["enmeval"]["nulls"]["completed"], 3);
    assert_eq!(summary["enmeval"]["candidates"][0]["rank"], 1);
    assert_eq!(summary["presences"], 20);
    let (code, models) = app.request(
        "GET",
        &format!("{path}/models?kind=enmeval&id=ENM001"),
        None,
        true,
    );
    assert_eq!(code, 200);
    assert_eq!(models["items"][0]["file"], "models/ENM001.json");
    let (_, cfg) = app.request("GET", &format!("{path}/config"), None, true);
    assert_eq!(cfg["kind"], "enmeval");
    assert_eq!(cfg["project"]["observations"], "uploads/records.csv");
    assert_eq!(cfg["project"]["enmeval"]["kfolds"], 4);
    let (code, index) = app.request("GET", &format!("{path}/stages"), None, true);
    assert_eq!(code, 200, "{index}");
    assert!(!index.to_string().contains(tmp.path().to_str().unwrap()));
    assert!(!summary.to_string().contains(tmp.path().to_str().unwrap()));
}

#[test]
fn catalog_filters_models_without_confusing_scopes_and_verifies_the_index() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let mut csv = String::from("species,presence,x,y\n");
    for i in 0..90 {
        csv.push_str(&format!(
            "demo,{},{},{}\n",
            i % 2,
            i * 29 % 101,
            i * 17 % 97
        ))
    }
    fs::write(tmp.path().join("uploads/demo.csv"), csv).unwrap();
    let body = json!({"name":"模型清单","kind":"train","project":{"observations":"uploads/demo.csv",
        "response":"binary","models":["GLM","SRE"],"folds":3,"table_columns":["x","y"],"weights":"uniform",
        "member_source":"folds","em_by":"all","ensemble_rules":[{"metric":"AUCroc","method":"EMmean","mode":"reference","threshold":0.}]}});
    let (path, _) = complete(&app, &body);
    let url = format!("{path}/models");
    assert_eq!(app.request("GET", &url, None, false).0, 401);
    let get = |args: &str| app.request("GET", &format!("{url}?{args}"), None, true);
    let (code, doc) = get("kind=single&algo=GLM&limit=2");
    assert_eq!(code, 200, "{doc}");
    assert_eq!(doc["total"], 4);
    assert_eq!(doc["items"].as_array().unwrap().len(), 2);
    let full = get("pa=1&cv=1&fold=0&algo=SRE").1;
    assert_eq!(full["total"], 1);
    assert_eq!(full["items"][0]["file"], "models.json");
    assert_eq!(full["items"][0]["position"], 1);
    assert_eq!(full["items"][0]["id"], "PA1_allRun_SRE");
    let selected = get("id=PA1_RUN1_GLM").1;
    assert_eq!(selected["items"][0]["file"], "folds/RUN1/GLM/models.json");
    assert!(selected["items"][0]["detail"]["validation"]["raw"]["AUCroc"].is_number());
    let grouped = get("filtered_by=AUCroc&kind=ensemble").1;
    assert_eq!(grouped["total"], 1);
    assert_eq!(grouped["items"][0]["member_count"], 6);
    assert_eq!(get("limit=0").0, 400);
    assert_eq!(get("kind=unknown").0, 400);
    let rid = path.rsplit('/').next().unwrap();
    fs::write(
        tmp.path().join("results").join(rid).join("catalog.json"),
        b"{}",
    )
    .unwrap();
    assert_eq!(get("kind=single").0, 422);
}
#[test]
fn inline_biomod_statistics_require_auth_and_return_thresholds_with_null_positions() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let path = "/api/biomod/statistics";
    let body =
        json!({"operation":"bm_BinaryTransformation","fit":[0.1,null,0.5,0.9],"threshold":0.5});
    assert_eq!(app.request("POST", path, Some(body.clone()), false).0, 401);
    let (code, result) = app.request("POST", path, Some(body), true);
    assert_eq!(code, 200, "{result}");
    assert_eq!(result["transformed"], json!([0., null, 1., 1.]));
    let (code,result)=app.request("POST",path,Some(json!({"operation":"bm_FindOptimStat","metrics":["TSS"],"fit":[0.1,0.9,0.7,0.1],"obs":[0,1,1,0]})),true);
    assert_eq!(code, 200, "{result}");
    assert_eq!(result["results"][0]["best_stat"], 1.);
    let request = json!({"operation":"bm_CalculateStatBin","metrics":["TSS"],"contingency":{"tn":6,"tp":4,"fp":0,"fn":0}});
    assert_eq!(
        app.request("POST", path, Some(request), true).1["results"][0]["raw_stat"],
        1.
    );
}

#[test]
fn maxent_lambda_inspection_is_data_only_and_checks_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let terms = "temperature, 0.01, -2, 8\nprecip^2, -0.6, 0, 100\ntemperature*precip, 3, -15, 400\n'precip, 8, 0, 50\n\u{60}precip, 1, 0, 50\n(soil=3), 2, 0, 1\n(0.36<temperature), 9, 0, 1\n";
    let constants = "linearPredictorNormalizer, 3\ndensityNormalizer, 1.5\nnumBackgroundPoints, 314\nentropy, 0.8\n";
    let data = json!({"text":format!("{terms}{constants}")});
    let url = "/api/enmeval/lambdas";
    assert_eq!(app.request("POST", url, Some(data.clone()), false).0, 401);
    let (code, result) = app.request("POST", url, Some(data), true);
    assert_eq!(code, 200, "{result}");
    assert_eq!(result["lambdas"].as_array().unwrap().len(), 7);
    assert_eq!(result["lambdas"][2]["var"], "temperature,precip");
    assert_eq!(result["lambdas"][5]["feature"], "(soil==3)");
    assert_eq!(result["lambdas"][6]["feature"], "(0.36<=temperature)");
    assert_eq!(result["numBackgroundPoints"], 314);
    for input in [
        terms.to_string(),
        format!("{terms}{constants}{constants}"),
        format!("=cmd, 1, 1, 5\n{constants}"),
        format!("v, NaN, 0, 1\n{constants}"),
    ] {
        let code = app
            .request("POST", url, Some(json!({"text":input})), true)
            .0;
        assert_eq!(code, 422);
    }
}

#[test]
fn compute_admission_happens_before_reading_the_full_json() {
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let mut held = Vec::new();
    for _ in 0..3 {
        let mut c = TcpStream::connect(addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(c,"POST /api/biomod/statistics HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nExpect: 100-continue\r\nContent-Type: application/json\r\nContent-Length: 120\r\n\r\n",app.token).unwrap();
        let mut reply = [0_u8; 12];
        c.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"HTTP/1.1 100");
        held.push(c);
    }
    let url = "/api/enmeval/lambdas";
    assert_eq!(app.request("POST", url, Some(json!({})), true).0, 429);
    assert_eq!(app.request("GET", "/api/health", None, false).0, 200);
    assert_eq!(app.request("POST", url, Some(json!({})), false).0, 401);
    drop(held);
    for _ in 0..80 {
        if app
            .request("POST", url, Some(json!({"text":"bad"})), true)
            .0
            == 422
        {
            return;
        }
        thread::sleep(Duration::from_millis(10))
    }
    panic!("busy permits were not returned")
}

#[test]
fn interrupted_inline_body_is_timed_out_without_blocking_file_operations() {
    use std::{
        io::{Read, Write},
        net::TcpStream,
    };
    let tmp = tempfile::tempdir().unwrap();
    let addr = available();
    let app = Instance::start(managed(tmp.path(), addr), addr, tmp.path());
    let mut c = TcpStream::connect(addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    write!(c,"POST /api/biomod/statistics HTTP/1.0\r\nHost: localhost\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: 120\r\n\r\n ",app.token).unwrap();
    assert_eq!(app.request("GET", "/api/health", None, false).0, 200);
    let mut head = [0_u8; 12];
    c.read_exact(&mut head).unwrap();
    assert_eq!(&head[9..12], b"408");
    assert!(
        server(tmp.path())
            .arg("port-pause")
            .status()
            .unwrap()
            .success()
    );
}
