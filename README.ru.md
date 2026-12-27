<img src="docs/readme/cover.webp" width="100%" alt="RustyManga — белая лиса читает мангу над крышами ночного города">

<p align="center">
  <strong>Читалка манги для Windows и Android</strong><br>
  Ищите сразу в шести каталогах, выбирайте перевод и читайте по страницам или лентой.
</p>

<p align="center">
  <a href="https://github.com/Anerson-Auf/rustymanga/releases/latest"><img src="docs/readme/download.svg" width="226" alt="Скачать RustyManga"></a><br>
  <sub>Windows x64 <code>setup.exe</code> &nbsp; · &nbsp; Android 8+ ARM64 <code>.apk</code></sub>
</p>

<p align="center">
  <sub><a href="docs/reading.ru.md">Гид по Windows</a> · <a href="android/README.ru.md">Гид по Android</a> · <a href="README.md" lang="en">English</a></sub>
</p>

<img src="docs/readme/windows.jpg" width="100%" alt="Раздел «Обзор» в RustyManga на Windows. Свежие главы, новые сезоны и популярная манга">

**Язык** по умолчанию выбирается по системе. В разделе «Настройки» → «Язык» можно выбрать русский или английский. Названия и переводы остаются на языке источника.

**Каталоги** · MangaLib, SlashLib, ReManga, MangaBuff, ReadManga и Com-X. Если нужной главы нет у одной команды, смените перевод прямо в списке глав.

**Закладки** · Сохраните страницу с любимым кадром. Место, где вы остановились, читалка запомнит сама. История и библиотека хранятся на устройстве.

**В дорогу** · На Windows можно скачать главы заранее. В «Загрузках» открываются и свои файлы — папки с картинками и архивы CBZ, ZIP или CBR.

<details>
<summary><strong>Горячие клавиши в Windows</strong></summary>

| Действие | Клавиши |
| --- | --- |
| Найти мангу | <kbd>Ctrl</kbd> + <kbd>F</kbd> |
| Открыть меню команд | <kbd>Ctrl</kbd> + <kbd>K</kbd> |
| Перейти к следующей вкладке | <kbd>Ctrl</kbd> + <kbd>Tab</kbd> |
| Закрыть вкладку | <kbd>Ctrl</kbd> + <kbd>W</kbd> |
| Вписать страницу по ширине | <kbd>Ctrl</kbd> + <kbd>0</kbd> |
| Показать в исходном размере | <kbd>Ctrl</kbd> + <kbd>1</kbd> |
| Переключить полноэкранный режим | <kbd>F11</kbd> |
| Вернуться назад | <kbd>Esc</kbd> |

</details>

<details>
<summary><strong>Сборка из исходников</strong></summary>

**Windows.** Установите Rust с toolchain MSVC, Visual Studio C++ Build Tools и Windows SDK. Запустите читалку из корня репозитория.

```powershell
cargo run --locked -p rustymanga -j 2
```

**Android.** [Как настроить SDK и NDK для сборки APK](android/README.ru.md#сборка-на-windows).

</details>

Исходный код RustyManga доступен по [лицензии MIT](LICENSE). На сторонние библиотеки, иллюстрации и материалы каталогов распространяются условия их правообладателей.
