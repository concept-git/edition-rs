use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use uuid::Uuid;

/// Runs after a page save has committed. The follow-up must not join that
/// transaction; authoring has already finished it.
pub trait PageSaveFollow: Send + Sync {
    fn follow<'a>(
        &'a self,
        pool: &'a chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

#[derive(Clone)]
pub struct PageSaveHook {
    inner: Arc<dyn PageSaveFollow>,
}

impl PageSaveHook {
    pub fn new(follow: impl PageSaveFollow + 'static) -> Self {
        Self {
            inner: Arc::new(follow),
        }
    }

    pub async fn run(&self, pool: &chassis::PgPool, tenant_id: Uuid, space_id: Uuid) {
        self.inner.follow(pool, tenant_id, space_id).await;
    }
}
