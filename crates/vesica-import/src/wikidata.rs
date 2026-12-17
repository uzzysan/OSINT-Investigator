//! Optional, read-only Wikidata lookup.
//!
//! Every outbound request exists because the analyst asked for it by name —
//! there is no background enrichment anywhere in Vesica. The gateway does
//! exactly two things against the public Wikidata Action API: search for
//! entities matching a term, and fetch one entity's label/description/
//! aliases for a preview. Statement-level claims are deliberately out of
//! scope for now; importing turns a preview into a Vesica Entity plus a
//! citing Source, which the API layer owns.
//!
//! Privacy shape (see `docs/09-security-and-legal.md`):
//! - only the search term (or the Q-id) leaves the machine — never case
//!   names, entity graphs or other case data;
//! - the adapter is off unless the deployment turns it on
//!   (`VESICA_WIKIDATA_ENABLED=true`);
//! - responses are cached briefly and requests are rate-limited so a
//!   scripted loop cannot hammer the public endpoint.
//!
//! Wikidata's data is CC0; the entity URL recorded as the Source URL
//! carries the attribution. Test note: `with_fetch` swaps the HTTP
//! transport, so every behaviour here is testable without a network.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How many search hits one request may return at most. Matches the
/// Wikidata default of 10; the API layer clamps caller-supplied limits to
/// this.
pub const MAX_SEARCH_HITS: usize = 10;

/// The longest search term accepted. A search term is the only data that
/// leaves the machine, so it stays visibly short.
pub const MAX_TERM_LEN: usize = 200;

/// How many aliases a preview carries at most. A preview is for a human to
/// eyeball before approving an import, not a bulk dump.
const MAX_ALIASES: usize = 10;

/// Cache capacity. When full, the next store drops the whole cache — crude,
/// but correct, small, and only ever a latency optimisation.
const CACHE_MAX_ENTRIES: usize = 32;

/// Why a lookup failed. The API layer renders this as an RFC 9457 problem.
#[derive(Debug, thiserror::Error)]
pub enum WikidataError {
    /// The HTTP request itself failed (network, timeout, non-JSON body).
    #[error("Wikidata request failed: {0}")]
    Network(String),
    /// Wikidata answered, but not with the shape this gateway understands.
    #[error("Wikidata returned an unusable response: {0}")]
    BadResponse(String),
    /// The requested Q-id does not exist.
    #[error("no Wikidata entity with id {0}")]
    NotFound(String),
    /// What the caller typed is not a usable id or term — their fault, so
    /// the API layer renders it as a refused request, not an outage.
    #[error("{message}")]
    BadId {
        /// The field at fault, as the caller named it.
        field: String,
        /// What is wrong with it.
        message: String,
    },
}

/// One search hit: enough to pick a candidate, not enough to import from.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchHit {
    /// The Wikidata entity id, e.g. `Q42`.
    pub id: String,
    /// The English label, falling back to the id when Wikidata has none.
    pub label: String,
    /// The English description, when Wikidata has one.
    pub description: Option<String>,
    /// The canonical entity URL, used verbatim as the import's Source URL.
    pub url: String,
}

/// One entity, normalised for preview and import.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EntityPreview {
    /// The Wikidata entity id, e.g. `Q42`.
    pub id: String,
    /// The English label, falling back to the id when Wikidata has none.
    pub label: String,
    /// The English description, when Wikidata has one.
    pub description: Option<String>,
    /// Up to [`MAX_ALIASES`] English aliases, in Wikidata's order.
    pub aliases: Vec<String>,
    /// The canonical entity URL, used verbatim as the import's Source URL.
    pub url: String,
}

/// The outbound transport: given a full URL, returns the parsed JSON body.
/// `live()` builds this on `reqwest`; tests substitute their own closure, so
/// no test in this crate or in `vesica-api` touches a network.
pub type Fetch = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Value, WikidataError>> + Send>>
        + Send
        + Sync,
>;

/// A rate-limited, briefly-caching Wikidata client.
///
/// Cheap to share: every knob sits behind a `Mutex` and the transport is an
/// `Arc`. One instance per process; do not build one per request, or the
/// rate limit and cache stop meaning anything.
pub struct WikidataGateway {
    fetch: Fetch,
    base_url: String,
    cache: Mutex<HashMap<String, (Instant, Value)>>,
    cache_ttl: Duration,
    last_request: Mutex<Option<Instant>>,
    min_interval: Duration,
}

