use super::*;
use crate::connection::SITES;
impl Shell {
    fn choose_language(&mut self, language: i18n::Language, window: &mut Window, cx: &mut Cx) {
        self.language_error = language.save(&self.connection.path).is_err();
        if !self.language_error {
            self.language = language;
            language.activate();
            gpui_kit::component::set_locale(tr!("en", "ru"));
            for (field, hint) in [
                (&self.input, tr!("Search by title", "Поиск по названию")),
                (
                    &self.library_input,
                    tr!("Search my library", "Поиск в моём списке"),
                ),
                (&self.search_name, tr!("Search name", "Название поиска")),
                (&self.folder_input, tr!("New folder", "Новая папка")),
                (
                    &self.term_input,
                    tr!("Search genres and tags", "Поиск по жанрам и тегам"),
                ),
                (
                    &self.editions.input,
                    tr!("Title URL", "Ссылка на произведение"),
                ),
            ] {
                field.update(cx, |input, cx| input.set_placeholder(hint, window, cx));
            }
            self.connection.health.clear();
            self.connection.message.clear();
        }
        cx.notify();
    }

    fn language_picker(&self, cx: &mut Cx) -> Div {
        use i18n::Language::*;
        let mut line = row()
            .flex_wrap()
            .flex_shrink_0()
            .p_2()
            .rounded_lg()
            .bg(rgb(PANEL))
            .child(label(tr!("Language", "Язык")).px_2());
        for (i, (choice, name)) in [
            (System, tr!("System default", "Как в системе")),
            (English, "English"),
            (Russian, "Русский"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.language == choice;
            let title = if active {
                format!("✓ {name}")
            } else {
                name.into()
            };
            line = line.child(
                btn(("language", i), title, active)
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_language(choice, w, cx))),
            );
        }
        line.when(self.language_error, |line| {
            line.child(
                label(tr!("Couldn’t save language", "Не удалось сохранить язык"))
                    .text_color(rgb(0xffba78)),
            )
        })
    }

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
                        .child(tr!("Settings and sources", "Настройки и источники")),
                )
                .child(
                    btn(
                        "health",
                        if c.monitor.is_some() {
                            tr!("Checking…", "Проверяем…")
                        } else {
                            tr!("Check catalogs", "Проверить каталоги")
                        },
                        false,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.probe_sites(cx))),
                ),
        );
        let enabled = self.automatic_updates;
        let title = tr!("Automatic updates", "Автоматические обновления");
        page = page.child(self.language_picker(cx)).child(
            col()
                .flex_shrink_0()
                .p_2()
                .rounded_lg()
                .bg(rgb(PANEL))
                .child(
                    row()
                        .id("auto-updates")
                        .h(px(32.))
                        .px_2()
                        .rounded_md()
                        .aria_label(format!(
                            "{} · {}",
                            title,
                            if enabled {
                                tr!("On", "Вкл.")
                            } else {
                                tr!("Off", "Выкл.")
                            }
                        ))
                        .cursor_pointer()
                        .hover(|r| r.bg(rgb(RAISED)))
                        .active(|r| r.bg(rgb(0x344263)))
                        .child(
                            row()
                                .size(px(16.))
                                .flex_shrink_0()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(if enabled { ACCENT } else { 0x737b90 }))
                                .justify_center()
                                .when(enabled, |r| {
                                    r.bg(rgb(ACCENT)).text_color(rgb(BG)).child("✓")
                                }),
                        )
                        .child(title)
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_updates(cx))),
                )
                .child(
                    div()
                        .px_2()
                        .text_size(px(13.))
                        .text_color(rgb(MUTED))
                        .child(tr!(
                            "Download in the background and install on restart.",
                            "Скачивать в фоне и устанавливать при перезапуске."
                        )),
                )
                .when(self.update_setting_error, |r| {
                    r.child(
                        label(tr!(
                            "Couldn’t save this setting",
                            "Не удалось сохранить настройку"
                        ))
                        .text_color(rgb(0xffba78)),
                    )
                }),
        );
        let pairing = &c.pairing;
        let mut controls = row().flex_wrap();
        if pairing.address().is_some() {
            controls = controls
                .child(
                    btn("phone-code", tr!("Phone QR code", "QR для телефона"), true)
                        .on_click(cx.listener(|s, _, _, cx| s.open_pairing(true, cx))),
                )
                .child(
                    btn(
                        "phone-off",
                        tr!("Disconnect phone", "Отключить телефон"),
                        false,
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.forget_link(false, cx))),
                );
        } else {
            controls = controls.child(
                btn("phone-start", tr!("Pair via QR", "Подключить по QR"), true)
                    .on_click(cx.listener(|s, _, _, cx| s.open_pairing(true, cx))),
            );
        }
        if pairing.account {
            controls = controls
                .child(
                    btn(
                        "account-sync",
                        if pairing.busy() {
                            tr!("Syncing…", "Синхронизация…")
                        } else {
                            tr!("Sync now", "Синхронизировать")
                        },
                        false,
                    )
                    .bg(rgb(RAISED))
                    .on_click(cx.listener(|s, _, _, cx| s.account_sync(cx))),
                )
                .child(
                    btn("account-qr", tr!("Account QR code", "QR аккаунта"), false)
                        .on_click(cx.listener(|s, _, _, cx| s.show_pairing(true, cx))),
                )
                .child(
                    btn("account-off", tr!("Exit", "Выйти"), false)
                        .on_click(cx.listener(|s, _, _, cx| s.forget_link(true, cx))),
                );
        } else {
            controls = controls.child(
                btn(
                    "account-load",
                    tr!("Open account key", "Открыть ключ аккаунта"),
                    false,
                )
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
                    .child(tr!("Library sync", "Синхронизация библиотеки")),
            )
            .child(controls);
        if let Some(address) = pairing.address() {
            sync = sync.child(label(format_ui!(
                "PC address · {address}",
                "Адрес ПК · {address}"
            )));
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
                            .child(tr!("Settings → Sync", "Настройки → Синхронизация"))
                            .child(label(tr!(
                                "This QR code gives access to your library. Keep it private.",
                                "QR открывает доступ к библиотеке. Не делитесь им."
                            )))
                            .child(
                                btn("hide-qr", tr!("Hide QR", "Скрыть QR"), false)
                                    .bg(rgb(RAISED))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.hide_pairing();
                                        cx.notify();
                                    })),
                            ),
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
            let network = i18n::message(&network);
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
                                tr!("✓ Signed in", "✓ Вход подтверждён")
                            } else {
                                tr!("Sign in", "Войти")
                            },
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| s.login(id.clone(), cx))),
                    )
                    .child(
                        btn(
                            ("route", i),
                            if c.routes.contains_key(name) {
                                tr!("Proxy ✓", "Прокси ✓")
                            } else {
                                tr!("Network", "Сеть")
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
                        .child(label(tr!(
                            "Proxy for the site and sign-in · leave blank to use system settings",
                            "Прокси для сайта и входа · пустое поле вернёт системные настройки"
                        )))
                        .child(
                            row()
                                .child(div().flex_1().min_w_0().child(Input::new(&c.proxy)))
                                .child(
                                    btn("save-proxy", tr!("Save", "Сохранить"), true)
                                        .on_click(cx.listener(|s, _, _, cx| s.save_proxy(cx))),
                                ),
                        )
                        .when_some(self.account_status.clone(), |b, msg| b.child(label(msg))),
                );
            }
        }
        page.child(
            label(tr!(
                "RustyManga JSON · import adds missing books and bookmarks",
                "JSON RustyManga · импорт добавляет недостающие книги и закладки"
            ))
            .flex_shrink_0(),
        )
        .child(
            row()
                .flex_shrink_0()
                .flex_wrap()
                .child(
                    btn("export", tr!("Export", "Экспорт"), false)
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| s.export_data(cx))),
                )
                .child(
                    btn("import", tr!("Import", "Импорт"), false)
                        .bg(rgb(RAISED))
                        .on_click(cx.listener(|s, _, _, cx| s.import_data(cx))),
                )
                .child(
                    btn("backups", tr!("Backups ↗", "Резервные копии ↗"), false).on_click(
                        cx.listener(|s, _, _, cx| {
                            cx.reveal_path(&s.connection.path.join("library.sqlite3"))
                        }),
                    ),
                ),
        )
        .child(label(self.connection.message.clone()).flex_shrink_0())
    }
}
