//! The schema catalogue endpoint: what the creation forms can offer. The
//! registry is the single source of the ontology; this endpoint serialises
//! it and adds no rules of its own.

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use crate::state::AppState;

pub(crate) async fn list_schemas(State(state): State<AppState>) -> Json<Value> {
    let registry = state.services.schemas();
    let entities: Vec<Value> = registry
        .entities()
        .map(|s| {
            json!({
                "id": s.id,
                "label": s.label,
                "plural": s.plural,
                "icon": s.icon,
                "color": s.color,
                "is_abstract": s.is_abstract,
                "caption": s.caption,
                "properties": s.properties,
            })
        })
        .collect();
    let relations: Vec<Value> = registry
        .relations()
        .map(|s| {
            json!({
                "id": s.id,
                "label": s.label,
                "source": s.source,
                "target": s.target,
                "directed": s.directed,
                "interval": s.interval,
                "color": s.color,
                "properties": s.properties,
            })
        })
        .collect();
    Json(json!({ "entities": entities, "relations": relations }))
}
