use crate::{
    Site, WebSource, mangalib::dto::MangaLibChapterContent, remanga::dto::ReMangaChapterContent,
};
use application::reader::Edition;
use domain::ChapterPage;
use reqwest::Url;

#[derive(Clone)]
pub struct AccountChapter {
    pub page: Url,
    version: Edition,
}
impl AccountChapter {
    pub fn new(version: Edition) -> Option<Self> {
        let ch = &version.chapter;
        let slug = ch.manga_id.external_id.as_str();
        let base = match ch.manga_id.source.as_str() {
            "remanga" => "https://remanga.org/",
            "mangalib" => "https://mangalib.me/",
            "slashlib" => crate::mangalib::SLASHLIB_ORIGIN,
            "mangabuff" => "https://mangabuff.ru/",
            "com-x.life" => "https://com-x.life/",
            "readmanga" => "https://readmanga.me/",
            _ => return None,
        };
        let mut page = Url::parse(base).ok()?;
        match ch.manga_id.source.as_str() {
            "remanga" => {
                page.path_segments_mut().ok()?.extend([
                    "manga",
                    slug,
                    &format!("ch{}", ch.external_id.parse::<u64>().ok()?),
                ]);
            }
            "mangalib" | "slashlib" => {
                let volume = ch.volume.as_deref().unwrap_or("1");
                page.path_segments_mut().ok()?.extend([
                    "ru",
                    slug,
                    "read",
                    &format!("v{volume}"),
                    &format!("c{}", ch.number),
                ]);
                if !version.translation.external_id.is_empty() {
                    page.query_pairs_mut()
                        .append_pair("bid", &version.translation.external_id);
                }
            }
            _ => {
                let chapter = page.join(&ch.external_id).ok()?;
                if chapter.origin() != page.origin()
                    || !chapter.username().is_empty()
                    || chapter.password().is_some()
                {
                    return None;
                }
                page = chapter
            }
        }
        Some(Self { page, version })
    }
    pub fn buff_title(&self) -> Option<Url> {
        let id = &self.version.chapter.manga_id;
        if id.source.as_str() != "mangabuff" {
            return None;
        }
        let slug = id.external_id.trim_end_matches('/');
        let name = slug.strip_prefix("/manga/")?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || !self.page.path().strip_prefix(slug)?.starts_with('/')
        {
            return None;
        }
        self.page.join(slug).ok()
    }

