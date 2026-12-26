use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use futures::{
    FutureExt,
    future::{BoxFuture, Shared, WeakShared},
};

use crate::{ImageData, ImageError, ImageLoader, ImageRequest, request::RequestKey};

pub type SharedImageResult = Result<ImageData, Arc<ImageError>>;

type DownloadFuture = BoxFuture<'static, SharedImageResult>;

type SharedDownload = Shared<DownloadFuture>;

type WeakDownload = WeakShared<DownloadFuture>;

#[derive(Clone)]
pub struct DeduplicatingLoader {
    loader: ImageLoader,
    pending: Arc<Mutex<HashMap<RequestKey, WeakDownload>>>,
}

impl DeduplicatingLoader {
    pub fn new(loader: ImageLoader) -> Self {
        Self {
            loader,
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn load(&self, request: ImageRequest) -> SharedImageResult {
        let future = self.get_or_create(request);

        future.await
    }

    fn get_or_create(&self, request: ImageRequest) -> SharedDownload {
        let key = request.key();

        let mut pending = self
            .pending
            .lock()
            .expect("Pending requests mutex poisoned");

        if pending.len() >= 64 && pending.len().is_power_of_two() {
            pending.retain(|_, weak| weak.upgrade().is_some());
        }

        if let Some(existing) = pending.get(&key).and_then(WeakShared::upgrade) {
            return existing;
        }

        let loader = self.loader.clone();

        let future = async move { loader.load(request).await.map_err(Arc::new) }
            .boxed()
            .shared();

        if let Some(weak) = future.downgrade() {
            pending.insert(key, weak);
        }

        future
    }

    pub fn pending_count(&self) -> usize {
        let mut pending = self
            .pending
            .lock()
            .expect("Pending requests mutex poisoned");

        pending.retain(|_, weak| weak.upgrade().is_some());

        pending.len()
    }
}
