use std::{
    io::Write,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// The native tray, the window and background jobs share one UI language.
static RUSSIAN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    System,
    English,
    Russian,
}

impl Language {
    pub fn load(base: &Path) -> Self {
        match std::fs::read_to_string(base.join("language"))
            .as_deref()
            .map(str::trim)
        {
            Ok("en") => Self::English,
            Ok("ru") => Self::Russian,
            _ => Self::System,
        }
    }

    pub fn save(self, base: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(base)?;
        let mut file = tempfile::NamedTempFile::new_in(base)?;
        file.write_all(match self {
            Self::System => b"system",
            Self::English => b"en",
            Self::Russian => b"ru",
        })?;
        file.persist(base.join("language"))?;
        Ok(())
    }

    fn use_russian(self, system_id: u16) -> bool {
        match self {
            Self::System => system_id & 0x03ff == 0x19,
            Self::Russian => true,
            Self::English => false,
        }
    }

    pub fn activate(self) {
        #[cfg(windows)]
        // SAFETY: this reads the current user's UI language and takes no pointers.
        let system_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        #[cfg(not(windows))]
        let system_id = 0;
        RUSSIAN.store(self.use_russian(system_id), Ordering::Relaxed);
    }
}

pub fn russian() -> bool {
    RUSSIAN.load(Ordering::Relaxed)
}

macro_rules! tr {
    ($en:expr, $ru:expr $(,)?) => {
        if $crate::i18n::russian() { $ru } else { $en }
    };
}

// Keep both format strings compiler-checked, including named parameters.
macro_rules! format_ui {
    ($en:literal, $ru:literal $(, $arg:expr)* $(,)?) => {
        tr!(format!($en $(, $arg)*), format!($ru $(, $arg)*))
    };
}

// Only for labels supplied by the shared core. Never rewrite a saved key or a title.
pub fn metadata(label: &str) -> &str {
    if russian() {
        return label;
    }
    match label {
        "Жанр" => "Genre",
        "Тег" => "Tag",
        "Автор" => "Author",
        "Художник" => "Artist",
        "Автор и художник" => "Author and artist",
        "Издатель" => "Publisher",
        "Перевод" => "Translation",
        "Манга" => "Manga",
        "Манхва" => "Manhwa",
        "Маньхуа" => "Manhua",
        "Руманга" => "Russian manga",
        "Комикс" => "Comics",
        "Новелла" => "Novel",
        "OEL-манга" => "OEL manga",
        "Без статуса" => "No status",
        "Читаю" => "Reading",
        "В планах" => "Plan to read",
        "Прочитано" => "Finished",
        "Отложено" => "On hold",
        "Брошено" => "Dropped",
        "Продолжить" => "Continue",
        "Новое в моём списке" => "Updates in my library",
        "Свежие главы" => "Latest chapters",
        "Что почитать" => "What to read",
        "В тренде и популярное" => "Trending and popular",
        "Коллекции" => "Collections",
        "Продолжить чтение" => "Continue reading",
        "Новые главы" => "New chapters",
        "В запасе от 20 глав" => "20+ unread chapters",
        "Похожие на прочитанное" => "More like your recent reads",
        "Новинки любимых авторов" => "New from favorite authors",
        "Работы любимых переводчиков" => "From favorite translators",
        "Давно не открывали" => "Revisit",
        "Не открывали больше недели" => "Unread for over a week",
        "Осталось хотя бы 20 доступных глав" => {
            "At least 20 available chapters left"
        }
        "Из вашей библиотеки · выпуск завершён" => {
            "In your library · completed"
        }
        "Пока мало истории · популярное из обзора" => {
            "Keep reading for better picks · Popular now"
        }
        "Ещё нет запросов" => "No requests yet",
        "Ошибка сети" => "Network error",
        "Нужен вход" => "Sign in required",
        "Платный доступ" => "Payment required",
        "Доступ ограничен" => "Restricted access",
        "Страница не найдена" => "Page not found",
        "Лимит запросов" => "Rate limit reached",
        "Региональное ограничение" => "Region restricted",
        "Сайт не отвечает" => "No response",
        "Есть связь" => "Connected",
        "Ошибка ответа" => "Invalid response",
        "Есть связь через профиль" => "Connected via profile",
        "Сайт требует проверку в профиле" => {
            "Verification required in profile"
        }
        "Источник временно на паузе" => "Source temporarily paused",
        "Нет доступного перевода этой главы" => {
            "No available translation for this chapter"
        }
        _ => label,
    }
}

pub fn shelf_name(value: &str) -> &str {
    if russian() {
        return value;
    }
    match value {
        "Свежие главы" => "Latest chapters",
        "В тренде" => "Trending",
        "Новый сезон" => "New season",
        "Популярно сегодня" => "Popular today",
        "Горячие новинки" => "Hot new releases",
        _ => value,
    }
}

pub fn message(value: &str) -> String {
    if !russian() {
        if let Some(tag) = value.strip_prefix("По вашей истории · #") {
            return format!("Based on your history · #{tag}");
        }
        if let Some((note, seconds)) = value.split_once(" · пауза ") {
            return format!(
                "{} · retry in {} s",
                metadata(note),
                seconds.trim_end_matches(" с")
            );
        }
    }
    metadata(value).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_primary_language_and_overrides() {
        assert!(Language::System.use_russian(0x0419));
        assert!(Language::System.use_russian(0x0819));
        for id in [0, 0x0409, 0x0411, 0x0422] {
            assert!(!Language::System.use_russian(id));
            assert!(Language::Russian.use_russian(id));
        }
        assert!(!Language::English.use_russian(0x0419));
    }

    #[test]
    fn preference_is_local_and_survives_restart() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        assert_eq!(Language::load(base), Language::System);
        for lang in [Language::Russian, Language::English, Language::System] {
            lang.save(base).unwrap();
            assert_eq!(Language::load(base), lang);
        }
        std::fs::write(base.join("language"), "other").unwrap();
        assert_eq!(Language::load(base), Language::System);
    }
}
