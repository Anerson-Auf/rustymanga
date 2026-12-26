use application::ports::SourceResult;
use reqwest::{Client, ClientBuilder, RequestBuilder, Response, StatusCode};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
#[derive(Default)]
struct Status {
    failures: u8,
    retry: Option<Instant>,
    note: &'static str,
}
struct Gate {
    slots: Semaphore,
    status: Mutex<Status>,
}
static GATES: LazyLock<Mutex<HashMap<String, Arc<Gate>>>> = LazyLock::new(Default::default);
fn gate(site: &str) -> Arc<Gate> {
    let mut all = GATES.lock().unwrap();
    all.entry(site.to_owned())
        .or_insert_with(|| {
            Arc::new(Gate {
                slots: Semaphore::new(2),
                status: Default::default(),
            })
        })
        .clone()
}
pub fn status(site: &str) -> String {
    let g = gate(site);
    let s = g.status.lock().unwrap();
    if let Some(left) = s
        .retry
        .and_then(|i| i.checked_duration_since(Instant::now()))
    {
        return format!("{} · пауза {} с", s.note, left.as_secs() + 1);
    }
    if s.note.is_empty() {
        "Ещё нет запросов".into()
    } else {
        s.note.into()
    }
}
pub fn proxy_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(format!(
        "{}://{}:{}",
        url.scheme(),
        url.host_str()?,
        url.port_or_known_default()?
    ))
}
pub(crate) fn client(proxy: Option<&str>) -> Result<ClientBuilder, reqwest::Error> {
    let client = Client::builder();
    if let Some(url) = proxy {
        return Ok(client.proxy(reqwest::Proxy::all(url)?));
    }
    Ok(client)
}

impl Status {
    fn report(&mut self, code: Option<StatusCode>) {
        let fail = code.is_none_or(|c| c.is_server_error());
        self.note = match code.map(|c| c.as_u16()) {
            None => "Ошибка сети",
            Some(401) => "Нужен вход",
            Some(402) => "Платный доступ",
            Some(403) => "Доступ ограничен",
            Some(404) => "Страница не найдена",
            Some(429) => "Лимит запросов",
            Some(451) => "Региональное ограничение",
            Some(500..=599) => "Сайт не отвечает",
            Some(200..=299) => "Есть связь",
            _ => "Ошибка ответа",
        };
        self.failures = if fail {
            self.failures.saturating_add(1)
        } else {
            0
        };
        if self.failures >= 3 || code == Some(StatusCode::TOO_MANY_REQUESTS) {
            self.retry = Some(Instant::now() + Duration::from_secs(60));
            self.failures = 0;
        }
    }
}
pub(crate) fn com_check(url: &reqwest::Url, code: StatusCode) -> bool {
    code == StatusCode::NOT_FOUND
        && url.scheme() == "https"
        && url.host_str() == Some("com-x.life")
        && url.port().is_none()
        && url.path() == "/_c"
}
pub fn com_profile_connected() {
    gate("com-x.life").status.lock().unwrap().note = "Есть связь через профиль";
}
pub(crate) async fn send(site: &str, request: RequestBuilder) -> SourceResult<Response> {
    let g = gate(site);
    let _slot = g.slots.acquire().await?;
    if g.status
        .lock()
        .unwrap()
        .retry
        .is_some_and(|i| i > Instant::now())
    {
        return Err("Источник временно на паузе".into());
    }
    let result = request.send().await;
    let mut status = g.status.lock().unwrap();
    status.report(result.as_ref().ok().map(Response::status));
    if site == "com-x.life"
        && result
            .as_ref()
            .is_ok_and(|r| com_check(r.url(), r.status()))
    {
        status.note = "Сайт требует проверку в профиле";
    }
    Ok(result?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn com_check_is_not_a_missing_chapter() {
        let check = |url: &str, code| com_check(&reqwest::Url::parse(url).unwrap(), code);
        assert!(check(
            "https://com-x.life/_c?t=example",
            StatusCode::NOT_FOUND
        ));
        assert!(!check(
            "https://com-x.life/reader/1/2",
            StatusCode::NOT_FOUND
        ));
        assert!(!check("https://example.org/_c", StatusCode::NOT_FOUND));
        assert!(!check("https://com-x.life/_c", StatusCode::OK));
    }
    #[test]
    fn login_is_not_an_outage() {
        let mut state = Status::default();
        for _ in 0..4 {
            state.report(Some(StatusCode::UNAUTHORIZED))
        }
        assert!(state.retry.is_none());
        for _ in 0..3 {
            state.report(None)
        }
        assert!(state.retry.is_some());
        assert_eq!(
            proxy_url("http://localhost:1080/").as_deref(),
            Some("http://localhost:1080")
        );
        assert!(proxy_url("http://a:b@localhost").is_none());
        assert!(proxy_url("https://example.com/foo").is_none());
    }
}
