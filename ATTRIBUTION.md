# Attribution

## Bundled into djcraft.exe

| Component | Author | Licence | Use |
|---|---|---|---|
| [djvu-rs](https://github.com/matyushkin/djvu-rs) and its `djvu-*` codec crates | Lev Matyushkin and contributors | MIT | DjVu decoding (IFF, JB2, IW44, BZZ, text, annotations) |
| [hayro](https://github.com/LaurenzV/hayro) (with hayro-syntax, hayro-interpret, vello_cpu) | Laurenz Stampfl and contributors | MIT OR Apache-2.0 | Reading PDF files when creating DjVu |
| Foxit standard fonts (embedded by hayro-interpret, from PDFium) | Foxit Software | BSD-3-Clause | Text of PDFs that do not embed their fonts |
| [image](https://github.com/image-rs/image) and its codecs (png, zune-jpeg, tiff, gif, image-webp) | image-rs contributors | MIT OR Apache-2.0 | Reading scans and photos when creating DjVu |
| [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | Volker Ströbel | (MIT OR Apache-2.0) AND IJG | JPEG images inside exported PDF. *This software is based in part on the work of the Independent JPEG Group.* |
| [egui / eframe](https://github.com/emilk/egui) | Emil Ernerfeldt and contributors | MIT OR Apache-2.0 | User interface |
| [wgpu](https://github.com/gfx-rs/wgpu), glow, winit | gfx-rs, glow and winit contributors | MIT OR Apache-2.0 | Graphics and windowing |
| [rfd](https://github.com/PolyMeilex/rfd) | Bartłomiej Maryńczak and contributors | MIT | Native file dialogs |
| [png](https://github.com/image-rs/image-png) | image-rs contributors | MIT OR Apache-2.0 | PNG export |
| [serde](https://serde.rs), serde_json | David Tolnay, Erick Tryzelaar | MIT OR Apache-2.0 | Settings file |
| [jiff](https://github.com/BurntSushi/jiff) | Andrew Gallant | Unlicense OR MIT | Local dates of recent files and bookmarks |
| [sys-locale](https://github.com/1Password/sys-locale) | 1Password | MIT OR Apache-2.0 | System language |
| [windows-sys](https://github.com/microsoft/windows-rs), windows-registry | Microsoft | MIT OR Apache-2.0 | DLL search hardening, printing (GDI), regional format |
| Ubuntu-Light font (via `epaint_default_fonts`) | Canonical / Dalton Maag | Ubuntu Font Licence 1.0 | UI text (Latin, Cyrillic) |
| Hack font (via `epaint_default_fonts`) | Source Foundry | MIT | Monospace UI text |
| emoji-icon-font (via `epaint_default_fonts`) | jslegers, Google Noto Emoji | OFL-1.1 / Apache-2.0 | Toolbar symbols |

The full dependency tree and every licence is checked by `cargo deny check` (see `deny.toml`).

## Original assets

| Path | Author | Licence |
|---|---|---|
| `assets/app-icon/djcraft.ico`, `djcraft.png`, `djcraft-document.ico` | DjCraft contributors, drawn by `assets/app-icon/make_icon.py` | MIT OR Apache-2.0 |
| `crates/djcraft-ui/src/i18n/uk.tsv` | DjCraft contributors | MIT OR Apache-2.0 |
| `crates/djcraft-ui/src/icons.rs` (outline icons drawn in code) | DjCraft contributors | MIT OR Apache-2.0 |
| `docs/design/djcraft-light.png`, `djcraft-dark.png` (design mockups) | Gennadij Khimij | MIT OR Apache-2.0 |

The UI font is Segoe UI, read from the user's Windows installation at run time; it is not shipped with DjCraft.
