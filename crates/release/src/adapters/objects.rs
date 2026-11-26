use std::path::Path;
use std::sync::Arc;

use object_store::ObjectStore;
use object_store::local::LocalFileSystem;

use crate::usecase::{ObjectBytes, ReleaseError};

#[derive(Clone)]
pub struct BundleObjects {
    store: Option<Arc<LocalFileSystem>>,
}

impl BundleObjects {
    pub fn open(dir: &Path) -> Self {
        if !dir.is_dir() {
            tracing::warn!(path = %dir.display(), "object store path is not a directory");
            return Self { store: None };
        }
        match LocalFileSystem::new_with_prefix(dir) {
            Ok(store) => Self {
                store: Some(Arc::new(store)),
            },
            Err(err) => {
                tracing::warn!(error = %err, "object store is unavailable");
                Self { store: None }
            }
        }
    }
}

impl ObjectBytes for BundleObjects {
    async fn ready(&self) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        match store
            .head(&object_store::path::Path::from("health-probe"))
            .await
        {
            Ok(_) | Err(object_store::Error::NotFound { .. }) => true,
            Err(err) => {
                tracing::warn!(error = %err, "object store health check failed");
                false
            }
        }
    }

    async fn put(&self, hash: &str, bytes: &[u8]) -> Result<(), ReleaseError> {
        let store = self.store.as_ref().ok_or_else(unavailable)?;
        store
            .put(&object_store::path::Path::from(hash), bytes.to_vec().into())
            .await
            .map_err(store_err)?;
        Ok(())
    }

    async fn get(&self, hash: &str) -> Result<Vec<u8>, ReleaseError> {
        let store = self.store.as_ref().ok_or_else(unavailable)?;
        let result = store
            .get(&object_store::path::Path::from(hash))
            .await
            .map_err(store_err)?;
        let bytes = result.bytes().await.map_err(store_err)?;
        Ok(bytes.to_vec())
    }

    async fn exists(&self, hash: &str) -> Result<bool, ReleaseError> {
        let store = self.store.as_ref().ok_or_else(unavailable)?;
        match store.head(&object_store::path::Path::from(hash)).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(err) => Err(store_err(err)),
        }
    }
}

fn unavailable() -> ReleaseError {
    ReleaseError::ObjectStore("object storage is unavailable".into())
}

fn store_err(err: object_store::Error) -> ReleaseError {
    ReleaseError::ObjectStore(err.to_string())
}
