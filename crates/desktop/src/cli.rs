use std::ffi::OsStr;

pub fn info(arg: Option<&OsStr>, version: &str) -> Option<String> {
    match arg?.to_str()? {
        "--version" | "-V" => Some(format!("RustyManga {version}")),
        "--help" | "-h" => Some(format!(
            "RustyManga {version}\n\nUsage: rustymanga [--compact]\n\n  --compact   Start in compact mode\n  --version   Print the version and exit\n  --help      Print this help and exit"
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_packaged_version() {
        for flag in ["--version", "-V"] {
            assert_eq!(
                info(Some(OsStr::new(flag)), "1.2.3").unwrap(),
                "RustyManga 1.2.3"
            );
        }
        for flag in ["--help", "-h"] {
            assert!(
                info(Some(OsStr::new(flag)), "1.2.3")
                    .unwrap()
                    .contains("--compact")
            );
        }
    }

    #[test]
    fn leaves_normal_startup_and_internal_modes_alone() {
        assert_eq!(info(None, "1.2.3"), None);
        for flag in [
            "--compact",
            "--apply-update",
            "--updated",
            "chrome-extension://example/",
        ] {
            assert_eq!(info(Some(OsStr::new(flag)), "1.2.3"), None);
        }
    }
}
