use super::*;
use crate::connection::SITES;
impl Shell {
    pub(super) fn sites(&self, cx: &mut Cx) -> Stateful<Div> {
        let c = &self.connection;
        let mut page = col()
            .id("sources-list")
            .flex_1()
            .overflow_y_scroll()
            .gap_2();
        page = page.child(
            row()
                .justify_between()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(20.))
                        .child("Источники"),
                )
                .child(
                    btn(
                        "health",
                        if c.monitor.is_some() {
                            "Проверяем…"
                        } else {
                            "Проверить каталоги"
                        },
                        false,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.probe_sites(cx))),
                ),
        );
        let pairing = &c.pairing;
        let mut controls = row().flex_wrap();
        if pairing.address().is_some() {
            controls = controls
                .child(
                    btn("phone-code", "QR для телефона", true)
                        .on_click(cx.listener(|s, _, _, cx| s.open_pairing(true, cx))),
                )
                .child(
                    btn("phone-off", "Отключить телефон", false)
                        .on_click(cx.listener(|s, _, _, cx| s.forget_link(false, cx))),
                );
        } else {
            controls = controls.child(
                btn("phone-start", "Подключить по QR", true)
                    .on_click(cx.listener(|s, _, _, cx| s.open_pairing(true, cx))),
            );
        }
        if pairing.account {
            controls = controls
                .child(
                    btn(
                        "account-sync",
                        if pairing.busy() {
                            "Синхронизация…"
                        } else {
                            "Синхронизировать"
                        },
                        false,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.account_sync(cx))),
                )
                .child(
                    btn("account-qr", "QR аккаунта", false)
                        .on_click(cx.listener(|s, _, _, cx| s.show_pairing(true, cx))),
                )
                .child(
                    btn("account-off", "Выйти", false)
                        .on_click(cx.listener(|s, _, _, cx| s.forget_link(true, cx))),
                );
        } else {
            controls = controls.child(
                btn("account-load", "Открыть ключ аккаунта", false)
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.choose_account(cx))),
            );
        }
        let mut sync = col()
            .flex_shrink_0()
            .gap_2()
            .rounded_lg()
            .bg(rgb(PANEL))
            .p_3()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child("Синхронизация библиотеки"),
            )
            .child(controls);
        if let Some(address) = pairing.address() {
            sync = sync.child(label(format!("Адрес ПК · {address}")));
        }
        if !pairing.status.is_empty() {
            sync = sync.child(label(pairing.status.clone()));
        }
        if let Some(code) = &pairing.code {
            sync = sync.child(
                row()
                    .flex_wrap()
                    .child(img(code.clone()).size(px(246.)).flex_shrink_0())
                    .child(
                        col()
                            .gap_2()
                            .child("Настройки → Синхронизация")
                            .child(label("QR открывает доступ к библиотеке. Не делитесь им."))
                            .child(btn("hide-qr", "Скрыть QR", false).bg(rgb(RAISED)).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.hide_pairing();
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }
        page = page.child(sync);
        for (i, name) in SITES.into_iter().enumerate() {
            let id = SourceId::new(name);
            let verified = self.verified.contains(&id);
            let selected = c.selected == i;
            let network = sources::network::status(if matches!(name, "mangalib" | "slashlib") {
                "cdnlibs"
            } else {
                name
            });
            let status = c
                .health
                .get(&id)
                .map_or(network.clone(), |value| format!("{value}  ·  {network}"));
            page = page.child(
                row()
                    .p_2()
                    .rounded_lg()
                    .bg(rgb(PANEL))
                    .flex_shrink_0()
                    .child(
                        col()
                            .flex_1()
                            .child(div().child(source(&id)))
                            .child(label(status)),
                    )
                    .child(
                        btn(
                            ("sign", i),
                            if verified {
                                "✓ Вход подтверждён"
                            } else {
                                "Войти"
                            },
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| s.login(id.clone(), cx))),
                    )
                    .child(
                        btn(
                            ("route", i),
                            if c.routes.contains_key(name) {
                                "Прокси ✓"
                            } else {
                                "Сеть"
                            },
                            selected,
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.connection.selected = i;
                            let text = s.connection.routes.get(name).cloned().unwrap_or_default();
                            s.connection
                                .proxy
                                .update(cx, |v, cx| v.set_value(text, w, cx));
                            s.account_status = None;
                            cx.notify()
                        })),
                    ),
            );
            if selected {
                page = page.child(
                    col()
                        .gap_2()
                        .p_3()
                        .flex_shrink_0()
                        .bg(rgb(PANEL))
                        .rounded_lg()
                        .child(label(
                            "Прокси для сайта и входа · пустое поле вернёт системные настройки",
                        ))
                        .child(
                            row()
                                .child(div().flex_1().min_w_0().child(Input::new(&c.proxy)))
                                .child(
                                    btn("save-proxy", "Сохранить", true)
                                        .on_click(cx.listener(|s, _, _, cx| s.save_proxy(cx))),
                                ),
                        )
                        .when_some(self.account_status.clone(), |b, msg| b.child(label(msg))),
                );
            }
        }
        page.child(
            label("JSON RustyManga · импорт добавляет недостающие книги и закладки")
                .flex_shrink_0(),
        )
        .child(
            row()
                .flex_shrink_0()
                .flex_wrap()
                .child(
                    btn("export", "Экспорт", false)
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| s.export_data(cx))),
                )
                .child(
                    btn("import", "Импорт", false)
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| s.import_data(cx))),
                )
                .child(
                    btn("backups", "Резервные копии ↗", false).on_click(cx.listener(
                        |s, _, _, cx| cx.reveal_path(&s.connection.path.join("library.sqlite3")),
                    )),
                ),
        )
        .child(label(self.connection.message.clone()).flex_shrink_0())
    }
}