impl WikidataGateway {
    /// The real gateway, speaking to `https://www.wikidata.org` over HTTPS
    /// with a descriptive User-Agent (Wikidata asks callers to identify
    /// themselves) and a ten-second timeout.
    pub fn live() -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Vesica/0.1 (local OSINT workbench; opt-in lookups)")
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest builds a client from constant settings");
        let client = Arc::new(client);
        Self::with_fetch(Arc::new(move |url| {
            let client = Arc::clone(&client);
            Box::pin(async move {
                let body = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| WikidataError::Network(e.to_string()))?
                    .error_for_status()
                    .map_err(|e| WikidataError::Network(e.to_string()))?;
                body.json::<Value>()
                    .await
                    .map_err(|e| WikidataError::Network(format!("body is not JSON: {e}")))
            })
        }))
    }

    /// A gateway over a caller-supplied transport. This is the seam tests
    /// (and, one day, an offline or proxied deployment) use instead of HTTP.
    #[doc(hidden)]
    pub fn with_fetch(fetch: Fetch) -> Self {
        WikidataGateway {
            fetch,
            base_url: "https://www.wikidata.org".to_string(),
            cache: Mutex::new(HashMap::new()),
            cache_ttl: Duration::from_secs(600),
            last_request: Mutex::new(None),
            min_interval: Duration::from_secs(1),
        }
    }

    /// Overrides the minimum spacing between outbound requests. Tests use
    /// this to exercise the rate limiter without waiting whole seconds.
    #[doc(hidden)]
    pub fn with_min_interval(mut self, interval: Duration) -> Self {
        self.min_interval = interval;
        self
    }

    /// Overrides the cache lifetime. Tests use a zero TTL to prove the cache
    /// actually expires.
    #[doc(hidden)]
    pub fn with_cache_ttl(mut self, ttl: Duration) -> Self {
        self.cache_ttl = ttl;
        self
    }

    /// Searches Wikidata for entities matching `term`. `limit` is clamped to
    /// 1..=[`MAX_SEARCH_HITS`]. Cached and rate-limited like every request
    /// this gateway makes.
    pub async fn search(&self, term: &str, limit: usize) -> Result<Vec<SearchHit>, WikidataError> {
        let term = term.trim();
        if term.is_empty() {
            return Err(WikidataError::BadId {
                field: "query".to_string(),
                message: "search term is empty".to_string(),
            });
        }
        if term.chars().count() > MAX_TERM_LEN {
            return Err(WikidataError::BadId {
                field: "query".to_string(),
                message: format!("search term is longer than {MAX_TERM_LEN} characters"),
            });
        }
        let limit = limit.clamp(1, MAX_SEARCH_HITS);
        let url = reqwest::Url::parse_with_params(
            &format!("{}/w/api.php", self.base_url),
            &[
                ("action", "wbsearchentities"),
                ("search", term),
                ("language", "en"),
                ("uselang", "en"),
                ("format", "json"),
                ("limit", &limit.to_string()),
            ],
        )
        .map_err(|e| WikidataError::BadResponse(format!("could not build the request: {e}")))?;
        let body = self.get_json(url.as_str()).await?;
        parse_search(&body)
    }

    /// Fetches one entity's preview by Q-id.
    pub async fn entity(&self, qid: &str) -> Result<EntityPreview, WikidataError> {
        let qid = qid.trim();
        if !is_qid(qid) {
            return Err(WikidataError::BadId {
                field: "qid".to_string(),
                message: format!("`{qid}` is not a Wikidata entity id (expected the form Q123)"),
            });
        }
        let url = format!(
            "{base}/wiki/Special:EntityData/{qid}.json",
            base = self.base_url
        );
        let body = self.get_json(&url).await?;
        parse_entity(&body, qid)
    }

    /// Cache-aware, rate-limited GET. Cache hits skip the rate limiter —
    /// they make no outbound request at all.
    async fn get_json(&self, url: &str) -> Result<Value, WikidataError> {
        if let Some(value) = self.cached(url) {
            return Ok(value);
        }
        self.throttle().await;
        let value = (self.fetch)(url.to_string()).await?;
        self.store(url, value.clone());
        Ok(value)
    }

    /// Sleeps long enough that two outbound requests are at least
    /// `min_interval` apart.
    async fn throttle(&self) {
        let wait = {
            let mut last = self.last_request.lock().expect("rate limiter lock");
            let now = Instant::now();
            let wait = match *last {
                None => Duration::ZERO,
                Some(at) => self
                    .min_interval
                    .checked_sub(now.duration_since(at))
                    .unwrap_or(Duration::ZERO),
            };
            *last = Some(now + wait);
            wait
        };
        if wait > Duration::ZERO {
            tokio::time::sleep(wait).await;
        }
    }

    fn cached(&self, url: &str) -> Option<Value> {
        let mut cache = self.cache.lock().expect("cache lock");
        let now = Instant::now();
        cache.retain(|_, (stored_at, _)| now.duration_since(*stored_at) < self.cache_ttl);
        cache.get(url).map(|(_, value)| value.clone())
    }

    fn store(&self, url: &str, value: Value) {
        let mut cache = self.cache.lock().expect("cache lock");
        if cache.len() >= CACHE_MAX_ENTRIES {
            cache.clear();
        }
        cache.insert(url.to_string(), (Instant::now(), value));
    }
}

