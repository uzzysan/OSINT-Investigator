//! Relation endpoints: list, create, read, delete.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::api::params::PageParams;
use crate::api::problem::ApiError;
use crate::services::{Actor, Confidence, CreateRelation, RelationQuery};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct RelationListParams {
    pub(crate) schema: Option<String>,
    pub(crate) confidence: Option<String>,
    pub(crate) endpoint: Option<String>,
    pub(crate) directed: Option<bool>,
    #[serde(flatten)]
    pub(crate) page: PageParams,
}

pub(crate) async fn list_relations(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Query(params): Query<RelationListParams>,
) -> Result<Json<crate::services::RelationList>, ApiError> {
    let (limit, offset) = params.page.page();
    let confidence = match params.confidence.as_deref() {
        None => None,
        Some(raw) => Some(Confidence::parse(raw)?),
    };
    let relations = state
        .services
        .list_relations(RelationQuery {
            case_id,
            schema_id: params.schema,
            confidence,
            directed: params.directed,
            endpoint: params.endpoint,
            // The wire spelling is just "an edge at either end"; a caller
            // that needs end roles uses the Entity-centric queries.
            role: crate::services::EndpointRole::default(),
            limit,
            offset,
        })
        .await?;
    Ok(Json(relations))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateRelationBody {
    pub(crate) id: Option<String>,
    #[serde(rename = "schema")]
    pub(crate) schema_id: String,
    pub(crate) source_id: String,
    pub(crate) target_id: String,
    #[serde(default)]
    pub(crate) properties: BTreeMap<String, Vec<String>>,
    pub(crate) caption: Option<String>,
    pub(crate) confidence: Option<String>,
}

pub(crate) async fn create_relation(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<CreateRelationBody>,
) -> Result<(StatusCode, Json<crate::services::Relation>), ApiError> {
    let confidence = match body.confidence.as_deref() {
        None => None,
        Some(raw) => Some(Confidence::parse(raw)?),
    };
    let relation = state
        .services
        .create_relation(
            CreateRelation {
                id: body.id,
                case_id,
                schema_id: body.schema_id,
                source_id: body.source_id,
                target_id: body.target_id,
                properties: body.properties,
                caption: body.caption,
                confidence,
                // Recording when an edge was valid is a separate act the UI
                // will grow into; the Schema-level default applies meanwhile.
                interval: None,
            },
            &Actor::analyst(),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(relation)))
}

pub(crate) async fn get_relation(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::services::Relation>, ApiError> {
    Ok(Json(state.services.get_relation(&id).await?))
}

pub(crate) async fn delete_relation(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .services
        .delete_relation(&id, &Actor::analyst())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
