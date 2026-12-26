# <img src="browser/icon.png" width="32" height="32" alt=""> RustyManga

A manga reader for Windows and Android with a Russian interface. Search across six catalogs, choose a translation and pick up where you left off.

[Download RustyManga](https://github.com/Anerson-Auf/rustymanga/releases/latest)

Under **Assets**, choose the file for your device.

| Platform | Filename ends in |
| --- | --- |
| Windows x64 | `-windows-x64-setup.exe` |
| Android 8 or later, ARM64 | `-android-arm64.apk` |

## Features

- Search MangaLib, SlashLib, ReManga, MangaBuff, ReadManga and Com-X by title.
- On MangaLib and SlashLib, select an author, publisher or translation team to see their other work.
- Switch translations from the chapter list. Read one page at a time or scroll through a chapter.
- Save a title to your favorites or bookmark a specific page. Your library and reading history stay on your device.

## Start reading

Open a title and choose a chapter. If it requires an account, sign in to the source from RustyManga. Access depends on your account with that site.

**Windows** — In page mode, click the left or right third of the reader to turn a page. Click the translation team above the page to switch editions. You can also [send a chapter from Chrome or Edge](docs/reading.ru.md#передача-главы-из-chrome-или-edge-на-windows).

**Android** — Tap the page to go forward, swipe right to go back or pinch to zoom. Hold the page to show the chapter controls.

[Руководство для Windows](docs/reading.ru.md) · [Руководство для Android](android/README.md)

## Windows shortcuts

| Action | Keys |
| --- | --- |
| Search the catalog | `Ctrl+F` |
| Open the command menu | `Ctrl+K` |
| Next tab | `Ctrl+Tab` |
| Close the current tab | `Ctrl+W` |
| Fit to width | `Ctrl+0` |
| Show at original size | `Ctrl+1` |
| Toggle full screen | `F11` |
| Go back | `Esc` |

## Build from source

For Windows, install the Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. Run the following command from the repository root.

```powershell
cargo run --locked -p rustymanga -j 2
```

For Android, follow the [SDK and NDK setup instructions](android/README.md#сборка-на-windows).
