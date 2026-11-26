//! Meilisearch client for one index per published release.

use std::time::Duration;

use meilisearch_sdk::client::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::usecase::{DeliveryError, DeliveryStore, MountRows, PageBytes};

const WAIT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Search {
    client: Option<Client>,
}

#[derive(Serialize, Deserialize)]
struct IndexedPage {
    id: String,
    path: String,
    revision: i64,
    body: String,
}

pub struct SearchHit {
    pub path: String,
    pub revision: i64,
    pub body: String,
}

pub struct SearchAnswer {
    pub release_id: Option<Uuid>,
    pub hits: Vec<SearchHit>,
}

impl Search {
    pub fn open(url: &str) -> Self {
        Self {
            client: connect(url),
        }
    }

    pub fn open_default() -> Self {
        let url = std::env::var("MEILISEARCH_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:7701".to_string());
        Self::open(&url)
    }

    pub async fn ready(&self) -> bool {
        match &self.client {
            Some(client) => client.is_healthy().await,
            None => false,
        }
    }

    pub async fn find(
        &self,
        pool: &chassis::PgPool,
        store: &(impl DeliveryStore + MountRows + crate::usecase::project::ProjectionStore),
        bytes: &impl PageBytes,
        subject: access::Subject,
        hostname: &str,
        query: &str,
    ) -> Result<SearchAnswer, DeliveryError> {
        let current = crate::usecase::current_pages(pool, store, subject, hostname).await?;
        if !self.ready().await {
            return Err(DeliveryError::Search("search did not answer".to_string()));
        }
        let release_id = current.release_id;
        let mut hits = Vec::new();
        for (release_id, pages) in current.releases {
            let mut docs = Vec::new();
            for page in pages {
                if page.trashed {
                    continue;
                }
                let raw = bytes.read(&page.content_hash).await?;
                let body = String::from_utf8(raw).map_err(|_| {
                    DeliveryError::ObjectStore("published page is not text".to_string())
                })?;
                docs.push(IndexedPage {
                    id: document_id(&page.path),
                    path: page.path,
                    revision: page.revision,
                    body,
                });
            }
            if docs.is_empty() {
                continue;
            }
            hits.extend(self.recall(release_id, &docs, query).await?);
        }
        hits.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(SearchAnswer { release_id, hits })
    }

    async fn recall(
        &self,
        release_id: Uuid,
        docs: &[IndexedPage],
        query: &str,
    ) -> Result<Vec<SearchHit>, DeliveryError> {
        let Some(client) = &self.client else {
            return Err(DeliveryError::Search("search did not answer".to_string()));
        };
        let index = client.index(format!("rel-{release_id}"));
        let task = index
            .add_documents(docs, Some("id"))
            .await
            .map_err(unavailable)?;
        let finished = task
            .wait_for_completion(client, Some(Duration::from_millis(20)), Some(WAIT))
            .await
            .map_err(unavailable)?;
        if !finished.is_success() {
            return Err(DeliveryError::Search(format!("{finished:?}")));
        }
        let results = index
            .search()
            .with_query(query)
            .with_limit(20)
            .execute::<IndexedPage>()
            .await
            .map_err(unavailable)?;
        let mut hits = Vec::new();
        for hit in results.hits {
            let Some(page) = docs.iter().find(|doc| doc.id == hit.result.id) else {
                continue;
            };
            hits.push(SearchHit {
                path: page.path.clone(),
                revision: page.revision,
                body: page.body.clone(),
            });
        }
        hits.sort_by(|left, right| left.path.cmp(&right.path));
        Ok(hits)
    }
}

fn document_id(path: &str) -> String {
    Sha256::digest(path.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn connect(url: &str) -> Option<Client> {
    let key = std::env::var("MEILISEARCH_API_KEY").ok();
    let client = match key.as_deref() {
        Some(key) if !key.is_empty() => Client::new(url, Some(key)),
        _ => Client::new(url, None::<String>),
    };
    client.ok()
}

fn unavailable(err: impl ToString) -> DeliveryError {
    DeliveryError::Search(err.to_string())
}
