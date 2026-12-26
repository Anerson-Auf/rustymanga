use super::*;

impl Shell {
    pub(super) fn downloads(&self, cx: &mut Cx) -> Div {
        let d = &self.library.collection.downloads;
        let page = self
            .offline
            .start
            .min(d.saved.len().saturating_sub(1) / 20 * 20);
        let paused = self.offline.paused;
        let tools = row()
            .flex_wrap()
            .gap_1()
            .child(
                btn("archive", "Открыть CBZ, ZIP, CBR", true)
                    .on_click(cx.listener(|s, _, _, cx| s.choose_local(false, cx))),
            )
            .child(
                btn("directory", "Папка с картинками", false)
                    .on_click(cx.listener(|s, _, _, cx| s.choose_local(true, cx))),
            )
            .child(
                btn(
                    "disk",
                    format!("{} МБ из {} ГБ", d.used() >> 20, d.limit_gib),
                    false,
                )
                .bg(rgb(RAISED))
                .tooltip(|w, cx| {
                    Tooltip::new("Изменить лимит диска · 1 / 2 / 5 / 10 ГБ").build(w, cx)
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
                        "Автозагрузка выкл.".into()
                    } else {
                        format!("Вперёд на {} гл.", d.auto)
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
                btn("erase", "Удалять прочитанные", d.delete_read).on_click(cx.listener(
                    |s, _, _, cx| {
                        let d = &mut s.library.collection.downloads;
                        d.delete_read = !d.delete_read;
                        s.persist(cx)
                    },
                )),
            )
            .child(
                btn(
                    "pause",
                    if paused {
                        "Продолжить"
                    } else {
                        "Пауза после главы"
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
            .child(label(format!("В очереди · {}", self.offline.queue.len())));
        let mut rows = col().id("downloads").overflow_y_scroll().flex_1().gap_2();
        if d.saved.is_empty() {
            rows = rows.child(label(
                "Выберите «Скачать» в карточке или откройте локальный архив.",
            ))
        }
        for (i, download) in d.saved.iter().enumerate().skip(page).take(20) {
            let file = download.clone();
            let id = file.id.clone();
            let confirm = self.offline.confirm.as_ref() == Some(&id);
            rows =
                rows.child(
                    row()
                        .flex_shrink_0()
                        .rounded_lg()
                        .p_2()
                        .bg(rgb(PANEL))
                        .child(
                            col()
                                .flex_1()
                                .child(div().truncate().child(format!(
                                    "{}   ·   Гл. {}",
                                    file.seed.title, file.number
                                )))
                                .child(label(format!(
                                    "{}  ·  {:.1} МБ",
                                    file.team
                                        .team
                                        .as_deref()
                                        .unwrap_or(file.team.source.as_str()),
                                    file.bytes as f64 / 1048576.
                                ))),
                        )
                        .child(
                            btn(("read-local", i), "Читать", false)
                                .text_color(rgb(0xa7caff))
                                .on_click(
                                    cx.listener(move |s, _, _, cx| s.open_saved(file.clone(), cx)),
                                ),
                        )
                        .child(
                            btn(
                                ("erase-local", i),
                                if confirm {
                                    "Точно удалить?"
                                } else {
                                    "Удалить"
                                },
                                confirm,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    if confirm {
                                        s.remove_download(&id, cx)
                                    } else {
                                        s.offline.confirm = Some(id.clone());
                                        cx.notify()
                                    }
                                },
                            )),
                        )
                        .when(confirm, |b| {
                            b.child(btn(("cancel-local", i), "Отмена", false).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.offline.confirm = None;
                                    cx.notify()
                                }),
                            ))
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
                        b.child(btn("prev-downloads", "Назад", false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.offline.start = page.saturating_sub(20);
                                cx.notify()
                            },
                        )))
                    })
                    .when(page + 20 < d.saved.len(), |b| {
                        b.child(btn("next-downloads", "Далее", false).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.offline.start = page + 20;
                                cx.notify()
                            },
                        )))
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
                "Скачать",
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
                format!("Гл. {}", book.chapters[index].number),
                false,
            )
            .bg(rgb(RAISED))
            .on_click(cx.listener(move |s, _, _, cx| s.enqueue(index, index, cx))),
        )
        .child(
            btn("download-all", "Все доступные", false)
                .bg(rgb(RAISED))
                .on_click(cx.listener(move |s, _, _, cx| s.enqueue(0, usize::MAX, cx))),
        )
        .child(label(if self.offline.select == Some((id, usize::MAX)) {
            "Или выберите первую главу в списке"
        } else {
            "Выберите последнюю главу в списке"
        }))
    }
}