    pub fn browser_match(&self, url: &Url) -> bool {
        let slash_alias = self.version.chapter.manga_id.source.as_str() == "slashlib"
            && url.scheme() == "https"
            && url.port().is_none()
            && url
                .host_str()
                .is_some_and(|host| crate::mangalib::SLASHLIB_HOSTS.contains(&host));
        if (!slash_alias && self.page.origin() != url.origin())
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return false;
        }
        let path = url.path().trim_end_matches('/');
        let expected = self.page.path().trim_end_matches('/');
        match self.version.chapter.manga_id.source.as_str() {
            "mangalib" | "slashlib" => {
                let matches_path = path == expected
                    || path.strip_prefix("/ru/manga/") == expected.strip_prefix("/ru/");
                let branch = self.version.translation.external_id.as_str();
                matches_path
                    && (branch.is_empty()
                        || url.query_pairs().any(|(k, v)| k == "bid" && v == branch))
            }
            _ => path == expected,
        }
    }

    pub fn browser_pages(&self, links: &[String]) -> Option<Vec<ChapterPage>> {
        if links.is_empty() || links.len() > 1500 {
            return None;
        }
        let site = self.version.chapter.manga_id.source.as_str();
        let domains: &[&str] = match site {
            "mangalib" => &["cdnlibs.org", "mangalib.me", "slashlib.me"],
            "slashlib" => &["cdnlibs.org", "mangalib.me", "slashlib.me", "v2.shlib.life"],
            "remanga" => &["reimg2.org", "reimg.org", "remanga.org", "rmimg.org"],
            "mangabuff" => &["mangabuff.ru"],
            "com-x.life" => &["com-x.life"],
            "readmanga" => &[
                "readmanga.me",
                "grouple.co",
                "zazaza.me",
                "mintmanga.live",
                "readmanga.live",
            ],
            _ => return None,
        };
        links
            .iter()
            .enumerate()
            .map(|(i, link)| {
                if link.len() > 8192 {
                    return None;
                }
                let url = Url::parse(link).ok()?;
                let host = url.domain()?;
                if url.scheme() != "https"
                    || url.port().is_some()
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.fragment().is_some()
                    || !domains.iter().any(|d| {
                        host == *d || host.strip_suffix(d).is_some_and(|s| s.ends_with('.'))
                    })
                    || url.query_pairs().any(|(k, _)| {
                        matches!(
                            k.to_ascii_lowercase().as_str(),
                            "access_token" | "password" | "cookie" | "session" | "authorization"
                        )
                    })
                {
                    return None;
                }
                let path = url.path();
                let valid = match site {
                    "remanga" => path.contains("/images/") || path.contains("/chapters/"),
                    "mangalib" | "slashlib" | "mangabuff" => path.contains("/chapters/"),
                    "com-x.life" => path.contains("/comix/"),
                    _ => true,
                };
                valid.then(|| ChapterPage {
                    index: i as u32,
                    image_url: url.into(),
                    width: None,
                    height: None,
                })
            })
            .collect()
    }
    pub fn matches(&self, url: &str) -> bool {
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        if url.scheme() != "https" || url.port().is_some() {
            return false;
        }
        let ch = &self.version.chapter;
        match ch.manga_id.source.as_str() {
            "remanga" => {
                url.host_str() == Some("api.remanga.org")
                    && url.path().trim_end_matches('/')
                        == format!("/api/v2/titles/chapters/{}", ch.external_id)
            }
            "mangalib" | "slashlib" => {
                url.host_str() == Some("api.cdnlibs.org")
                    && url.path().trim_end_matches('/')
                        == format!("/api/manga/{}/chapter", ch.manga_id.external_id)
                    && url
                        .query_pairs()
                        .any(|(k, v)| k == "number" && v == ch.number)
                    && ch.volume.as_ref().is_none_or(|volume| {
                        url.query_pairs()
                            .any(|(k, v)| k == "volume" && v == volume.as_str())
                    })
            }
            _ => {
                url.origin() == self.page.origin()
                    && url.path().trim_end_matches('/') == self.page.path().trim_end_matches('/')
            }
        }
    }
    pub fn parse(&self, url: &str, body: &[u8]) -> Option<Vec<ChapterPage>> {
        if !self.matches(url) || body.len() > 8 * 1024 * 1024 {
            return None;
        }
        let ch = &self.version.chapter;
        let branch = &self.version.translation.external_id;
        let pages = match ch.manga_id.source.as_str() {
            "remanga" => {
                let response: ReMangaChapterContent = serde_json::from_slice(body).ok()?;
                if response.id.to_string() != ch.external_id
                    || response.branch_id.to_string() != *branch
                    || response.is_paid && !response.is_bought
                {
                    return None;
                }
                response.into_domain_pages()
            }
            "mangalib" | "slashlib" => {
                #[derive(serde::Deserialize)]
                struct Payload {
                    data: MangaLibChapterContent,
                }
                let content = serde_json::from_slice::<Payload>(body).ok()?.data;
                if !branch.is_empty()
                    && content.branch_id.map(|x| x.to_string()).as_ref() != Some(branch)
                {
                    return None;
                }
                content.into_domain_pages()
            }
            site => {
                let site = match site {
                    "readmanga" => Site::Read,
                    "mangabuff" => Site::Buff,
                    "com-x.life" => Site::Com,
                    _ => return None,
                };
                WebSource::new(site)
                    .ok()?
                    .pages(std::str::from_utf8(body).ok()?)
                    .ok()?
            }
        };
        (!pages.is_empty()
            && pages.len() <= 1500
            && pages.iter().all(|p| p.image_url.starts_with("https://")))
        .then_some(pages)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Chapter, MangaId, SourceId, Translation};
    fn chapter(site: &str, id: &str) -> Option<AccountChapter> {
        AccountChapter::new(Edition {
            chapter: std::sync::Arc::new(Chapter {
                manga_id: MangaId {
                    source: SourceId::new(site),
                    external_id: "test".into(),
                },
                external_id: id.into(),
                volume: Some("1".into()),
                number: "17".into(),
                title: None,
                translations: vec![],
            }),
            translation: Translation {
                team: None,
                access: domain::Access::Closed {
                    paid: true,
                    opens_at: None,
                },
                external_id: "9".into(),
            },
        })
    }
    #[test]
    fn slashlib_links_match_only_the_requested_edition_on_known_hosts() {
        use application::ports::MangaSource;
        let c = chapter("slashlib", "45").unwrap();
        let site = crate::mangalib::MangaLibSource::slashlib().unwrap();
        assert_eq!(site.referer(), "https://v2.shlib.life/");
        assert_eq!(
            c.page.as_str(),
            format!("{}ru/test/read/v1/c17?bid=9", site.referer())
        );
        for host in crate::mangalib::SLASHLIB_HOSTS {
            let url = format!("https://{host}/ru/manga/test/read/v1/c17?bid=9");
            assert!(c.browser_match(&Url::parse(&url).unwrap()));
            assert!(!c.browser_match(&Url::parse(&url.replace("bid=9", "bid=8")).unwrap()));
        }
        for origin in [
            "https://v2.shlib.life.fake",
            "https://v2.slashlib.me:444",
            "http://slashlib.me",
            "https://mangalib.me",
            "https://user@slashlib.me",
        ] {
            let url = format!("{origin}/ru/test/read/v1/c17?bid=9");
            assert!(!c.browser_match(&Url::parse(&url).unwrap()));
        }
        assert!(
            c.browser_pages(&["https://v2.shlib.life/chapters/test/1.jpg".into()])
                .is_some()
        );
        assert!(
            c.browser_pages(&["https://v2.shlib.life.fake/chapters/test/1.jpg".into()])
                .is_none()
        );
    }
    #[test]
    fn browser_checks_edition_and_cdn() {
        let c = chapter("mangalib", "45").unwrap();
        assert!(c.browser_match(&c.page));
        for url in [
            "https://mangalib.me/ru/test/read/v1/c17?bid=8",
            "https://mangalib.me/ru/test/read/v1/c18?bid=9",
            "https://slashlib.me/ru/test/read/v1/c17?bid=9",
        ] {
            assert!(!c.browser_match(&Url::parse(url).unwrap()));
        }
        assert!(
            c.browser_pages(&["https://img3.cdnlibs.org/manga/test/chapters/1/1.png".into()])
                .is_some()
        );
        for url in [
            "https://fakecdnlibs.org/chapters/a",
            "https://localhost/chapters/a",
            "https://img3.cdnlibs.org/chapters/a?access_token=X",
            "file:///example",
        ] {
            assert!(c.browser_pages(&[url.to_owned()]).is_none());
        }
    }
    #[test]
    fn only_entitled_matching_chapter() {
        let c = chapter("remanga", "45").unwrap();
        let url = "https://api.remanga.org/api/v2/titles/chapters/45/";
        let mut response = serde_json::json!({"id":45,"branch_id":9,"is_paid":true,"is_bought":false,"pages":[[{"id":1,"link":"https://example.org/a"}]]});
        assert!(c.parse(url, response.to_string().as_bytes()).is_none());
        response["is_bought"] = true.into();
        assert_eq!(
            c.parse(url, response.to_string().as_bytes()).unwrap().len(),
            1
        );
        assert!(!c.matches(&url.replace("45", "46")));
        assert!(!c.matches(&url.replace(".org", ".org.test")));
    }
    #[test]
    fn buff_recovery_stays_on_the_same_title_and_chapter() {
        let mut c = chapter("mangabuff", "/manga/laki-miya/1/17").unwrap();
        let id = &mut std::sync::Arc::make_mut(&mut c.version.chapter).manga_id;
        id.external_id = "/manga/laki-miya/".into();
        let card = c.buff_title().unwrap();
        assert_eq!(card.as_str(), "https://mangabuff.ru/manga/laki-miya");
        assert!(!c.matches(card.as_str()));
        assert!(!c.matches("https://mangabuff.ru/manga/laki-miya/1/18"));
        assert!(c.matches("https://mangabuff.ru/manga/laki-miya/1/17"));
        for bad in ["/manga/laki", "//example.org", "/manga/../login", "/manga/"] {
            std::sync::Arc::make_mut(&mut c.version.chapter)
                .manga_id
                .external_id = bad.into();
            assert!(c.buff_title().is_none());
        }
    }
    #[test]
    fn html_reader_rejects_other_origins_and_login_forms() {
        assert!(chapter("mangabuff", "//example.org/1/17").is_none());
        let c = chapter("mangabuff", "/manga/test/1/17").unwrap();
        assert!(c.parse(c.page.as_str(), b"<form></form>").is_none());
        assert_eq!(
            c.parse(
                c.page.as_str(),
                br#"<div class="reader__item"><img data-src="/a.jpg"></div>"#
            )
            .unwrap()
            .len(),
            1
        );
    }
}
