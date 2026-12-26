use application::ports::SourceResult;
use reqwest::{
    RequestBuilder, Response, StatusCode,
    header::{HeaderMap, RETRY_AFTER},
};
use std::time::Duration;
use tokio::{
    sync::Mutex,
    time::{Instant, sleep_until},
};

#[derive(Debug)]
pub struct RateLimited;
impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Лимит запросов, попробуйте позже")
    }
}
impl std::error::Error for RateLimited {}

struct Gate {
    next: Option<Instant>,
    paused: Option<Instant>,
}

static API: Mutex<Gate> = Mutex::const_new(Gate {
    next: None,
    paused: None,
});

fn cooldown(status: StatusCode, headers: &HeaderMap) -> Option<Duration> {
    let exhausted = headers
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v == "0");
    if status != StatusCode::TOO_MANY_REQUESTS && !exhausted {
        return None;
    }
    let seconds = headers
        .get(RETRY_AFTER)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(1, 86400);
    Some(Duration::from_secs(seconds))
}

pub(super) async fn send(request: RequestBuilder) -> SourceResult<Response> {
    // Hold the gate until headers arrive so a 429 stops requests already queued.
    let mut gate = API.lock().await;
    if gate.paused.is_some_and(|until| until > Instant::now()) {
        return Err(RateLimited.into());
    }
    if let Some(next) = gate.next {
        sleep_until(next).await;
    }
    gate.next = Some(Instant::now() + Duration::from_secs(1));
    let response = crate::network::send("cdnlibs", request).await?;
    gate.paused =
        cooldown(response.status(), response.headers()).map(|delay| Instant::now() + delay);
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        return Err(RateLimited.into());
    }
    Ok(response.error_for_status()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn observes_retry_after_and_last_request() {
        let mut h = HeaderMap::new();
        assert_eq!(cooldown(StatusCode::OK, &h), None);
        assert_eq!(
            cooldown(StatusCode::TOO_MANY_REQUESTS, &h),
            Some(Duration::from_secs(60))
        );
        h.insert(RETRY_AFTER, "120".parse().unwrap());
        assert_eq!(
            cooldown(StatusCode::TOO_MANY_REQUESTS, &h),
            Some(Duration::from_secs(120))
        );
        h.insert("x-ratelimit-remaining", "0".parse().unwrap());
        assert_eq!(cooldown(StatusCode::OK, &h), Some(Duration::from_secs(120)));
    }
}
