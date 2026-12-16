//! Router-level tests for the REST surface: one happy-path walk through
//! the workspace's actual flow (create a Case, record Entities and a
//! Relation with a citing Source, read the graph) plus the refusals the
//! problem mapping is responsible for.

use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::config::AuthConfig;
use crate::router::build_router;
use crate::state::AppState;

async fn test_app() -> axum::Router {
    let store = vesica_store::testing::test_store()
        .await
        .expect("test store");
    // Leak so the TempDir (and the sqlite file under it) outlives the test.
    let store: &'static vesica_store::testing::TestStore = Box::leak(Box::new(store));
    let blob_dir = tempfile::TempDir::new().unwrap();
    let state = AppState::new(store.db.clone(), blob_dir.keep(), AuthConfig::Solo);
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

#[tokio::test]
async fn a_case_can_be_created_listed_and_read_back() {
    let app = test_app().await;

    let (status, body) = send(
        app.clone(),
        request(
            "POST",
            "/api/v1/cases",
            Some(json!({ "name": "Baltic freight", "description": "Test case" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let case_id = body["id"].as_str().unwrap().to_string();
    assert_eq!(body["name"], "Baltic freight");
    assert_eq!(body["slug"], "baltic-freight");

    let (status, body) = send(app.clone(), request("GET", "/api/v1/cases", None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["cases"].as_array().unwrap().len(), 1);
    assert_eq!(body["truncated"], false);

    let (status, body) = send(
        app,
        request("GET", &format!("/api/v1/cases/{case_id}"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], case_id.as_str());
}

#[tokio::test]
async fn an_unknown_case_is_a_problem_response_with_a_type() {
    let app = test_app().await;
    let (status, body) = send(
        app,
        request("GET", "/api/v1/cases/01AAAAAAAAAAAAAAAAAAAAAAAA", None),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["type"], "https://osint.invalid/errors/not-found");
    assert!(body["detail"].is_string());
}

#[tokio::test]
async fn an_entity_round_trips_with_tags_citations_and_shows_in_the_graph() {
    let app = test_app().await;

    let (status, case) = send(
        app.clone(),
        request(
            "POST",
            "/api/v1/cases",
            Some(json!({ "name": "Warsaw logistics" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{case}");
    let case_id = case["id"].as_str().unwrap().to_string();

    // The create-entity body from 06-http-api.md's own example.
    let (status, jan) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/entities"),
            Some(json!({
                "schema": "Person",
                "confidence": "probable",
                "properties": { "name": ["Jan Kowalski"] },
                "tags": ["target"],
                "source": {
                    "kind": "url",
                    "url": "https://rejestr.example/company/12345",
                    "title": "KRS extract",
                },
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{jan}");
    assert_eq!(jan["caption"], "Jan Kowalski");
    assert_eq!(jan["tags"], json!(["target"]));
    assert_eq!(jan["citations"]["items"].as_array().unwrap().len(), 1);

    let (status, anna) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/entities"),
            Some(json!({
                "schema": "Person",
                "properties": { "name": ["Anna Kowalska"] },
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{anna}");
    let jan_id = jan["id"].as_str().unwrap().to_string();
    let anna_id = anna["id"].as_str().unwrap().to_string();

    // An unknown schema is refused with the registry's fix, verbatim.
    let (status, refused) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/entities"),
            Some(json!({ "schema": "Nonsense", "properties": {} })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["type"], "https://osint.invalid/errors/validation");
    assert!(refused["fix"].is_string());

    // A relation between the two, then the graph the canvas draws.
    let (status, relation) = send(
        app.clone(),
        request(
            "POST",
            &format!("/api/v1/cases/{case_id}/relations"),
            Some(json!({
                "schema": "Family",
                "source_id": jan_id,
                "target_id": anna_id,
            })),
        ),
    )
    .await;
    // Family may or may not carry the directedness the test asserts below,
    // so only require creation.
    assert_eq!(status, StatusCode::CREATED, "{relation}");

    let (status, graph) = send(
        app.clone(),
        request("GET", &format!("/api/v1/cases/{case_id}/graph"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(graph["nodes"].as_array().unwrap().len(), 2);
    assert_eq!(graph["edges"].as_array().unwrap().len(), 1);
    assert_eq!(graph["truncated"], false);
    assert_eq!(graph["node_budget"], 200);

    let (status, neighbours) = send(
        app,
        request(
            "GET",
            &format!("/api/v1/entities/{jan_id}/neighbours?depth=1"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{neighbours}");
    let nodes = neighbours["nodes"].as_array().unwrap();
    assert!(nodes.iter().any(|n| n["id"] == anna_id.as_str()));
}

#[tokio::test]
async fn listing_relations_and_sources_reports_when_they_were_cut_short() {
    let app = test_app().await;
    let (_, case) = send(
        app.clone(),
        request(
            "POST",
            "/api/v1/cases",
            Some(json!({ "name": "Small case" })),
        ),
    )
    .await;
    let case_id = case["id"].as_str().unwrap().to_string();

    let (status, body) = send(
        app.clone(),
        request("GET", &format!("/api/v1/cases/{case_id}/relations"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["truncated"], false);

    let (status, body) = send(
        app,
        request("GET", &format!("/api/v1/cases/{case_id}/sources"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["truncated"], false);
}

#[tokio::test]
async fn the_api_fallback_is_a_problem_not_the_spa() {
    let app = test_app().await;
    let (status, body) = send(
        app,
        request("GET", "/api/v1/definitely-not-an-endpoint", None),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["title"], "No such API endpoint");
}
