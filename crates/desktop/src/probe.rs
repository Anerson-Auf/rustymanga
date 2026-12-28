use super::*;
use domain::{Chapter, ChapterPage, MangaId, Translation};
use std::io::{Cursor, Read, Write};
use std::time::Duration;
impl Shell {
    pub fn probe(&mut self, cx: &mut Cx) {
        self.save = None;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut data = Cursor::new(Vec::new());
            let mut sample = image::RgbImage::from_pixel(800, 1600, image::Rgb([43, 68, 95]));
            for y in 0..144 {
                for x in 0..800 {
                    let tone = if (x >> (y / 48)) % 2 == 0 { 255 } else { 0 };
                    sample.put_pixel(x, y, image::Rgb([tone; 3]));
                }
            }
            sample.write_to(&mut data, image::ImageFormat::Png).unwrap();
            let bytes = data.into_inner();
            for mut stream in server.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                if stream.read(&mut [0u8; 2048]).is_err() {
                    continue;
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(&bytes);
            }
        });
        let id = MangaId {
            source: SourceId::new("probe"),
            external_id: "test".into(),
        };
        let seed = SearchResult {
            id: id.clone(),
            title: tr!(
                "Memory test · 300 page turns",
                "Замер памяти · 300 перелистываний"
            )
            .into(),
            original_title: None,
            english_title: None,
            cover_url: None,
            year: None,
            rating: None,
            kind: None,
        };
        let book = Book {
            chapters: merge(vec![Chapter {
                manga_id: id,
                external_id: "1".into(),
                number: "1".into(),
                title: None,
                volume: None,
                translations: vec![Translation {
                    team: None,
                    external_id: "".into(),
                    access: domain::Access::Open,
                }],
            }]),
            ..Default::default()
        };
        let pages = (0..304)
            .map(|index| ChapterPage {
                index,
                image_url: format!("http://{addr}/{index}"),
                width: Some(800),
                height: Some(1600),
            })
            .collect();
        self.tabs.push(Tab {
            id: 1,
            seed,
            rows: ChapterRows::new(&book, false),
            book: Some(Arc::new(book)),
            discovering: false,
            info: None,
            all_credits: false,
            show_closed: false,
            archive: None,
            fixed: false,
            suspended: false,
            reopen: false,
            chapter: 0,
            reading: Some(Reading {
                edition: 0,
                referer: "",
                pages,
            }),
            page: 0,
            preferred: None,
            jump: None,
            private: false,
            session: Session::Normal,
            denied: None,
            error: None,
            busy: false,
            rev: 0,
            _info_job: None,
            discovery_job: None,
            load: None,
            scroll: UniformListScrollHandle::new(),
            viewport: ScrollHandle::new(),
            y: 0.,
            x: 0.,
        });
        self.activate(1, cx);
        if std::env::args().any(|a| a == "--interactive") {
            return;
        }
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            for step in 1..=300 {
                cx.background_executor()
                    .timer(Duration::from_millis(if step % 50 < 10 { 12 } else { 75 }))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        s.turn(1, cx);
                        assert!(s.pages.len() + s.page_jobs.len() <= 4);
                        assert!(s.originals.len() <= 4);
                        if step % 10 == 0 {
                            eprintln!(
                                "{step} {} {} {}",
                                s.pages.len(),
                                s.page_jobs.len(),
                                s.trash.len()
                            )
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = weak.update(cx, |s, cx| {
                eprintln!(
                    "end {} {} {}",
                    s.pages.len(),
                    s.page_jobs.len(),
                    s.trash.len()
                );
                cx.quit()
            });
        })
        .detach();
    }
}
