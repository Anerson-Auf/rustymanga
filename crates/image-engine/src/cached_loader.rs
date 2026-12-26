use crate::{
    DeduplicatingLoader,
    ImageRequest,
    SharedImageResult,
    cache::MemoryCache,
};

#[derive(Clone)]
pub struct CachedImageLoader {
    loader: DeduplicatingLoader,
    cache: MemoryCache,
}

impl CachedImageLoader {
    pub fn new(
        loader: DeduplicatingLoader,
        cache: MemoryCache,
    ) -> Self {
        Self { loader, cache }
    }

    pub async fn load(
        &self,
        request: ImageRequest,
    ) -> SharedImageResult {
        if let Some(image) = self.cache.get(&request) {
            return Ok(image);
        }

        let image = self.loader
            .load(request.clone())
            .await?;

        self.cache.insert(&request, image.clone());

        Ok(image)
    }

    pub async fn uncached(&self,request:ImageRequest)->SharedImageResult{
        self.loader.load(request).await
    }

    pub fn cache(&self) -> &MemoryCache {
        &self.cache
    }
}