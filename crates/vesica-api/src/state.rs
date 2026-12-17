//! Shared state handed to every handler via axum's `State` extractor.

use std::path::PathBuf;
use std::sync::Arc;

use vesica_store::Db;

use crate::config::AuthConfig;
use crate::services::{ServiceConfig, Services};

/// State shared across every request. Cheap to clone: `Db` is itself a
/// clone-cheap handle (see `vesica_store::Db`), and everything else here is
/// wrapped in `Arc`.
#[derive(Clone)]
pub struct AppState {
    pub(crate) db: Db,
    pub(crate) blob_dir: Arc<PathBuf>,
    pub(crate) auth: Arc<AuthConfig>,
    /// The highest migration version this build of Vesica knows about
    /// (`vesica_store::EMBEDDED_MIGRATIONS`'s maximum), computed once at
    /// startup. The readiness check compares the database's actual applied
    /// version against this rather than hard-coding a number, so it can
    /// never silently fall out of sync with the migration set it's meant to
    /// be checking.
    pub(crate) expected_migration_version: i64,
    /// The application service layer every handler is a thin adapter over.
    /// Built once here against the same `Db` and the built-in ontology;
    /// when the composition root grows transport-agnostic service
    /// configuration, it is threaded through `new` rather than rebuilt.
    pub(crate) services: Services,
    /// The optional Wikidata lookup gateway. `None` means the deployment
    /// did not opt into external lookups, and every endpoint that would use
    /// it refuses with a pointer to the switch.
    pub(crate) wikidata: Option<Arc<vesica_import::wikidata::WikidataGateway>>,
}

impl AppState {
    pub(crate) fn new(db: Db, blob_dir: PathBuf, auth: AuthConfig) -> Self {
        let expected_migration_version = vesica_store::EMBEDDED_MIGRATIONS
            .iter()
            .map(|m| m.version)
            .max()
            .unwrap_or(0);
        let services = Services::with_builtin_schemas(db.clone(), ServiceConfig::default());
        AppState {
            db,
            blob_dir: Arc::new(blob_dir),
            auth: Arc::new(auth),
            expected_migration_version,
            services,
            wikidata: None,
        }
    }

    /// Opts this state (and therefore this deployment) into external
    /// Wikidata lookups. Chained after `new` at the composition root.
    pub(crate) fn with_wikidata(
        mut self,
        gateway: Option<Arc<vesica_import::wikidata::WikidataGateway>>,
    ) -> Self {
        self.wikidata = gateway;
        self
    }
}
