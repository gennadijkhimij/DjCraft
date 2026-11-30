# DjCraft

**Швидкий портативний переглядач і створювач DjVu, повністю на Rust.** Вільна заміна WinDjView:
без інсталяції, без DjVuLibre, без DLL — один `djcraft.exe` (і `djcraft-cli.exe` для командного рядка).

*A fast, portable DjVu viewer and maker written entirely in Rust — a free replacement for WinDjView.
English below.*

## Перегляд

- Відкриття DjVu: багатосторінкові (bundled), одно­сторінкові та непрямі (indirect) документи.
- Неперервне прокручування; одна сторінка або **дві поруч** (з обкладинкою окремо чи без).
- Масштаб: за шириною, сторінка повністю (кожен рядок окремо), справжній розмір, 5–1600 %,
  Ctrl+коліщатко навколо вказівника. Великі масштаби малюються плитками 1024 px — без розмиття.
- Поворот сторінок на 90°.
- Вкладки: кілька документів в одному вікні; перетягування файлів у вікно.
- Бічна панель: **мініатюри**, **зміст** (закладки NAVM), **пошук** по текстовому шару
  (кирилиця, регістр, цілі слова, фрази через кілька слів), підсвічування збігів, F3.
- Виділення тексту рамкою й копіювання; копіювання тексту всієї сторінки.
- Гіперпосилання в документі: внутрішні (на сторінки) і зовнішні (з підтвердженням).
- Історія переходів (Alt+← / Alt+→), «Перейти на сторінку» (Ctrl+G).
- **Збереження як PDF** — з невидимим текстовим шаром, змістом і посиланнями; експорт сторінки в PNG.
- **Друк** (Ctrl+P): системний діалог Windows, діапазон сторінок, копії; сторінка вписується в
  папір і повертається під його орієнтацію.
- Запам'ятовування останньої прочитаної сторінки, масштабу й повороту для кожного файлу.
- Недавні файли, світла/темна/системна тема, повноекранний режим (F11).
- Інтерфейс **українською** та англійською. Автоматично: мова Windows, а якщо вона англійська —
  регіональний формат (англійська Windows з українським форматом → українська).

## Оформлення

Світла й темна теми з фіолетовим акцентом за макетами [docs/design](docs/design/README.md): головний екран
з навігацією (Головна, Нещодавні, Закладки, Налаштування) і картками нещодавніх документів, компактний
тулбар з контурними іконками, рядок стану з перемикачами «одна сторінка / розворот / бічна панель».
**Закладки** (Ctrl+D) позначають сторінки й зберігаються в налаштуваннях, файл не змінюється.

## Створення DjVu

**Файл → Створити DjVu…** (Ctrl+N) або `djcraft-cli create`:

