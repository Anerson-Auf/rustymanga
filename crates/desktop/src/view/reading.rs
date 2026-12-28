use super::*;

impl Shell {
    pub(super) fn toggle_dismissed(&mut self, item: &SearchResult, cx: &mut Cx) {
        self.menu = None;
        self.preview.dismiss();
        if self.library.dismissed(item) {
            self.library.restore_dismissed_item(item);
        } else {
            self.library
                .dismiss(item, self.editions.ids(&item.id).to_vec());
        }
        self.rebuild_list();
        if self.offset >= self.count() {
            self.offset = self.count().saturating_sub(1) / self.per_page * self.per_page;
        }
        self.refresh_covers(cx);
        self.persist(cx);
    }

    pub(super) fn reading_row(&self, i: usize, item: SearchResult, cx: &mut Cx) -> Stateful<Div> {
        let open = item.clone();
        let mut line = row()
            .id(("reading-row", i))
            .w_full()
            .h(px(90.))
            .p_2()
            .rounded_lg()
            .bg(rgb(PANEL))
            .hover(|b| b.bg(rgb(RAISED)))
            .cursor_pointer()
            .child(self.cover(&item, 49., 74.))
            .on_click(cx.listener(move |s, _, _, cx| s.show_details(open.clone(), cx)));
        let name = div()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(item.title.clone());
        if self.section == Section::Calendar {
            if let Some(ch) = self.books.openings.get(self.offset + i)
                && let Ok(date) = time::OffsetDateTime::from_unix_timestamp(ch.at)
            {
                let d = date.to_offset(time::UtcOffset::from_hms(3, 0, 0).unwrap());
                let when = format!(
                    "{:02}.{:02}.{}   {:02}:{:02}",
                    d.day(),
                    d.month() as u8,
                    d.year(),
                    d.hour(),
                    d.minute()
                );
                let volume = ch
                    .volume
                    .as_ref()
                    .map(|v| format_ui!("Vol. {v} · ", "Т. {v} · "))
                    .unwrap_or_default();
                line = line
                    .child(col().flex_1().gap_1().child(name).child(label(format_ui!(
                        "{volume}Ch. {} · {}",
                        "{volume}Гл. {} · {}",
                        ch.number,
                        ch.team
                    ))))
                    .child(label(when).text_color(rgb(0x9ec5ff)).flex_shrink_0().mr_2());
            }
        } else {
            line = line
                .child(
                    col()
                        .flex_1()
                        .gap_1()
                        .child(name)
                        .child(label(source(&item.id.source))),
                )
                .child(
                    btn(("restore", i), tr!("Show again", "Вернуть"), false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.toggle_dismissed(&item, cx)
                        },
                    )),
                );
        }
        line
    }

    fn set_reminder(&mut self, id: usize, count: usize, cx: &mut Cx) {
        self.books.reminder = None;
        self.change_work(id, cx, |work| work.set_wait(count));
        if count > 0
            && let Some(w) = self.tab().and_then(|t| self.library.work(&t.seed.id))
            && count <= w.unread
        {
            self.books.reminder = Some((id, w.unread.saturating_add(1)));
        }
        self.reset_recent();
        self.queue_account_sync(cx);
    }

    pub(super) fn reminder_options(&self, t: &Tab, cx: &mut Cx) -> Div {
        let id = t.id;
        let work = self.library.work(&t.seed.id);
        let unread = work.filter(|w| w.checked).map_or_else(
            || {
                t.book
                    .as_ref()
                    .map_or(0, |b| b.chapters.iter().filter(|c| c.accessible()).count())
            },
            |w| w.unread,
        );
        let target = work.filter(|w| w.waiting()).map(|w| w.wait_for);
        let min = unread.saturating_add(1);
        let active = self.books.reminder.filter(|(tab, _)| *tab == id);
        let mut panel = col().gap_1().flex_shrink_0();
        let mut head = row().flex_wrap().child(
            btn(
                "stock",
                target.map_or_else(
                    || tr!("Wait for chapters", "Накопить главы").to_owned(),
                    |n| format_ui!("Waiting · {unread}/{n}", "Копится · {unread}/{n}"),
                ),
                active.is_some() || target.is_some(),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.books.reminder = if active.is_some() {
                    None
                } else {
                    Some((id, target.unwrap_or(10).max(min)))
                };
                cx.notify()
            })),
        );
        if target.is_some() {
            head = head.child(
                btn("wake", tr!("Cancel reminder", "Снять ожидание"), false)
                    .on_click(cx.listener(move |s, _, _, cx| s.set_reminder(id, 0, cx))),
            );
        }
        panel = panel.child(head);
        if let Some((_, count)) = active {
            let count = count.max(min);
            let mut options = row().flex_wrap().gap_1();
            for n in [5, 10, 20, 50].into_iter().filter(|n| *n >= min) {
                options = options.child(btn(("threshold", n), n.to_string(), n == count).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.books.reminder = Some((id, n));
                        cx.notify()
                    }),
                ));
            }
            options = options
                .child(
                    btn("less", "−", false)
                        .aria_label(tr!("Fewer chapters", "Меньше глав"))
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!("Fewer chapters", "Меньше глав")).build(w, cx)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.books.reminder = Some((id, count.saturating_sub(1).max(min)));
                            cx.notify()
                        })),
                )
                .child(div().child(count.to_string()))
                .child(
                    btn("more", "+", false)
                        .aria_label(tr!("More chapters", "Больше глав"))
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!("More chapters", "Больше глав")).build(w, cx)
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.books.reminder = Some((id, count.saturating_add(1)));
                            cx.notify()
                        })),
                )
                .child(
                    btn("wait", tr!("Remind me", "Напомнить"), true)
                        .on_click(cx.listener(move |s, _, _, cx| s.set_reminder(id, count, cx))),
                );
            panel=panel.p_2().rounded_lg().bg(rgb(PANEL)).child(div().text_size(px(13.)).text_color(rgb(MUTED))
                .child(format_ui!("Hide from Continue until {count} unread chapters are available. Available now · {unread}",
                "Вернуть в «Продолжить», когда накопится {count} доступных глав. Сейчас в запасе · {unread}"))).child(options);
        }
        panel
    }
}
