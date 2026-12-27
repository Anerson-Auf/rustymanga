use super::*;

impl Shell {
    pub(super) fn downloads(&self, cx: &mut Cx) -> Div {
        let d = &self.library.collection.downloads;
        let saved = d
            .saved
            .iter()
            .enumerate()
            .filter(|(_, file)| self.books.matches(&file.seed.title));
        let count = saved.clone().count();
        let page = self.offline.start.min(count.saturating_sub(1) / 20 * 20);
        let paused = self.offline.paused;
        let tools = row()
            .flex_wrap()
            .gap_1()
            .child(
                btn(
                    "archive",
                    tr!("Open CBZ, ZIP, CBR", "Открыть CBZ, ZIP, CBR"),
                    true,
                )
                .on_click(cx.listener(|s, _, _, cx| s.choose_local(false, cx))),
            )
            .child(
                btn(
                    "directory",
                    tr!("Image folder", "Папка с картинками"),
                    false,
                )
                .on_click(cx.listener(|s, _, _, cx| s.choose_local(true, cx))),
            )
            .child(
                btn(
                    "disk",
                    format_ui!(
                        "{} MB of {} GB",
                        "{} МБ из {} ГБ",
                        d.used() >> 20,
                        d.limit_gib
                    ),
                    false,
                )
                .bg(rgb(RAISED))
                .tooltip(|w, cx| {
                    Tooltip::new(tr!(
                        "Change disk limit · 1 / 2 / 5 / 10 GB",
                        "Изменить лимит диска · 1 / 2 / 5 / 10 ГБ"
                    ))
                    .build(w, cx)
                })
                .on_click(cx.listener(|s, _, _, cx| {
                    let d = &mut s.library.collection.downloads;
                    d.limit_gib = match d.limit_gib {
                        1 => 2,
                        2 => 5,
                        5 => 10,
                        _ => 1,
                    };
                    s.persist(cx)
                })),
            );
        let queue = row()
            .flex_wrap()
            .gap_1()
            .child(
                btn(
                    "auto",
                    if d.auto == 0 {
                        tr!("Auto-download off", "Автозагрузка выкл.").into()
                    } else {
                        format_ui!("Download ahead · {} ch.", "Вперёд на {} гл.", d.auto)
                    },
                    d.auto > 0,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    let d = &mut s.library.collection.downloads;
                    d.auto = match d.auto {
                        0 => 3,
                        3 => 5,
                        _ => 0,
                    };
                    s.persist(cx)
                })),
            )
            .child(
                btn(
                    "erase",
                    tr!("Delete after reading", "Удалять прочитанные"),
                    d.delete_read,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    let d = &mut s.library.collection.downloads;
                    d.delete_read = !d.delete_read;
                    s.persist(cx)
                })),
            )
            .child(
                btn(
                    "pause",
                    if paused {
                        tr!("Continue", "Продолжить")
                    } else {
                        tr!("Pause after chapter", "Пауза после главы")
                    },
                    false,
                )
                .bg(rgb(RAISED))
                .on_click(cx.listener(|s, _, _, cx| {
                    s.offline.paused = !s.offline.paused;
                    s.run_queue(cx);
                    cx.notify()
                })),
            )
            .child(label(format_ui!(
                "Queued · {}",
                "В очереди · {}",
                self.offline.queue.len()
            )));
        let mut rows = col().id("downloads").overflow_y_scroll().flex_1().gap_2();
        if d.saved.is_empty() {
            rows = rows.child(label(tr!(
                "Select “Download” on a title page or open a local archive.",
                "Выберите «Скачать» в карточке или откройте локальный архив."
            )))
        } else if count == 0 {
            rows = rows.child(label(tr!(
                "No matches in this list.",
                "В этом списке ничего не найдено."
            )))
        }
        for (i, download) in saved.skip(page).take(20) {
            let file = download.clone();
            let id = file.id.clone();
            let confirm = self.offline.confirm.as_ref() == Some(&id);
            rows = rows.child(
                row()
                    .flex_shrink_0()
                    .rounded_lg()
                    .p_2()
                    .bg(rgb(PANEL))
                    .child(
                        col()
                            .flex_1()
                            .child(div().truncate().child(format_ui!(
                                "{}   ·   Ch. {}",
                                "{}   ·   Гл. {}",
                                file.seed.title,
                                file.number
                            )))
                            .child(label(format_ui!(
                                "{}  ·  {:.1} MB",
                                "{}  ·  {:.1} МБ",
                                file.team
                                    .team
                                    .as_deref()
                                    .unwrap_or(file.team.source.as_str()),
                                file.bytes as f64 / 1048576.
                            ))),
                    )
                    .child(
                        btn(("read-local", i), tr!("Read", "Читать"), false)
                            .text_color(rgb(0xa7caff))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.open_saved(file.clone(), cx)),
                            ),
                    )
                    .child(
                        btn(
                            ("erase-local", i),
                            if confirm {
                                tr!("Confirm deletion?", "Точно удалить?")
                            } else {
                                tr!("Delete", "Удалить")
                            },
                            confirm,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if confirm {
                                s.remove_download(&id, cx)
                            } else {
                                s.offline.confirm = Some(id.clone());
                                cx.notify()
                            }
                        })),
                    )
                    .when(confirm, |b| {
                        b.child(
                            btn(("cancel-local", i), tr!("Cancel", "Отмена"), false).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.offline.confirm = None;
                                    cx.notify()
                                }),
                            ),
                        )
                    }),
            );
        }
        col()
            .flex_1()
            .gap_3()
            .child(tools)
            .child(queue)
            .child(label(self.offline.message.clone()))
            .child(rows)
            .child(
                row()
                    .justify_end()
                    .when(page > 0, |b| {
                        b.child(btn("prev-downloads", tr!("Back", "Назад"), false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.offline.start = page.saturating_sub(20);
                                cx.notify()
                            }),
                        ))
                    })
                    .when(page + 20 < count, |b| {
                        b.child(btn("next-downloads", tr!("Next", "Далее"), false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.offline.start = page + 20;
                                cx.notify()
                            }),
                        ))
                    }),
            )
    }
    pub(super) fn download_options(&self, t: &Tab, bar: Div, cx: &mut Cx) -> Div {
        let id = t.id;
        let Some(book) = &t.book else { return bar };
        if t.discovering || book.chapters.is_empty() {
            return bar;
        }
        let index = t.chapter;
        let bar = bar.child(
            btn(
                "choose-download",
                tr!("Download", "Скачать"),
                self.offline.select.is_some_and(|p| p.0 == id),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.offline.select = if s.offline.select.is_some_and(|p| p.0 == id) {
                    None
                } else {
                    Some((id, usize::MAX))
                };
                cx.notify()
            })),
        );
        if !self.offline.select.is_some_and(|p| p.0 == id) {
            return bar;
        }
        bar.child(
            btn(
                "one-download",
                format_ui!("Ch. {}", "Гл. {}", book.chapters[index].number),
                false,
            )
            .bg(rgb(RAISED))
            .on_click(cx.listener(move |s, _, _, cx| s.enqueue(index, index, cx))),
        )
        .child(
            btn("download-all", tr!("All available", "Все доступные"), false)
                .bg(rgb(RAISED))
                .on_click(cx.listener(move |s, _, _, cx| s.enqueue(0, usize::MAX, cx))),
        )
        .child(label(if self.offline.select == Some((id, usize::MAX)) {
            tr!(
                "Or select the first chapter in the list",
                "Или выберите первую главу в списке"
            )
        } else {
            tr!(
                "Select the last chapter in the list",
                "Выберите последнюю главу в списке"
            )
        }))
    }
}
