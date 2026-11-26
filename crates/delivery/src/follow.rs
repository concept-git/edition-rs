use std::future::Future;
use std::pin::Pin;

use uuid::Uuid;

pub struct ProjectCurrent;

impl release::AfterCurrent for ProjectCurrent {
    fn after<'a>(
        &'a self,
        pool: &'a chassis::PgPool,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = Result<(), release::AfterCurrentError>> + Send + 'a>> {
        Box::pin(async move {
            match crate::usecase::project::project_current(
                pool,
                &crate::adapters::PgStore,
                tenant_id,
                space_id,
            )
            .await
            {
                Ok(()) => Ok(()),
                Err(err) => {
                    tracing::warn!(error = %err, "projection failed");
                    Err(release::AfterCurrentError {
                        code: "projection_failed",
                        detail: "the published pages were not updated",
                    })
                }
            }
        })
    }
}
