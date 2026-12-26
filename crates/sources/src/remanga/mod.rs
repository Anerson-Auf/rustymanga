mod api;
mod shelves;
pub use shelves::Shelf;
pub(crate) mod dto;
mod mappings;

pub use api::ReMangaSource;

#[cfg(test)]
mod tests;