/// A Q-id: `Q` followed by a nonzero decimal number.
fn is_qid(value: &str) -> bool {
    match value.strip_prefix('Q') {
        Some(digits) => {
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && digits != "0"
        }
        None => false,
    }
}

/// Reads a `wbsearchentities` response body.
pub fn parse_search(body: &Value) -> Result<Vec<SearchHit>, WikidataError> {
    let hits = body
        .get("search")
        .and_then(Value::as_array)
        .ok_or_else(|| WikidataError::BadResponse("no `search` array in the response".into()))?;
    Ok(hits
        .iter()
        .filter_map(|hit| {
            let id = hit.get("id")?.as_str()?.to_string();
            let label = hit
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_string();
            let description = hit
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string);
            let url = hit
                .get("concepturi")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| entity_url(&id));
            Some(SearchHit {
                id,
                label,
                description,
                url,
            })
        })
        .collect())
}

/// Reads a `Special:EntityData/{qid}.json` body down to one entity's preview.
pub fn parse_entity(body: &Value, qid: &str) -> Result<EntityPreview, WikidataError> {
    let entity = body
        .get("entities")
        .and_then(|entities| entities.get(qid))
        .ok_or_else(|| WikidataError::NotFound(qid.to_string()))?;
    let label = text_of(entity, &["labels", "en", "value"]).unwrap_or_else(|| qid.to_string());
    let description = text_of(entity, &["descriptions", "en", "value"]);
    let aliases = entity
        .get("aliases")
        .and_then(|aliases| aliases.get("en"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|alias| alias.get("value").and_then(Value::as_str))
                .map(str::to_string)
                .take(MAX_ALIASES)
                .collect()
        })
        .unwrap_or_default();
    Ok(EntityPreview {
        id: qid.to_string(),
        label,
        description,
        aliases,
        url: entity_url(qid),
    })
}

/// Reads `path` (e.g. `["labels", "en", "value"]`) as a string, if present.
fn text_of(entity: &Value, path: &[&str]) -> Option<String> {
    let mut current = entity;
    for key in path {
        current = current.get(key)?;
    }
    current.as_str().map(str::to_string)
}

