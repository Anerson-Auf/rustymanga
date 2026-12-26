use super::*;
use updates::{ApplyUpdate, UpdateProgress};

#[derive(Default)]
pub(super) enum Update {
    #[default]
    Idle,
    Checking,
    Offer(String),
    Download(UpdateProgress),
    Ready(Option<ApplyUpdate>),
    Message(String),
}

impl Shell {
    pub(super) fn start_updates(&mut self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            if let Some(text) = updates::windows::window_ready(None) {
                self.update = Update::Message(text);
                cx.notify();
                return;
            }
        }
        if updates::directory().is_ok() && std::env::var_os("RUSTYMANGA_NO_UPDATE").is_none() {
            self.check_update(false, cx);
        }
    }

    pub fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        self.update = Update::Checking;
        cx.notify();
        let task = self.runtime.spawn(updates::check(manual));
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                this.update = match result {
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
        let task = self.runtime.spawn(updates::prepare(version, progress));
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
                    Ok(Ok(apply)) => Update::Ready(Some(apply)),
                    Ok(Err(e)) => Update::Message(e),
                    Err(e) => Update::Message(e.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }
}
