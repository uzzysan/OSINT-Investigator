//! Graph endpoints for the canvas: a Case-wide view and a single Entity's
//! neighbourhood, both bounded and both saying when the answer is partial.
//!
//! Nodes are Entity summaries; edges are the Relations whose two ends are
//! both in the node set. The response always carries `truncated` and the
//! budget actually applied, so a client can never mistake a page for the
//! whole Case.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::params::PageParams;
use crate::api::problem::ApiError;
use crate::services::{EntityQuery, RelationQuery, ServiceError};
use crate::state::AppState;

/// Ceiling matching `vesica_store::graph`'s spirit: the canvas asks for a
/// bounded view, not the Case.
const DEFAULT_NODE_BUDGET: usize = 200;
const MAX_NODE_BUDGET: usize = 500;
const DEFAULT_DEPTH: i64 = 3;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct GraphParams {
    /// Expand outward from this Entity instead of listing the Case's first
    /// page. The neighbourhood view.
    pub(crate) start: Option<String>,
    /// Hop limit for a `start`-anchored view.
    pub(crate) depth: Option<i64>,
    #[serde(flatten)]
    pub(crate) page: PageParams,
}

pub(crate) async fn case_graph(
    State(state): State<AppState>,
    Path(case_id): Path<String>,
    Query(params): Query<GraphParams>,
) -> Result<Json<Value>, ApiError> {
    // Fail with the service layer's own 404 when the Case does not exist.
    state.services.get_case(&case_id).await?;
    let graph = build_graph(&state, case_id, params).await?;
    Ok(Json(graph))
}

pub(crate) async fn entity_neighbours(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<GraphParams>,
) -> Result<Json<Value>, ApiError> {
    let entity = state.services.get_entity(&id).await?;
    let graph = build_graph(
        &state,
        entity.case_id,
        GraphParams {
            start: Some(id),
            ..params
        },
    )
    .await?;
    Ok(Json(graph))
}

async fn build_graph(
    state: &AppState,
    case_id: String,
    params: GraphParams,
) -> Result<Value, ApiError> {
    let budget = params
        .page
        .limit
        .unwrap_or(DEFAULT_NODE_BUDGET)
        .min(MAX_NODE_BUDGET);

    let (nodes, traversal_truncated) = match &params.start {
        Some(start) => {
            let traversal = vesica_store::graph::neighbors(
                state.services.db().read_pool(),
                start,
                params.depth.unwrap_or(DEFAULT_DEPTH),
                budget as i64,
            )
            .await
            .map_err(ServiceError::from)?;
            let mut nodes = Vec::new();
            for neighbor in &traversal.nodes {
                // A soft-deleted or merged-away endpoint simply does not
                // appear; the traversal walks raw relation rows.
                if let Ok(entity) = state.services.get_entity(&neighbor.id).await {
                    nodes.push(json!({
                        "id": entity.id,
                        "case_id": entity.case_id,
                        "schema_id": entity.schema_id,
                        "caption": entity.caption,
                        "confidence": entity.confidence,
                        "depth": neighbor.depth,
                    }));
                }
            }
            (nodes, traversal.truncated)
        }
        None => {
            let list = state
                .services
                .list_entities(EntityQuery {
                    case_id: case_id.clone(),
                    limit: Some(budget),
                    ..EntityQuery::default()
                })
                .await?;
            let truncated = list.truncated;
            let nodes = list
                .entities
                .into_iter()
                .map(|e| {
                    json!({
                        "id": e.id,
                        "case_id": e.case_id,
                        "schema_id": e.schema_id,
                        "caption": e.caption,
                        "confidence": e.confidence,
                        "depth": 0,
                    })
                })
                .collect();
            (nodes, truncated)
        }
    };

    let node_ids: Vec<&str> = nodes.iter().filter_map(|n| n["id"].as_str()).collect();
    let relations = state
        .services
        .list_relations(RelationQuery {
            case_id: case_id.clone(),
            ..RelationQuery::default()
        })
        .await?;
    let edges: Vec<Value> = relations
        .relations
        .iter()
        .filter(|r| {
            node_ids.contains(&r.source_id.as_str()) && node_ids.contains(&r.target_id.as_str())
        })
        .map(|r| {
            json!({
                "id": r.id,
                "schema_id": r.schema_id,
                "source_id": r.source_id,
                "target_id": r.target_id,
                "directed": r.directed,
                "caption": r.caption,
                "confidence": r.confidence,
            })
        })
        .collect();

    Ok(json!({
        "nodes": nodes,
        "edges": edges,
        "truncated": traversal_truncated || relations.truncated,
        "node_budget": budget,
    }))
}