- джерела: скани й фото (PNG, JPEG, TIFF, BMP, GIF, WebP), **PDF** (кожна сторінка рендериться
  з вибраною роздільністю) і готові **DjVu** (об'єднання) — у будь-якому поєднанні й порядку;
- стиснення: автоматично за вмістом сторінки, чорно-біле (JB2, найменше), кольорове шарове,
  архівне, фото (IW44);
- зміст: пункт на кожен файл (зі вкладеним змістом DjVu-файлів), лише наявний, або без змісту;
- назва й автор документа (метадані);
- **Файл → Зберегти сторінки як DjVu…** — вирізати діапазон сторінок у новий файл (зміст зберігається).

```bash
djcraft-cli create -o book.djvu --profile bw --dpi 400 --title "Книга" scan*.png
djcraft-cli create -o all.djvu part1.djvu part2.pdf cover.jpg
djcraft-cli extract book.djvu -o chapter.djvu --pages 15-40
djcraft-cli pdf book.djvu -o book.pdf
djcraft-cli info book.djvu
```

## Портативність

Розпакуйте ZIP будь-куди (флешка, мережевий диск) і запустіть `djcraft.exe`. Поки поруч лежить
`portable.txt`, налаштування й журнал зберігаються в теці `DjCraftData` поряд із програмою —
у профіль користувача й реєстр нічого не пишеться. Без `portable.txt` — у `%APPDATA%\DjCraft`.

Програма зібрана зі статичним C runtime: не потрібен Visual C++ Redistributable.

## Безпека

Кожен DjVu-файл вважається недовіреним:

- декодер — [`djvu-rs`](https://github.com/matyushkin/djvu-rs) (MIT, чистий Rust, `#![deny(unsafe_code)]`), а не DjVuLibre на C++;
- ліміти: розмір файлу, кількість сторінок, площа сторінки й рендеру, глибина змісту, кількість слів і посилань;
- панік декодера перехоплюється — документ дає помилку, програма працює далі;
- непрямі документи не можуть читати файли поза своєю текою (`..\`, `C:\`, UNC, ADS відкидаються);
- пошук DLL лише в System32 (`/DEPENDENTLOADFLAG` + `SetDefaultDllDirectories`) — захист від підкладених DLL у «Завантаженнях»;
- зовнішні посилання — лише `http`, `https`, `mailto`, і тільки після підтвердження;
- маніфест `asInvoker`: програма ніколи не просить прав адміністратора;
- вхідні файли для створення (зображення, PDF, DjVu) теж обмежені за розміром і обробляються з
  перехопленням збоїв; результат пишеться у тимчасовий файл і замінює ціль лише після успіху;
- `unsafe` у коді DjCraft — лише виклики Win32 у двох модулях: `dll_hardening.rs` і `print.rs` (друк);
- перевірка залежностей `cargo deny` (ліцензії, вразливості, джерела) — у CI.

Підпис коду: [docs/CODE_SIGNING_POLICY.md](docs/CODE_SIGNING_POLICY.md) (SignPath Foundation, заявка ще не подана).

## Збирання

Потрібен Rust 1.95+.

```bash
cargo run --release -p djcraft -- book.djvu
```

Портативний ZIP для Windows:

```bash
powershell -ExecutionPolicy Bypass -File packaging/windows/package.ps1
```

На Windows GPU-рендер (wgpu) працює лише через Direct3D 12: Vulkan-драйвер Intel HD/UHD (`igvk64.dll`) обвалює процес ще до першого кадру, тож Vulkan не використовується (для діагностики — змінна `WGPU_BACKEND`, напр. `vulkan`). Якщо GPU-рендер не стартує або драйвер обвалює програму на старті (бачили з Vulkan Intel UHD, `igvk64.dll`), DjCraft сам перемикається на OpenGL: після такого падіння наступний запуск уже йде через OpenGL, і вибір запам'ятовується у `renderer.txt` у теці даних. Вручну — `DJCRAFT_RENDERER=gl` або `DJCRAFT_RENDERER=wgpu` (перевизначає все на один запуск); щоб знову спробувати wgpu, видаліть `renderer.txt`.

## Структура

| Шлях | Що там |
|---|---|
| `crates/djcraft-core` | Рушій: відкриття, рендер (і плитками), текст, пошук, посилання, зміст, PDF. Без UI. |
| `crates/djcraft-create` | Створення DjVu зі сканів, фото, PDF і DjVu; вирізання сторінок. Без UI. |
| `crates/djcraft-ui` | Оболонка на egui: вікно, вкладки, перегляд, панелі, i18n, портативний режим. |
| `apps/djcraft` | `djcraft.exe`: ресурси Windows, маніфест, захист DLL, друк, журнал. |
| `apps/djcraft-cli` | `djcraft-cli.exe`: створення, вирізання, PDF, інформація — без вікна. |
| `packaging/windows` | Портативний ZIP і підпис. |
| `parity/` | Перелік функцій WinDjView і стан їх реалізації. |
| `docs/` | Архітектура й розробка. |

Підходи (шари, портативний режим, i18n-каталоги TSV, ресурси exe, пакування, cargo-deny) взято з
[PdfCraft](https://github.com/storytold/pdfcraft).

## Ліцензія

MIT OR Apache-2.0, на ваш вибір. Див. [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE),
[NOTICE](NOTICE) і [ATTRIBUTION.md](ATTRIBUTION.md).

DjCraft — незалежний проєкт і не містить коду WinDjView чи DjVuLibre (GPL).

---

## English

DjCraft is a portable DjVu viewer and maker: one `djcraft.exe`, no installer, no DjVuLibre.
It creates DjVu files from scans, photos, PDF and other DjVu files (GUI: File → Create DjVu, or
`djcraft-cli create`), saves documents as PDF with text, outline and links, and prints. It opens bundled,
single-page and indirect DjVu documents; shows them continuously or two pages side by side; zooms
(fit width, fit page, 10–1600 %, Ctrl+wheel), rotates, has tabs, thumbnails, the outline, full-text
search with highlights, text selection and copy, document hyperlinks, history, PNG export and
per-file reading positions. The UI is in Ukrainian and English.

With `portable.txt` next to the exe, settings live in `DjCraftData` beside it; otherwise in
`%APPDATA%\DjCraft`. Decoding uses the pure-Rust, MIT-licensed `djvu-rs`; every file is treated as
hostile (limits, panic isolation, confined indirect components, hardened DLL search).

Build: `cargo run --release -p djcraft -- file.djvu`. Licence: MIT OR Apache-2.0.
