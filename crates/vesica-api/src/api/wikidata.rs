//! The optional Wikidata lookup endpoints: explicit search, preview, and a
//! separate import that records provenance. Every endpoint here is an act
//! the analyst performs on purpose — nothing in Vesica calls Wikidata in
//! the background, and the only data that leaves the machine is the search
//! term or Q-id the caller typed.
//!
//! Like every handler in this module, these are thin adapters over the
//! service layer: search and preview call the [`WikidataGateway`], import
//! chains the same `create_entity`/`create_source`/`cite_source` use cases
//! the entity endpoints use, so an import is audited exactly like a manual
//! entry.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::SecondsFormat;
use serde::Deserialize;
use vesica_import::wikidata::{EntityPreview, SearchHit, WikidataError, WikidataGateway};

use crate::api::problem::ApiError;
use crate::services::{
    Actor, CiteSource, CiteTarget, CreateEntity, CreateSource, ServiceError, SourceKind,
};
use crate::state::AppState;

/// The tag every import carries, naming its origin precisely enough to be
/// filtered on — and to refuse a second import of the same entity.
fn origin_tag(qid: &str) -> String {
    format!("wikidata:{qid}")
}

/// The gateway, when this deployment opted into external lookups. Without
/// it every endpoint here refuses with a pointer to the switch.
fn gateway(state: &AppState) -> Result<&Arc<WikidataGateway>, ApiError> {
    state.wikidata.as_ref().ok_or_else(|| {
        ServiceError::validation(
            "wikidata",
            "the Wikidata adapter is disabled in this deployment",
            "enable it with VESICA_WIKIDATA_ENABLED=true, or record this fact by hand",
        )
        .into()
    })
}

#[derive(Debug, Deserialize)]
pub(crate) struct SearchBody {
    pub(crate) query: String,
    pub(crate) limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PreviewBody {
    pub(crate) qid: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ImportBody {
    pub(crate) qid: String,
    /// The Schema to instantiate, e.g. `Person` — see `GET /v1/schemas`.
    pub(crate) schema: String,
}

/// `POST /v1/cases/{case_id}/wikidata/search` — the conscious first step.
/// Only `query` leaves the machine.
pub(crate) async fn wikidata_search(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<SearchBody>,
) -> Result<Json<SearchResults>, ApiError> {
    let _ = state.services.get_case(&case_id).await?;
    let gateway = gateway(&state)?;
    let limit = body
        .limit
        .unwrap_or(vesica_import::wikidata::MAX_SEARCH_HITS);
    let results = gateway
        .search(&body.query, limit)
        .await
        .map_err(gateway_problem)?;
    Ok(Json(SearchResults {
        query: body.query,
        results,
    }))
}

/// `POST /v1/cases/{case_id}/wikidata/preview` — what an import would
/// record, shown before anything is written.
pub(crate) async fn wikidata_preview(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<PreviewBody>,
) -> Result<Json<EntityPreview>, ApiError> {
    let _ = state.services.get_case(&case_id).await?;
    let gateway = gateway(&state)?;
    let preview = gateway.entity(&body.qid).await.map_err(gateway_problem)?;
    Ok(Json(preview))
}

/// `POST /v1/cases/{case_id}/wikidata/import` — the manual approval step.
/// Creates the Entity (caption, optional `name`, `wikidata:{qid}` tag) plus
/// a Link Source whose URL is the entity record and whose retrieval time is
/// now, and cites the Entity from that Source. Importing the same Q-id into
/// the same case twice is a conflict, not a silent duplicate.
pub(crate) async fn wikidata_import(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<ImportBody>,
) -> Result<(StatusCode, Json<ImportedEntity>), ApiError> {
    let actor = Actor::analyst();
    let gateway = gateway(&state)?;
    let preview = gateway.entity(&body.qid).await.map_err(gateway_problem)?;
    let tag = origin_tag(&preview.id);

    // Refuse the duplicate before writing anything.
    let existing = state
        .services
        .list_entities(crate::services::EntityQuery {
            case_id: case_id.clone(),
            schema_id: None,
            confidence: None,
            tag: Some(tag.clone()),
            limit: Some(1),
            offset: 0,
        })
        .await?;
    if !existing.entities.is_empty() {
        return Err(ServiceError::conflict(
            format!(
                "this case already imports {} ({})",
                preview.id, preview.label
            ),
            format!("search the entity list for the tag `{tag}` instead of importing again"),
        )
        .into());
    }

    // The registry, not this file, decides which properties exist: `name`
    // is only set when the chosen schema actually declares one.
    let schema = state
        .services
        .schemas()
        .require_instantiable(&body.schema)
        .map_err(|e| ServiceError::from_schema("schema", e))?;
    let mut properties: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if schema.properties.iter().any(|p| p.name == "name") {
        properties.insert("name".to_string(), vec![preview.label.clone()]);
    }
    let caption = preview.label.clone();

    let source = state
        .services
        .create_source(
            CreateSource {
                id: None,
                case_id: case_id.clone(),
                kind: Some(SourceKind::Link),
                title: Some(format!("Wikidata: {} ({})", preview.label, preview.id)),
                url: Some(preview.url.clone()),
                reference: Some(
                    "Wikidata entity record, English label and description".to_string(),
                ),
                excerpt: preview.description.clone(),
                retrieved_at: Some(chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)),
            },
            &actor,
        )
        .await?;

    let entity = state
        .services
        .create_entity(
            CreateEntity {
                id: None,
                case_id,
                schema_id: body.schema,
                properties,
                caption: Some(caption),
                confidence: None,
            },
            &actor,
        )
        .await?;
    state.services.tag_entity(&entity.id, &tag, &actor).await?;
    state
        .services
        .cite_source(
            CiteSource {
                source_id: source.id.clone(),
                target: CiteTarget::Entity {
                    entity_id: entity.id.clone(),
                },
                note: None,
            },
            &actor,
        )
        .await?;

    // Re-read so the response carries the tag and citation just written.
    let entity = state.services.get_entity(&entity.id).await?;
    Ok((
        StatusCode::CREATED,
        Json(ImportedEntity {
            entity,
            source_id: source.id,
            preview,
        }),
    ))
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct SearchResults {
    query: String,
    results: Vec<SearchHit>,
}

#[derive(Debug, serde::Serialize)]
pub(crate) struct ImportedEntity {
    entity: crate::services::Entity,
    source_id: String,
    preview: EntityPreview,
}

/// Maps a [`WikidataError`] onto the problem the caller should see.
/// `NotFound` is an honest 404; everything upstream is a bad gateway, never
/// a refused request.
fn gateway_problem(e: WikidataError) -> ApiError {
    match e {
        WikidataError::BadId { field, message } => {
            ServiceError::validation(&field, message, "send a Wikidata id like `Q42`").into()
        }
        WikidataError::NotFound(qid) => ServiceError::not_found("wikidata entity", qid).into(),
        other => ServiceError::external(
            other.to_string(),
            "retry in a moment; if it keeps failing, the deployment may be offline or \
             the Wikidata endpoint unreachable",
        )
        .into(),
    }
}
