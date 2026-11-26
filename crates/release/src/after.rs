use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use uuid::Uuid;

/// Why the follow-up after a committed release could not finish.
#[derive(Debug)]
pub struct AfterCurrentError {
    pub code: &'static str,
    pub detail: &'static str,
}

impl std::fmt::Display for AfterCurrentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.detail)
    }
}

impl std::error::Error for AfterCurrentError {}

/// Runs after the release transaction has committed.
pub trait AfterCurrent: Send + Sync {
    fn after<'a>(
        &'a self,
        pool: &'a chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = Result<(), AfterCurrentError>> + Send + 'a>>;
}

#[derive(Clone)]
pub struct AfterCurrentHook {
    inner: Arc<dyn AfterCurrent>,
}

impl AfterCurrentHook {
    pub fn new(after: impl AfterCurrent + 'static) -> Self {
        Self {
            inner: Arc::new(after),
        }
    }

    pub async fn run(
        &self,
        pool: &chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Result<(), AfterCurrentError> {
        self.inner.after(pool, tenant_id, space_id).await
    }
}
