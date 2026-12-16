//! Case endpoints: list, create, read, update, soft delete and purge.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::api::params::{MaybeField, PageParams, patch};
use crate::api::problem::ApiError;
use crate::services::{Actor, CaseQuery, CaseStatusFilter, CreateCase, PurgeCase, UpdateCase};
use crate::state::AppState;

/// The status filter's wire form, as `06-http-api.md` spells it.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct CaseListParams {
    pub(crate) status: Option<String>,
    #[serde(flatten)]
    pub(crate) page: PageParams,
}

fn status_filter(raw: Option<&str>) -> Result<CaseStatusFilter, ApiError> {
    match raw.unwrap_or("active") {
        "active" => Ok(CaseStatusFilter::Active),
        "archived" => Ok(CaseStatusFilter::Archived),
        "all" => Ok(CaseStatusFilter::All),
        other => Err(ServiceError::validation(
            "status",
            format!("`{other}` is not a Case status"),
            "send one of `active`, `archived` or `all`",
        )
        .into()),
    }
}

use crate::services::ServiceError;

pub(crate) async fn list_cases(
    State(state): State<AppState>,
    Query(params): Query<CaseListParams>,
) -> Result<Json<crate::services::CaseList>, ApiError> {
    let (limit, offset) = params.page.page();
    let cases = state
        .services
        .list_cases(CaseQuery {
            status: status_filter(params.status.as_deref())?,
            limit,
            offset,
        })
        .await?;
    Ok(Json(cases))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CreateCaseBody {
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) color: Option<String>,
    pub(crate) default_region: Option<String>,
}

pub(crate) async fn create_case(
    State(state): State<AppState>,
    Json(body): Json<CreateCaseBody>,
) -> Result<(StatusCode, Json<crate::services::Case>), ApiError> {
    let case = state
        .services
        .create_case(
            CreateCase {
                id: body.id,
                name: body.name,
                description: body.description,
                color: body.color,
                default_region: body.default_region,
            },
            &Actor::analyst(),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(case)))
}

pub(crate) async fn get_case(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::services::Case>, ApiError> {
    Ok(Json(state.services.get_case(&id).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdateCaseBody {
    pub(crate) name: Option<String>,
    pub(crate) description: Option<MaybeField<String>>,
    pub(crate) color: Option<MaybeField<String>>,
    pub(crate) default_region: Option<MaybeField<String>>,
}

pub(crate) async fn update_case(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpdateCaseBody>,
) -> Result<Json<crate::services::Case>, ApiError> {
    let case = state
        .services
        .update_case(
            &id,
            UpdateCase {
                name: body.name,
                description: patch(body.description),
                color: patch(body.color),
                default_region: patch(body.default_region),
            },
            &Actor::analyst(),
        )
        .await?;
    Ok(Json(case))
}

/// Soft delete, or `?purge=true` to destroy — the query parameter is the
/// confirmation `PurgeCase::confirm` demands, so a purge cannot happen by
/// omission either.
pub(crate) async fn delete_case(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(purge): Query<PurgeParams>,
) -> Result<StatusCode, ApiError> {
    if purge.purge.unwrap_or(false) {
        state
            .services
            .purge_case(
                PurgeCase {
                    case_id: id,
                    confirm: true,
                },
                &Actor::analyst(),
            )
            .await?;
    } else {
        state.services.delete_case(&id, &Actor::analyst()).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub(crate) struct PurgeParams {
    pub(crate) purge: Option<bool>,
}
