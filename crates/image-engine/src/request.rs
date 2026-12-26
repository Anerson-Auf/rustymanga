use reqwest::{Url, header::HeaderMap};

#[derive(Debug, Clone)]
pub struct ImageRequest {
    pub url: Url,
    pub headers: HeaderMap,
}

impl ImageRequest {
    pub fn new(url: Url) -> Self {
        Self {
            url,
            headers: HeaderMap::new(),
        }
    }

    pub fn with_headers(mut self, headers: HeaderMap) -> Self {
        self.headers = headers;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct RequestKey {
    url: Url,
    headers: Vec<(String, Vec<Vec<u8>>)>,
}

impl ImageRequest {
    pub(crate) fn key(&self) -> RequestKey {
        let mut headers: Vec<_> = self
            .headers
            .keys()
            .map(|name| {
                let values = self
                    .headers
                    .get_all(name)
                    .iter()
                    .map(|value| value.as_bytes().to_vec())
                    .collect();

                (name.as_str().to_owned(), values)
            })
            .collect();

        headers.sort_unstable_by(|a, b| a.0.cmp(&b.0));

        RequestKey {
            url: self.url.clone(),
            headers,
        }
    }
}
