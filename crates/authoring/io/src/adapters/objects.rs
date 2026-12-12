use std::path::Path;
use std::sync::Arc;

use object_store::ObjectStore;
use object_store::local::LocalFileSystem;

use crate::usecase::{AuthoringError, PageObjects};

#[derive(Clone)]
pub struct Objects {
    store: Option<Arc<LocalFileSystem>>,
}

impl Objects {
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

    pub fn open_default() -> Self {
        let dir = std::env::var_os("OBJECT_STORE_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("edition-rs-objects"));
        let _ = std::fs::create_dir_all(&dir);
        Self::open(&dir)
    }

    pub async fn read_bytes(&self, hash: &str) -> Result<Vec<u8>, String> {
        PageObjects::get(self, hash)
            .await
            .map_err(|err| err.to_string())
    }

    pub async fn ready(&self) -> bool {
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
}

impl PageObjects for Objects {
    async fn put(&self, hash: &str, bytes: &[u8]) -> Result<(), AuthoringError> {
        let Some(store) = &self.store else {
            return Err(AuthoringError::ObjectStore(
                "object storage is unavailable".into(),
            ));
        };
        store
            .put(&object_store::path::Path::from(hash), bytes.to_vec().into())
            .await
            .map_err(store_err)?;
        Ok(())
    }

    async fn get(&self, hash: &str) -> Result<Vec<u8>, AuthoringError> {
        let Some(store) = &self.store else {
            return Err(AuthoringError::ObjectStore(
                "object storage is unavailable".into(),
            ));
        };
        let result = store
            .get(&object_store::path::Path::from(hash))
            .await
            .map_err(store_err)?;
        let bytes = result.bytes().await.map_err(store_err)?;
        Ok(bytes.to_vec())
    }
}

fn store_err(err: object_store::Error) -> AuthoringError {
    AuthoringError::ObjectStore(err.to_string())
}
