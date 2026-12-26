use std::time::Duration;

use moka::sync::Cache;

use crate::{
    ImageData,
    ImageRequest,
    request::RequestKey,
};

#[derive(Debug, Clone)]
pub struct MemoryCacheConfig {
    pub max_capacity_bytes: u64,
    pub time_to_idle: Duration,
}

impl Default for MemoryCacheConfig {
    fn default() -> Self {
        Self {
            max_capacity_bytes: 32 * 1024 * 1024,
            time_to_idle: Duration::from_secs(300),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CacheStats {
    pub entry_count: u64,
    pub weighted_size: u64,
    pub max_capacity: u64,
}

#[derive(Clone)]
pub struct MemoryCache {
    cache: Cache<RequestKey, ImageData>,
    max_capacity: u64,
}

impl MemoryCache {
    pub fn new(config: MemoryCacheConfig) -> Self {
        let cache = Cache::builder()
            .max_capacity(config.max_capacity_bytes)
            .time_to_idle(config.time_to_idle)
            .weigher(|_: &RequestKey, image: &ImageData| {
                u32::try_from(image.size())
                    .unwrap_or(u32::MAX)
            })
            .build();

        Self {
            cache,
            max_capacity: config.max_capacity_bytes,
        }
    }

    pub fn get(
        &self,
        request: &ImageRequest,
    ) -> Option<ImageData> {
        self.cache.get(&request.key())
    }

    pub fn insert(
        &self,
        request: &ImageRequest,
        image: ImageData,
    ) {
        if image.size() as u64 > self.max_capacity {
            return;
        }

        self.cache.insert(request.key(), image);
    }

    pub fn invalidate(&self, request: &ImageRequest) {
        self.cache.invalidate(&request.key());
    }

    pub fn clear(&self) {
        self.cache.invalidate_all();
    }

    pub fn stats(&self) -> CacheStats {
        self.cache.run_pending_tasks();

        CacheStats {
            entry_count: self.cache.entry_count(),
            weighted_size: self.cache.weighted_size(),
            max_capacity: self.max_capacity,
        }
    }
}