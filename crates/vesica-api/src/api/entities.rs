//! Entity endpoints: list, create (with tags and an optional citing
//! source), read, update, restore, delete.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::api::params::{MaybeField, PageParams, patch};
use crate::api::problem::ApiError;
use crate::services::{
    Actor, CiteSource, CiteTarget, Confidence, CreateEntity, CreateSource, EntityQuery, SourceKind,
    UpdateEntity,
};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct EntityListParams {
    pub(crate) schema: Option<String>,
    pub(crate) tag: Option<String>,
    pub(crate) confidence: Option<String>,
    #[serde(flatten)]
    pub(crate) page: PageParams,
}

pub(crate) async fn list_entities(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Query(params): Query<EntityListParams>,
) -> Result<Json<crate::services::EntityList>, ApiError> {
    let (limit, offset) = params.page.page();
    let confidence = match params.confidence.as_deref() {
        None => None,
        Some(raw) => Some(Confidence::parse(raw)?),
    };
    let entities = state
        .services
        .list_entities(EntityQuery {
            case_id,
            schema_id: params.schema,
            confidence,
            tag: params.tag,
            limit,
            offset,
        })
        .await?;
    Ok(Json(entities))
}

/// The wire form of a Source, as the create-entity example in
/// `06-http-api.md` spells it. Reused by the Sources endpoints.
#[derive(Debug, Deserialize)]
pub(crate) struct SourceBody {
    pub(crate) kind: Option<String>,
    pub(crate) title: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) reference: Option<String>,
    pub(crate) excerpt: Option<String>,
    pub(crate) retrieved_at: Option<String>,
}

impl SourceBody {
    pub(crate) fn into_create(self, case_id: String) -> Result<CreateSource, ApiError> {
        let kind = match self.kind.as_deref() {
            None => None,
            Some(raw) => Some(SourceKind::parse(raw)?),
        };
        Ok(CreateSource {
            id: None,
            case_id,
            kind,
            title: self.title,
            url: self.url,
            reference: self.reference,
            excerpt: self.excerpt,
            retrieved_at: self.retrieved_at,
        })
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateEntityBody {
    pub(crate) id: Option<String>,
    #[serde(rename = "schema")]
    pub(crate) schema_id: String,
    #[serde(default)]
    pub(crate) properties: BTreeMap<String, Vec<String>>,
    pub(crate) caption: Option<String>,
    pub(crate) confidence: Option<String>,
    #[serde(default)]
    pub(crate) tags: Vec<String>,
    #[serde(default)]
    pub(crate) source: Option<SourceBody>,
}

pub(crate) async fn create_entity(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<CreateEntityBody>,
) -> Result<(StatusCode, Json<crate::services::Entity>), ApiError> {
    let confidence = match body.confidence.as_deref() {
        None => None,
        Some(raw) => Some(Confidence::parse(raw)?),
    };
    let actor = Actor::analyst();
    let entity = state
        .services
        .create_entity(
            CreateEntity {
                id: body.id,
                case_id,
                schema_id: body.schema_id,
                properties: body.properties,
                caption: body.caption,
                confidence,
            },
            &actor,
        )
        .await?;

    // Tags and the optional citing Source are separate use cases on purpose
    // — each is its own audited act — so the handler chains them.
    for tag in &body.tags {
        state.services.tag_entity(&entity.id, tag, &actor).await?;
    }
    if let Some(source) = body.source {
        let source = state
            .services
            .create_source(source.into_create(entity.case_id.clone())?, &actor)
            .await?;
        state
            .services
            .cite_source(
                CiteSource {
                    source_id: source.id,
                    target: CiteTarget::Entity {
                        entity_id: entity.id.clone(),
                    },
                    note: None,
                },
                &actor,
            )
            .await?;
    }

    // Re-read so the response carries the tags and citations just written.
    let entity = state.services.get_entity(&entity.id).await?;
    Ok((StatusCode::CREATED, Json(entity)))
}

pub(crate) async fn get_entity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::services::Entity>, ApiError> {
    Ok(Json(state.services.get_entity(&id).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateEntityBody {
    pub(crate) caption: Option<MaybeField<String>>,
    pub(crate) confidence: Option<String>,
}

pub(crate) async fn update_entity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateEntityBody>,
) -> Result<Json<crate::services::Entity>, ApiError> {
    let confidence = match body.confidence.as_deref() {
        None => None,
        Some(raw) => Some(Confidence::parse(raw)?),
    };
    let entity = state
        .services
        .update_entity(
            &id,
            UpdateEntity {
                caption: patch(body.caption),
                confidence,
            },
            &Actor::analyst(),
        )
        .await?;
    Ok(Json(entity))
}

pub(crate) async fn delete_entity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state.services.delete_entity(&id, &Actor::analyst()).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn restore_entity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::services::Entity>, ApiError> {
    Ok(Json(
        state
            .services
            .restore_entity(&id, &Actor::analyst())
            .await?,
    ))
}
