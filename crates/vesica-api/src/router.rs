//! Assembles the whole HTTP surface: the versioned API under `/api`, the
//! embedded frontend everywhere else, and the one auth layer wrapping both
//! — see `auth.rs` for why that layer sits here, outside every route,
//! rather than inside any individual handler.

use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use tower_http::trace::TraceLayer;

use crate::api;
use crate::assets::asset_handler;
use crate::auth::require_auth;
use crate::health::{health, ready};
use crate::state::AppState;

/// `/api/v1` carries the health pair today plus the case/entity/relation/
/// source/graph surface the web workspace is built on (`06-http-api.md`
/// section 6.2 — the subset M2+M3 need; export, import, blobs, matching and
/// the timeline land with their milestones). Every other `/api/*` path 404s
/// with a JSON problem body rather than falling through to the SPA
/// fallback, since an agent hitting a typo'd REST path should get a clear
/// "no such endpoint", not an HTML page. Everything outside `/api` is the
/// embedded frontend, with the SPA fallback `asset_handler` itself
/// implements.
pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/ready", get(ready))
        // Cases.
        .route("/v1/cases", get(api::list_cases).post(api::create_case))
        .route(
            "/v1/cases/{id}",
            get(api::get_case)
                .patch(api::update_case)
                .delete(api::delete_case),
        )
        // Entities.
        .route(
            "/v1/cases/{case_id}/entities",
            get(api::list_entities).post(api::create_entity),
        )
        .route(
            "/v1/entities/{id}",
            get(api::get_entity)
                .patch(api::update_entity)
                .delete(api::delete_entity),
        )
        .route("/v1/entities/{id}/restore", post(api::restore_entity))
        .route("/v1/entities/{id}/neighbours", get(api::entity_neighbours))
        // Relations.
        .route(
            "/v1/cases/{case_id}/relations",
            get(api::list_relations).post(api::create_relation),
        )
        .route(
            "/v1/relations/{id}",
            get(api::get_relation).delete(api::delete_relation),
        )
        // Sources and citations.
        .route(
            "/v1/cases/{case_id}/sources",
            get(api::list_sources).post(api::create_source),
        )
        .route("/v1/citations", post(api::cite_source))
        // Optional external lookups: every call here is an explicit analyst
        // action; nothing in Vesica reaches Wikidata in the background.
        .route(
            "/v1/cases/{case_id}/wikidata/search",
            post(api::wikidata_search),
        )
        .route(
            "/v1/cases/{case_id}/wikidata/preview",
            post(api::wikidata_preview),
        )
        .route(
            "/v1/cases/{case_id}/wikidata/import",
            post(api::wikidata_import),
        )
        // The canvas and the ontology the creation forms read.
        .route("/v1/cases/{case_id}/graph", get(api::case_graph))
        .route("/v1/schemas", get(api::list_schemas))
        .fallback(api_not_found);

    Router::new()
        .nest("/api", api)
        .fallback(asset_handler)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_auth,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn api_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "type": "https://osint.invalid/errors/not-found",
            "title": "No such API endpoint",
            "status": 404,
        })),
    )
}
