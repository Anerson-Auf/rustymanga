<img src="docs/readme/cover.webp" width="100%" alt="RustyManga — a white fox reading manga above the rooftops at night">

<p align="center">
  <strong>A manga reader for Windows and Android</strong><br>
  Search six catalogs, pick a translation and read page by page or scroll.
</p>

<p align="center">
  <a href="https://github.com/Anerson-Auf/rustymanga/releases/latest"><img src="docs/readme/download-en.svg" width="226" alt="Download RustyManga"></a><br>
  <sub>Windows x64 <code>setup.exe</code> &nbsp; · &nbsp; Android 8+ ARM64 <code>.apk</code></sub>
</p>

<p align="center">
  <sub><a href="README.ru.md" lang="ru">Русский</a> · <a href="docs/reading.ru.md">Windows guide (RU)</a> · <a href="android/README.md">Android guide</a></sub>
</p>

<img src="docs/readme/windows.jpg" width="100%" alt="RustyManga on Windows showing the latest chapters, new seasons and trending titles">

**Language** follows your system by default. Choose **Settings → Language** to switch between English and Russian. Titles and translations keep the language of their source.

**Search** covers MangaLib, SlashLib, ReManga, MangaBuff, ReadManga and Com-X. If one team skipped a chapter, you can switch translations in the chapter list.

**Bookmarks** take you back to a favorite panel. The reader saves your place automatically, and your library and history stay on your device.

**Offline reading on Windows** works with chapters you download ahead of time. You can also open CBZ, ZIP and CBR archives or a folder of images.

<details>
<summary><strong>Reading controls and Windows shortcuts</strong></summary>

If a chapter requires an account, sign in to the source from RustyManga. Access depends on your account with that site.

**Windows.** Click the left or right edge of a page to turn it. Click the team name above the page to switch translations. You can also [send a chapter from Chrome or Edge](docs/reading.ru.md#передача-главы-из-chrome-или-edge-на-windows).

**Android.** Tap an edge to turn pages, tap the center for controls or pinch to zoom. Swipe between recent titles on Home and tap Continue to resume reading.

| Action | Keys |
| --- | --- |
| Search the catalog | <kbd>Ctrl</kbd> + <kbd>F</kbd> |
| Open the command menu | <kbd>Ctrl</kbd> + <kbd>K</kbd> |
| Next tab | <kbd>Ctrl</kbd> + <kbd>Tab</kbd> |
| Close the current tab | <kbd>Ctrl</kbd> + <kbd>W</kbd> |
| Fit to width | <kbd>Ctrl</kbd> + <kbd>0</kbd> |
| Show at original size | <kbd>Ctrl</kbd> + <kbd>1</kbd> |
| Toggle full screen | <kbd>F11</kbd> |
| Go back | <kbd>Esc</kbd> |

</details>

<details>
<summary><strong>Build from source</strong></summary>

**Windows.** Install the Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. Run this command from the repository root.

```powershell
cargo run --locked -p rustymanga -j 2
```

**Android.** [Set up the SDK and NDK and build the APK](android/README.md#build-on-windows).

</details>

RustyManga source code is available under the [MIT license](LICENSE). Third-party libraries, artwork and content from external catalogs remain subject to their own terms.
