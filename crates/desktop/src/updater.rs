use super::*;
use updates::{ApplyUpdate, Prepared, UpdateProgress, pending};

#[derive(Default)]
pub(super) enum Update {
    #[default]
    Idle,
    Checking,
    Offer(String),
    Download(UpdateProgress),
    Ready {
        version: String,
        apply: Option<ApplyUpdate>,
    },
    Restarting,
    Message(String),
}

impl Update {
    pub fn show_in_tab(&self, automatic: bool) -> bool {
        match self {
            Self::Idle => false,
            Self::Checking | Self::Download(_) => !automatic,
            _ => true,
        }
    }
}

impl Shell {
    pub(super) fn start_updates(&mut self, cx: &mut Context<Self>) {
        if !updates::background_enabled() {
            #[cfg(windows)]
            let _ = updates::windows::window_ready(None);
            return;
        }
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6 * 3600))
                    .await;
                if weak
                    .update(cx, |s, cx| {
                        if s.automatic_updates
                            && matches!(s.update, Update::Idle | Update::Message(_))
                        {
                            s.check_update(false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        #[cfg(windows)]
        {
            if let Some(text) = updates::windows::window_ready(None) {
                self.update = Update::Message(text);
                cx.notify();
                return;
            }
        }
        self.check_update(false, cx);
    }

    pub fn toggle_updates(&mut self, cx: &mut Cx) {
        let on = !self.automatic_updates;
        self.update_setting_error = pending::set_enabled(&self.connection.path, on).is_err();
        if !self.update_setting_error {
            self.automatic_updates = on;
            match &self.update {
                Update::Offer(version) if on => self.download(version.clone(), cx),
                Update::Idle | Update::Message(_) if on && updates::background_enabled() => {
                    self.check_update(false, cx)
                }
                Update::Ready {
                    version,
                    apply: None,
                } if !on => self.update = Update::Offer(version.clone()),
                _ => {}
            }
        }
        cx.notify();
    }

    pub fn restart_for_update(&mut self, cx: &mut Cx) {
        let Update::Ready { apply, .. } = &mut self.update else {
            return;
        };
        let apply = apply.take();
        self.update = Update::Restarting;
        let base = self.connection.path.clone();
        let task = self.runtime.spawn_blocking(move || {
            if let Some(apply) = apply {
                return apply();
            }
            #[cfg(windows)]
            return pending::launch(&base);
            #[cfg(not(windows))]
            Err("Windows only".to_string())
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = weak.update(cx, |s, cx| match result {
                Ok(()) => cx.quit(),
                Err(error) => {
                    s.update = Update::Message(error);
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        self.update = Update::Checking;
        cx.notify();
        let task = self.runtime.spawn(updates::check(manual));
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.update = match result {
                    Ok(Ok(Some(v))) if this.automatic_updates => {
                        this.download(v, cx);
                        return;
                    }
                    Ok(Ok(Some(v))) => Update::Offer(v),
                    _ if !manual => Update::Idle,
                    Ok(Ok(None)) => Update::Message(
                        tr!("You’re up to date", "Установлена последняя версия").into(),
                    ),
                    Ok(Err(e)) => Update::Message(e),
                    Err(e) => Update::Message(e.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub fn download(&mut self, version: String, cx: &mut Context<Self>) {
        let (progress, mut rx) = tokio::sync::watch::channel(UpdateProgress::Connecting);
        self.update = Update::Download(UpdateProgress::Connecting);
        cx.notify();
        let automatic = self.automatic_updates.then(|| self.connection.path.clone());
        let task = self
            .runtime
            .spawn(updates::prepare(version.clone(), progress, automatic));
        cx.spawn(async move |view, cx| {
            while rx.changed().await.is_ok() {
                let progress = *rx.borrow_and_update();
                if view
                    .update(cx, |this, cx| {
                        this.update = Update::Download(progress);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.update = match result {
                    Ok(Ok(Prepared::Manual(apply))) => Update::Ready {
                        version,
                        apply: Some(apply),
                    },
                    Ok(Ok(Prepared::Automatic(file))) if this.automatic_updates => {
                        match pending::commit(&this.connection.path, file) {
                            Ok(()) => Update::Ready {
                                version,
                                apply: None,
                            },
                            Err(e) => Update::Message(e.to_string()),
                        }
                    }
                    Ok(Ok(Prepared::Automatic(_))) => Update::Offer(version),
                    Ok(Err(e)) => Update::Message(e),
                    Err(e) => Update::Message(e.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Update, UpdateProgress};

    #[test]
    fn only_prompt_the_reader_when_the_background_download_is_ready() {
        for status in [
            Update::Checking,
            Update::Download(UpdateProgress::Verifying),
        ] {
            assert!(!status.show_in_tab(true));
            assert!(status.show_in_tab(false));
        }
        let ready = Update::Ready {
            version: "1.2.3".into(),
            apply: None,
        };
        assert!(ready.show_in_tab(true));
        assert!(!Update::Idle.show_in_tab(true));
    }
}