fn entity_url(qid: &str) -> String {
    format!("https://www.wikidata.org/wiki/{qid}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A transport that answers every URL with `body` and counts calls.
    fn counting_fetch(body: Value, calls: &'static AtomicUsize) -> Fetch {
        Arc::new(move |_url| {
            calls.fetch_add(1, Ordering::SeqCst);
            let body = body.clone();
            Box::pin(async move { Ok(body) })
        })
    }

    /// The documented shape of a `wbsearchentities` response, trimmed to the
    /// fields this gateway reads.
    fn search_body() -> Value {
        json!({
            "searchinfo": { "search": "Adams" },
            "search": [
                {
                    "id": "Q42",
                    "label": "Douglas Adams",
                    "description": "English writer and humorist",
                    "concepturi": "https://www.wikidata.org/wiki/Q42"
                },
                {
                    "id": "Q275655",
                    "label": "Douglas Adams",
                    "description": "archbishop of Armagh"
                }
            ]
        })
    }

    /// The documented shape of a `Special:EntityData` response, trimmed.
    fn entity_body() -> Value {
        json!({
            "entities": {
                "Q42": {
                    "id": "Q42",
                    "labels": { "en": { "language": "en", "value": "Douglas Adams" } },
                    "descriptions": { "en": { "language": "en", "value": "English writer and humorist" } },
                    "aliases": { "en": [
                        { "language": "en", "value": "Douglas Noel Adams" },
                        { "language": "en", "value": "Douglas Noël Adams" }
                    ] }
                }
            }
        })
    }

    #[tokio::test]
    async fn search_returns_every_hit_with_a_url() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(search_body(), calls))
            .with_min_interval(Duration::ZERO);
        let hits = gateway.search("Adams", 10).await.expect("search succeeds");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "Q42");
        assert_eq!(hits[0].url, "https://www.wikidata.org/wiki/Q42");
        // No `concepturi` on the second hit: the URL is derived from the id.
        assert_eq!(hits[1].url, "https://www.wikidata.org/wiki/Q275655");
    }

    #[tokio::test]
    async fn search_clamps_the_limit_and_refuses_an_empty_term() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(search_body(), calls))
            .with_min_interval(Duration::ZERO);
        let hits = gateway.search("Adams", 500).await.expect("search succeeds");
        // The fixture only carries two hits, so a clamped limit is invisible
        // in the count — what this test pins is that an over-large limit is
        // accepted rather than refused.
        assert_eq!(hits.len(), 2);
        assert!(gateway.search("   ", 5).await.is_err());
    }

    #[tokio::test]
    async fn a_repeated_search_is_served_from_the_cache() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(search_body(), calls))
            .with_min_interval(Duration::ZERO);
        gateway.search("Adams", 10).await.expect("first search");
        gateway.search("Adams", 10).await.expect("second search");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the second hit is cached");
    }

    #[tokio::test]
    async fn a_zero_cache_ttl_sends_the_request_again() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(search_body(), calls))
            .with_min_interval(Duration::ZERO)
            .with_cache_ttl(Duration::ZERO);
        gateway.search("Adams", 10).await.expect("first search");
        gateway.search("Adams", 10).await.expect("second search");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn consecutive_requests_to_different_terms_respect_the_rate_limit() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(search_body(), calls))
            .with_min_interval(Duration::from_millis(50));
        let started = Instant::now();
        gateway.search("Adams", 10).await.expect("first search");
        gateway.search("Douglas", 10).await.expect("second search");
        assert!(started.elapsed() >= Duration::from_millis(50));
    }

    #[tokio::test]
    async fn entity_reads_the_preview_out_of_the_entity_data_shape() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(entity_body(), calls))
            .with_min_interval(Duration::ZERO);
        let preview = gateway.entity("Q42").await.expect("entity resolves");
        assert_eq!(preview.id, "Q42");
        assert_eq!(preview.label, "Douglas Adams");
        assert_eq!(
            preview.description.as_deref(),
            Some("English writer and humorist")
        );
        assert_eq!(preview.aliases.len(), 2);
        assert_eq!(preview.url, "https://www.wikidata.org/wiki/Q42");
    }

    #[tokio::test]
    async fn a_malformed_qid_is_refused_without_touching_the_transport() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(entity_body(), calls))
            .with_min_interval(Duration::ZERO);
        assert!(gateway.entity("Douglas Adams").await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0, "no request was sent");
    }

    #[tokio::test]
    async fn an_unknown_qid_comes_back_as_not_found() {
        let calls = Box::leak(Box::new(AtomicUsize::new(0)));
        let gateway = WikidataGateway::with_fetch(counting_fetch(json!({ "entities": {} }), calls))
            .with_min_interval(Duration::ZERO);
        match gateway.entity("Q999999999").await {
            Err(WikidataError::NotFound(qid)) => assert_eq!(qid, "Q999999999"),
            other => panic!("expected NotFound, got {other:?}"),
        }
    }

    #[test]
    fn qids_are_recognised_narrowly() {
        assert!(is_qid("Q42"));
        assert!(!is_qid("Q0"));
        assert!(!is_qid("42"));
        assert!(!is_qid("Q"));
        assert!(!is_qid("Q-42"));
    }

    #[test]
    fn a_search_response_without_a_search_array_is_a_bad_response() {
        assert!(parse_search(&json!({ "error": "boom" })).is_err());
    }
}
