//! Source endpoints: list with citations, create, and cite a Source on an
//! Entity, a Relation or one Property value.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;

use crate::api::entities::SourceBody;
use crate::api::params::PageParams;
use crate::api::problem::ApiError;
use crate::services::{Actor, CiteSource, CiteTarget, SourceKind, SourceQuery};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct SourceListParams {
    pub(crate) kind: Option<String>,
    #[serde(flatten)]
    pub(crate) page: PageParams,
}

pub(crate) async fn list_sources(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Query(params): Query<SourceListParams>,
) -> Result<Json<crate::services::SourceList>, ApiError> {
    let (limit, offset) = params.page.page();
    let kind = match params.kind.as_deref() {
        None => None,
        Some(raw) => Some(SourceKind::parse(raw)?),
    };
    let sources = state
        .services
        .list_sources(SourceQuery {
            case_id,
            kind,
            limit,
            offset,
        })
        .await?;
    Ok(Json(sources))
}

/// `POST /sources/{case}/sources` — same body shape as the create-entity
/// example's `source` object, with `case_id` from the path.
pub(crate) async fn create_source(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Json(body): Json<SourceBody>,
) -> Result<(StatusCode, Json<crate::services::Source>), ApiError> {
    let source = state
        .services
        .create_source(body.into_create(case_id)?, &Actor::analyst())
        .await?;
    Ok((StatusCode::CREATED, Json(source)))
}

/// The citation target's wire form. `value_ref` is the exact handle a read
/// reported (`PropertyValue::value_ref`), so a citation can only ever land
/// on a value that exists.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum CiteTargetBody {
    Entity { entity_id: String },
    Relation { relation_id: String },
    PropertyValue { value_ref: String },
}

#[derive(Debug, Deserialize)]
pub(crate) struct CiteSourceBody {
    pub(crate) source_id: String,
    pub(crate) target: CiteTargetBody,
    pub(crate) note: Option<String>,
}

pub(crate) async fn cite_source(
    State(state): State<AppState>,
    Json(body): Json<CiteSourceBody>,
) -> Result<(StatusCode, Json<crate::services::Citation>), ApiError> {
    let target = match body.target {
        CiteTargetBody::Entity { entity_id } => CiteTarget::Entity { entity_id },
        CiteTargetBody::Relation { relation_id } => CiteTarget::Relation { relation_id },
        CiteTargetBody::PropertyValue { value_ref } => CiteTarget::PropertyValue { value_ref },
    };
    let citation = state
        .services
        .cite_source(
            CiteSource {
                source_id: body.source_id,
                target,
                note: body.note,
            },
            &Actor::analyst(),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(citation)))
}
