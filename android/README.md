# Android

RustyManga работает на устройствах ARM64 с Android 8 и новее. Откройте [последний выпуск](https://github.com/Anerson-Auf/rustymanga/releases/latest), скачайте файл с расширением `.apk` и запустите установку. При обновлении выбирайте APK с той же подписью. Удаление установленной версии стирает данные приложения.

## Чтение

Коснитесь страницы, чтобы листать вперёд. Для возврата смахните вправо. Долгое нажатие открывает панель со стрелками перехода между главами, закладкой и переключателем режима чтения.

В настройках откройте «Вход на сайтах» и выберите MangaBuff. После входа через Яндекс читалка сможет запрашивать доступные вашему аккаунту главы. Если вход начался из окна главы, приложение повторно откроет выбранный перевод.

Google открывает форму в браузере. Для входа в приложении привяжите почту к аккаунту MangaBuff и используйте пароль самого сайта. [Справка MangaBuff](https://mangabuff.ru/faq/general).

## Сборка на Windows

Для сборки понадобятся PowerShell 7.4+, Rust, JDK 17, CMake, Ninja и Android SDK с Platform 35, Build Tools 34.0.0 и NDK 27.2.12479018. Укажите пути к JDK и SDK в `JAVA_HOME` и `ANDROID_HOME`.

В каталоге `android` выполните следующие команды.

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk --version 4.1.2 --locked
./build.ps1 -Jobs 2
```

Готовый файл находится в `app/build/outputs/apk/debug/app-debug.apk`. У него отладочная подпись, несовместимая с подписью релизов. Для эмулятора добавьте Rust target `x86_64-linux-android` и передайте скрипту `-Abi x86_64`.

За интерфейс отвечает Jetpack Compose. Скрипт сборки компилирует общее ядро на Rust и создаёт привязки UniFFI. Если менялся только Kotlin, после первой сборки достаточно запустить `./gradlew.bat :app:assembleDebug`.

## Тесты

```powershell
cargo test --locked --manifest-path native/Cargo.toml -p rustymanga_mobile --lib -j 2
./gradlew.bat :app:connectedDebugAndroidTest
```

Для сетевых проверок на тестовом устройстве используйте аргументы instrumentation. Открытие глав меняет историю.

| Аргумент | Проверка |
| --- | --- |
| `live=yes` | Поиск работ участников, чтение и закладки |
| `arrows=yes` | Переходы между главами в обоих режимах |
| `account=guest` | Предложение войти для закрытой главы MangaBuff |
| `account=yes` | Отрисовка страницы после входа в MangaBuff |
| `account=next` | Смена главы, заголовка и изображения после входа |
