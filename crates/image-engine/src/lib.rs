pub mod cache;
pub mod cached_loader;
pub mod dedup;
pub mod error;
pub mod loader;
pub mod request;

pub use cache::{CacheStats, MemoryCache, MemoryCacheConfig};
pub use cached_loader::CachedImageLoader;
pub use dedup::{DeduplicatingLoader, SharedImageResult};
pub use error::{ImageError, ImageResult};
pub use loader::{ImageData, ImageLoader, LoaderConfig};
pub use request::ImageRequest;
mod decoder;
mod scheduler;
pub use scheduler::{ImageEngine, PageSource, Priority};

pub fn rgba_to_bgra(pixels: &mut image::RgbaImage) {
    for pixel in pixels.as_mut().as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}
