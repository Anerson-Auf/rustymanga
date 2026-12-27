# RustyManga for Android

[Русский](README.ru.md) · [Project overview](../README.md)

Download the ARM64 APK from the [latest release](https://github.com/Anerson-Auf/rustymanga/releases/latest). RustyManga requires Android 8 or later. To keep your library, install updates over the existing app with the same signing key. Uninstalling clears local data.

## Language and updates

**Settings → Language** offers **System default**, **English** and **Русский**. The app follows your device language by default and uses English when there is no supported language. On Android 13 and later, you can also change the app language in Android settings. Site content stays in its original language.

Use **Settings → Updates** to check for a new APK. RustyManga verifies its version, SHA-256 digest and signing certificate. Android asks you to allow installs from RustyManga the first time and to confirm each update.

## Library and reading

Choose **Settings → Reading gestures** to turn pages with the edges, tap anywhere to advance, or use swipes only. Press and hold for controls in any mode. The **Reader** tab in a title’s settings lets you override gestures or select **Use app default**.

Under **Settings → Default reading mode**, choose **Auto**, **Pages** or **Scroll**. Auto scrolls through manhwa and shows other titles one page at a time. A title’s own reader setting takes priority. Choose **Use default mode** on its **Reader** tab to follow the app setting again.

- **Home** shows recently read titles. Swipe between them, tap the cover for details or tap **Continue** to return to the saved page.
- **Catalog** shows the current sort order above the results. Choose **Last updated** for recent chapters or **Date added** for new titles. Changing the order keeps your filters.
- **Library** contains history, favorites, bookmarks, downloads and collections. Open a title and tap **Add to library** or its reading status to edit collections, labels, rating, notes and reading options.
- **New** lists updates to titles you follow.

In **Filters**, the sites under each genre and tag support that condition. Tap once to include it, twice to exclude it and a third time to clear it. **Strict** requires every condition. **Flexible** matches any supported genre and all supported tags. Exclusions still apply. A note on a result lists any conditions its site could not check.

Tap the number of translations next to a chapter to pick a team. Tap either edge of a page to turn it, the center to show controls, or pinch to zoom. Drag the slider for a preview and release to jump. After a jump of three or more pages, use **Go back** to return to your previous position.

Use **Save panel** to crop and save an image. Open **Saved panels** in the library to see it again.

Use the download arrow to save one, five or ten available chapters starting at the current chapter. **Library → Downloads** holds up to 1 GB. Chapters that require a site account are available online only.

For [sync with Windows](../crates/bridge/README.md), open **Settings → Sync**. A direct connection and a local account can work together.

## Site accounts

Open **Settings → Sign in to sites** and choose MangaBuff. After Yandex sign-in the reader can request chapters available to your account. If you started from a chapter, the reader retries the selected translation.

Google opens in your browser. To sign in within RustyManga, link an email address to your MangaBuff account and use your MangaBuff password. See the [MangaBuff FAQ](https://mangabuff.ru/faq/general).

## Build on Windows

Install PowerShell 7.4+, Rust, JDK 17, CMake, Ninja, Android SDK Platform 35, Build Tools 34.0.0 and NDK 27.2.12479018. Set `JAVA_HOME` and `ANDROID_HOME`, then run these commands from `android`.

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
./build.ps1 -Jobs 2
```

The debug APK is written to `app/build/outputs/apk/debug/app-debug.apk`. Its debug signature is incompatible with release builds. For an emulator, install the `x86_64-linux-android` Rust target and pass `-Abi x86_64`.

The build script compiles the Rust core and generates UniFFI bindings for the Jetpack Compose interface. After the first build, Kotlin-only changes need just `./gradlew.bat :app:assembleDebug` for ARM64.

## Tests

```powershell
cargo test --locked --manifest-path native/Cargo.toml -p rustymanga_mobile --lib -j 2
./gradlew.bat :app:connectedDebugAndroidTest
```

Use a test device for these optional instrumentation arguments. Opening chapters changes reading history.

| Argument | Coverage |
| --- | --- |
| `fixtureLibrary=yes` | Offline scrolling, page jumps, volume buttons and panels on an emulator |
| `download=yes` | Public chapter download and file validation on an emulator |
| `live=yes` | Contributor search, reading and bookmarks |
| `catalog=yes` | Catalog sorting, strict and flexible filters, pagination and returning from similar titles |
| `remote=yes` | ReManga search, covers and the public site |
| `arrows=yes` | Chapter navigation in both reading modes |
| `account=guest` | Sign-in prompt for a restricted MangaBuff chapter |
| `account=yes` | Page rendering after MangaBuff sign-in |
| `account=next` | Chapter, heading and page change after sign-in |
