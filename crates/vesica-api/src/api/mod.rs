//! The REST surface for cases, entities, relations, sources and the graph
//! canvas — thin adapters over [`crate::services`], per `06-http-api.md`
//! section 6.2. A handler parses a request into service request types,
//! calls one method, and serialises what comes back; no business rule may
//! live here.

mod cases;
mod entities;
mod graph;
mod params;
mod problem;
mod relations;
mod schemas;
mod sources;
mod wikidata;

pub(crate) use cases::{create_case, delete_case, get_case, list_cases, update_case};
pub(crate) use entities::{
    create_entity, delete_entity, get_entity, list_entities, restore_entity, update_entity,
};
pub(crate) use graph::{case_graph, entity_neighbours};
pub(crate) use relations::{create_relation, delete_relation, get_relation, list_relations};
pub(crate) use schemas::list_schemas;
pub(crate) use sources::{cite_source, create_source, list_sources};
pub(crate) use wikidata::{wikidata_import, wikidata_preview, wikidata_search};

#[cfg(test)]
mod wikidata_tests;

#[cfg(test)]
mod tests;
