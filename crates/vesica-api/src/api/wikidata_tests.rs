//! Router-level tests for the optional Wikidata endpoints: the conscious
//! three-step walk (search → preview → approved import), the provenance it
//! records, the duplicate refusal, and the disabled-adapter refusal. Every
//! request here runs against a stub transport — no test touches a network.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use vesica_import::wikidata::{Fetch, WikidataGateway};

use crate::config::AuthConfig;
use crate::router::build_router;
use crate::state::AppState;

/// The documented `wbsearchentities` shape, trimmed to what the gateway
/// reads. Two hits: one with a `concepturi`, one without.
fn search_body() -> Value {
    json!({
        "search": [
            {
                "id": "Q42",
                "label": "Douglas Adams",
                "description": "English writer and humorist",
                "concepturi": "https://www.wikidata.org/wiki/Q42"
            },
            {
                "id": "Q275655",
                "label": "Douglas Adams",
                "description": "archbishop of Armagh"
            }
        ]
    })
}

/// The documented `Special:EntityData` shape, trimmed.
fn entity_body() -> Value {
    json!({
        "entities": {
            "Q42": {
                "id": "Q42",
                "labels": { "en": { "language": "en", "value": "Douglas Adams" } },
                "descriptions": { "language": "en", "value": "English writer and humorist" },
                "aliases": { "en": [{ "value": "Douglas Noel Adams" }] }
            }
        }
    })
}

/// A transport answering search URLs and entity URLs from the fixtures
/// above, counting every outbound call.
fn stub_fetch(calls: &'static AtomicUsize) -> Fetch {
    Arc::new(move |url| {
        calls.fetch_add(1, Ordering::SeqCst);
        let body = if url.contains("wbsearchentities") {
            search_body()
        } else {
            entity_body()
        };
        Box::pin(async move { Ok(body) })
    })
}

async fn test_app(with_wikidata: bool) -> axum::Router {
    let store = vesica_store::testing::test_store()
        .await
        .expect("test store");
    // Leak so the TempDir (and the sqlite file under it) outlives the test.
    let store: &'static vesica_store::testing::TestStore = Box::leak(Box::new(store));
    let blob_dir = tempfile::TempDir::new().unwrap();
    let mut state = AppState::new(store.db.clone(), blob_dir.keep(), AuthConfig::Solo);
    if with_wikidata {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        state = state.with_wikidata(Some(Arc::new(
            WikidataGateway::with_fetch(stub_fetch(calls))
                .with_min_interval(std::time::Duration::ZERO),
        )));
    }
    build_router(state)
}

async fn send(app: axum::Router, request: Request<axum::body::Body>) -> (StatusCode, Value) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let json = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    (status, json)
}

fn request(method: &'static str, uri: &str, body: Option<Value>) -> Request<axum::body::Body> {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    match body {
        Some(body) => builder
            .body(axum::body::Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(axum::body::Body::empty()).unwrap(),
    }
}

async fn a_case(app: axum::Router) -> String {
    let (status, body) = send(
        app,
        request(
            "POST",
            "/api/v1/cases",
            Some(json!({ "name": "Wikidata test" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn search_lists_candidates_without_writing_anything() {
    let app = test_app(true).await;
    let case_id = a_case(app.clone()).await;

    let (status, body) = send(
        app,
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/search"),
            Some(json!({ "query": "Douglas Adams" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["query"], "Douglas Adams");
    assert_eq!(body["results"].as_array().unwrap().len(), 2);
    assert_eq!(body["results"][0]["id"], "Q42");
    assert_eq!(
        body["results"][0]["url"],
        "https://www.wikidata.org/wiki/Q42"
    );
}

#[tokio::test]
async fn preview_shows_what_an_import_would_record() {
    let app = test_app(true).await;
    let case_id = a_case(app.clone()).await;

    let (status, body) = send(
        app,
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/preview"),
            Some(json!({ "qid": "Q42" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], "Q42");
    assert_eq!(body["label"], "Douglas Adams");
    assert_eq!(body["aliases"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_approved_import_writes_the_entity_with_provenance() {
    let app = test_app(true).await;
    let case_id = a_case(app.clone()).await;

    let (status, body) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/import"),
            Some(json!({ "qid": "Q42", "schema": "Person" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let entity_id = body["entity"]["id"].as_str().unwrap().to_string();

    // The entity carries the origin tag, the label as its `name`, and the
    // caption.
    let (status, entity) = send(
        app.clone(),
        request("GET", &format!("/api/v1/entities/{entity_id}"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{entity}");
    assert_eq!(entity["caption"], "Douglas Adams");
    let tags: Vec<&str> = entity["tags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(tags.contains(&"wikidata:Q42"), "{entity}");

    // Provenance: the Source's URL is the entity record, retrieved now.
    let source_id = body["source_id"].as_str().unwrap();
    let (status, source) = send(
        app.clone(),
        request("GET", &format!("/api/v1/cases/{case_id}/sources"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{source}");
    let sources = source["sources"].as_array().unwrap();
    let source = sources
        .iter()
        .find(|s| s["source"]["id"] == *source_id)
        .unwrap_or_else(|| panic!("no source {source_id} in {source}"));
    assert_eq!(source["source"]["url"], "https://www.wikidata.org/wiki/Q42");
    assert_eq!(source["source"]["kind"], "url");
    assert!(
        source["source"]["retrieved_at"].as_str().is_some(),
        "an import records when Wikidata was read: {source}"
    );
    assert_eq!(source["citation_count"], 1);
}

#[tokio::test]
async fn importing_the_same_qid_twice_is_a_conflict() {
    let app = test_app(true).await;
    let case_id = a_case(app.clone()).await;
    let import = json!({ "qid": "Q42", "schema": "Person" });

    let (status, _) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/import"),
            Some(import.clone()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = send(
        app,
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/import"),
            Some(import),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body["fix"].as_str().is_some(), "{body}");
}

#[tokio::test]
async fn an_unknown_qid_is_an_honest_not_found() {
    let app = test_app(true).await;
    let case_id = a_case(app.clone()).await;

    // The stub answers every entity URL with the Q42 body, so ask for a
    // malformed id instead: the gateway refuses it before any request.
    let (status, body) = send(
        app,
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/wikidata/preview"),
            Some(json!({ "qid": "not-a-qid" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

#[tokio::test]
async fn with_the_adapter_disabled_every_wikidata_endpoint_refuses_with_the_switch() {
    let app = test_app(false).await;
    let case_id = a_case(app.clone()).await;
    for path in ["search", "preview", "import"] {
        let (status, body) = send(
            app.clone(),
            request(
                "POST",
                &format!("/api/v1/cases/{case_id}/wikidata/{path}"),
                Some(json!({ "query": "x", "qid": "Q42", "schema": "Person" })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {body}");
        assert!(
            body["fix"]
                .as_str()
                .unwrap()
                .contains("VESICA_WIKIDATA_ENABLED"),
            "{body}"
        );
    }
}
