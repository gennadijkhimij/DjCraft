# DjCraft — правила для агентів

Портативний переглядач DjVu на Rust, заміна WinDjView. Повні правила — [AGENTS.md](AGENTS.md); тут — головне.

- **Ніколи не панікувати на файлі.** Жодних `unwrap`/`expect`/`panic!`/індексації від даних файлу
  поза тестами; ліміти — у `crates/djcraft-core/src/limits.rs`; виклики декодера — через `djcraft_core::guard`.
- **Чистий код (clean-room).** Не читати й не копіювати код WinDjView чи DjVuLibre (GPL), навіть
  власний форк WinDjView-UA. Функції WinDjView описуємо з поведінки (див. `parity/windjview-features.toml`).
- **Шари.** `djcraft-core` і `djcraft-create` не знають про egui; UI лише в `djcraft-ui`; платформа
  (DLL, друк) — в `apps/djcraft`; усе створюване доступне й у `apps/djcraft-cli`.
- **`unsafe`** — лише Win32 у `dll_hardening.rs` і `print.rs`, з коментарями `SAFETY:`.
- **Ліцензії залежностей** — лише дозвільні (`deny.toml`); активи — з атрибуцією в `ATTRIBUTION.md`.
- **Рядки інтерфейсу** — англійською через `tl!`/`fmt`/`trn`, переклад у `i18n/uk.tsv`
  (тест `ukrainian_covers_every_ui_string` вимагає повного покриття).
- **Перед комітом:** `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`,
  при зміні залежностей — `cargo deny check`.
  Реальні файли: `DJCRAFT_SAMPLES=<тека з .djvu> cargo test -p djcraft-core`.
- **Git:** коміт/push/тег/реліз — лише з явного дозволу власника; без `Co-Authored-By` Claude.
- Мова документації й комітів — українська; ідентифікатори й рядки в коді — англійською.
