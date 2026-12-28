use super::*;
use std::time::Duration;

impl Shell {
    pub fn schedule_feed(&self, cx: &mut Cx) {
        cx.spawn(async move |weak, cx| {
            let mut delay = 45;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(delay))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        s.check_searches(cx);
                        s.check_feed(cx)
                    })
                    .is_err()
                {
                    break;
                }
                delay = 3600;
            }
        })
        .detach();
    }

    pub fn check_feed(&mut self, cx: &mut Cx) {
        if self.feed_job.is_some() {
            return;
        }
        let watched = self
            .library
            .collection
            .works
            .iter()
            .filter(|w| w.watch)
            .cloned()
            .collect::<Vec<_>>();
        if watched.is_empty() {
            self.feed_status = tr!(
                "Select “Follow” on a title page",
                "Выберите «Следить» в карточке"
            )
            .into();
            cx.notify();
            return;
        }
        self.feed_status = format_ui!("Following · {}", "Подписок · {}", watched.len());
        let registry = self.registry.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let task = self.runtime.spawn(async move {
            for w in watched {
                let mut chapters = vec![];
                let mut unavailable = vec![];
                for id in std::iter::once(&w.item.id).chain(&w.aliases) {
                    let Some(site) = registry.get(&id.source) else {
                        continue;
                    };
                    match tokio::time::timeout(
                        Duration::from_secs(14),
                        site.get_chapters(&id.external_id),
                    )
                    .await
                    {
                        Ok(Ok(rows)) if !rows.is_empty() => chapters.extend(rows),
                        _ => unavailable.push(id.source.clone()),
                    }
                    tokio::time::sleep(Duration::from_millis(900)).await;
                }
                let book = Book {
                    chapters: merge(chapters),
                    unavailable,
                    ..Default::default()
                };
                if tx.send((w.item.clone(), book)).await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        self.feed_job = Some(Job(task.abort_handle(), Arc::new(())));
        cx.spawn(async move |weak, cx| {
            let (mut count, mut failed, mut checked) = (0, 0, 0);
            while let Some((item, book)) = rx.recv().await {
                if weak
                    .update(cx, |s, cx| {
                        if !s.library.work(&item.id).is_some_and(|w| w.watch) {
                            return;
                        }
                        checked += 1;
                        if book.chapters.is_empty() || !book.unavailable.is_empty() {
                            failed += 1
                        }
                        count += s.library.track(&item, &book);
                        s.persist(cx);
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = weak.update(cx, |s, cx| {
                s.feed_job = None;
                s.feed_status = format_ui!(
                    "Checked · {checked}   New chapters · {count}",
                    "Проверено · {checked}   Новых глав · {count}"
                );
                if failed > 0 {
                    s.feed_status.push_str(&format_ui!(
                        "   Incomplete · {failed}",
                        "   Неполные данные · {failed}"
                    ))
                }
                #[cfg(windows)]
                if count > 0
                    && let Some(tray) = &s.tray
                {
                    tray.notify(count)
                }
                if count > 0 {
                    s.queue_account_sync(cx);
                }
                s.rebuild_list();
                if s.active.is_none()
                    && matches!(
                        s.section,
                        Section::Calendar | Section::News | Section::Library | Section::Home
                    )
                {
                    s.refresh_covers(cx)
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
}
