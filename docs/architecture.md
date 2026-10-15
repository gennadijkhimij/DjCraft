# Архітектура DjCraft

## Шари

| Крейт | Відповідальність | Залежить від |
|---|---|---|
| `djcraft-core` | `Document`: відкриття (з лімітами), `PageMeta`, `render`, `words`, `search_page`, `links`, `outline`, `guard` | `djvu-rs` |
| `djcraft-ui` | `DjCraftApp` (вікно), `DocView` (одна вкладка), `worker` (потоки), `i18n`, `settings`, `portable` | core, egui, eframe, rfd, png |
| `djcraft-create` | `create` (зображення/PDF/DjVu → DjVu, профілі, зміст, метадані), `extract_pages` | `djvu-rs`, image, hayro |
| `djcraft` (app) | `main`: журнал, захист DLL, друк (`print.rs`), вибір рендера (wgpu → OpenGL), ресурси Windows | ui, eframe, windows-sys |
| `djcraft-cli` | `create`, `extract`, `pdf`, `info` без вікна | core, create |

## Потоки

- **UI-потік** — лише малює й реагує на ввід.
- **Пул рендеру** (2–3 потоки) — `Job::Render` (сторінка або мініатюра) і `Job::Text` (слова й
  посилання). Черга LIFO: найсвіжіший запит (сторінка на екрані) обслуговується першим; щокадру
  `Pool::retain` викидає запити для сторінок, що вже прокрутилися з екрана.
- **Окремі потоки** — відкриття файлу, пошук по документу (скасовується `AtomicBool`), експорт PNG.
- **Довгі задачі** (`Pool::task`): створення DjVu, PDF, вирізання сторінок, друк. Одна за раз;
  прогрес і кнопка «Скасувати» в рядку стану.
- **Плитки:** сторінка, більша за 4096 px на екрані, малюється з прев'ю (2048 px) і плиток 1024 px
  лише видимої частини (`Job::Tile`); кеш плиток декодера звільняється, коли сторінка зникає з екрана.
- Результати йдуть через `mpsc` (`Done`), після кожного — `request_repaint`.

## Геометрія

- `DocView` розкладає сторінки в *просторі вмісту* (точки egui ≈ 1/96 дюйма): рядки по одній або
  дві сторінки, розмір із `PageMeta::display_inches` × масштаб × 96.
- Рушій повертає прямокутники `NRect` у нормалізованих координатах *нативної* сторінки
  (0..1, верхній лівий кут). UI повертає їх на сумарний поворот (`INFO` + користувача) і масштабує на
  прямокутник сторінки — тому підсвічування й посилання не залежать від масштабу.
- Рендер замовляється в пікселях екрана (`ширина × pixels_per_point`), обмежений розміром текстури GPU.

## Безпека

Див. розділ «Безпека» в README і `AGENTS.md` §1. Ключові місця:
`crates/djcraft-core/src/limits.rs`, `djcraft_core::guard`, `apps/djcraft/src/dll_hardening.rs`,
`apps/djcraft/build.rs` (`/DEPENDENTLOADFLAG`), `apps/djcraft/src/windows_manifest.rs`.

## Налаштування

`settings.json` у теці даних (`portable::data_dir`): портативна `DjCraftData` або `%APPDATA%\DjCraft`.
Атомарний запис (тимчасовий файл + перейменування); пошкоджений файл → типові значення.
Поруч — `djcraft.log` і `djcraft.old.log`.
