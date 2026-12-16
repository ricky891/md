<p align="center">
  <img src="https://raw.githubusercontent.com/ricky891/md/main/assets/icon.svg" width="96" alt="md icon">
</p>

<h1 align="center">md</h1>

<p align="center">
  A lightweight markdown viewer &amp; editor, written entirely in Rust.
</p>

<p align="center">
  <a href="https://github.com/ricky891/md/actions/workflows/ci.yml"><img src="https://github.com/ricky891/md/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/ricky891/md/releases/latest"><img src="https://img.shields.io/github/v/release/ricky891/md" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust" alt="Rust 1.95+">
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey" alt="Platforms: macOS and Linux">
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/ricky891/md/main/docs/split-dark.png">
    <img src="https://raw.githubusercontent.com/ricky891/md/main/docs/split-light.png" alt="md in split mode: editor on the left, live preview on the right" width="900">
  </picture>
</p>

## Features

- **View, Edit, or Split** — read rendered markdown, edit the source, or do both side by side with a live preview.
- **A calm, modern interface** — a full-height sidebar with your open documents, the outline and the folder's files; a slim header with the title, a View/Edit/Split switch, find and theme; frameless icon controls; and floating, rounded find and settings cards. On macOS the window buttons sit in the app's own header.
- **Several documents and folders** — open as many documents as you like (listed in the sidebar), or `md docs/` to browse a folder of markdown files.
- **Outline** — a clickable table of contents for the current document.
- **Images** — local PNG, JPEG, GIF, WebP and SVG images render in the preview, relative to the document. Paste an image from the clipboard into the editor and md saves it to `assets/` and inserts the link.
- **Mermaid diagrams** — flowcharts, sequence, class, state, ER, pie, Gantt, timeline, journey, mindmap, git graph, XY and quadrant charts render natively (no browser or Node.js), in light or dark to match the app, and live as you type. A diagram with a syntax error shows the error above its source. Exported HTML includes the diagrams as SVG.
- **Front matter** — YAML (`---`) and TOML (`+++`) metadata shows as a tidy table instead of stray text.
- **Export and print** — save a standalone HTML page (light and dark styles included) or, on macOS, a paginated PDF; or print through your browser.
- **Auto-save and sessions** (optional) — save automatically shortly after you stop typing, and reopen last session's documents.
- **Formatting toolbar** — one-click headings, bold, italic, strikethrough, code, links, images, lists, task lists, quotes, code blocks, tables, rules and footnotes. Buttons toggle, so pressing **B** on bold text un-bolds it.
- **Line numbers** (optional) — number the editor's lines; wrapped lines keep one number and the current line stands out.
- **Smart lists** — Enter continues a list, quote or task list (numbering included); Enter on an empty item ends the list; Tab / Shift+Tab indent and outdent.
- **Undo / redo** — document-level history; typing is grouped into natural steps and every toolbar action is its own step.
- **Find & replace** — highlights every match in both the editor and the preview, with next/previous navigation, Replace and Replace All.
- **Synced scrolling** — in Split view the preview follows the editor (and vice versa).
- **Links that work** — web links open in your browser, links to other markdown files open as another document, `#heading` links jump within the document (GitHub-style anchors).
- **Readable typography** — your system's own fonts (San Francisco and Menlo on macOS, Segoe UI and Cascadia/Consolas on Windows, your desktop font on Linux), a GitHub-style type scale, and warm neutral light and dark palettes with every text colour checked against the WCAG contrast minimum.
- **Light & dark themes** — follows the OS by default; switch in Settings or toggle with <kbd>Cmd/Ctrl</kbd>+<kbd>T</kbd>. Your choice is remembered.
- **GitHub-flavored markdown** — tables, task lists, strikethrough, footnotes, and syntax-highlighted code blocks. Common HTML (`<kbd>`, `<b>`, `<br>`, `<h1>`, `<img>`…) is rendered as GitHub would instead of showing raw tags.
- **Live reload** — picks up changes made by other programs; if you also have unsaved edits, md asks which version to keep.
- **Native feel on macOS** — real menu bar, appears in Finder's **Open With** menu (Settings ▸ **Make default** makes it the app markdown files open in), and recent files show up when you right-click the Dock icon.
- **Zoom** — <kbd>Cmd/Ctrl</kbd> + <kbd>+</kbd> / <kbd>−</kbd> / <kbd>0</kbd>, remembered between launches.
- **Web images and badges** — images from the web, such as shields.io and GitHub Actions badges, show in the preview (they can be turned off in Settings).
- **Built-in help** — a user guide covering every feature and shortcut, from **Help ▸ md Help**, the sidebar or <kbd>F1</kbd>.
- **Accessible** — works with screen readers (VoiceOver, Narrator, Orca) via AccessKit.
- **CLI first** — `md notes.md` opens a file, creating it on first save if it doesn't exist.
- **Small** — a single ~17 MB binary with no runtime dependencies. The UI is native, not a web view (PDF export on macOS uses the system's WebKit off screen).

| Viewer (light) | Find (dark) |
|---|---|
| ![View mode, light theme](https://raw.githubusercontent.com/ricky891/md/main/docs/view-light.png) | ![Find highlighting matches in split mode, dark theme](https://raw.githubusercontent.com/ricky891/md/main/docs/find-dark.png) |

| Editor with formatting toolbar | Viewer (dark) |
|---|---|
| ![Edit mode with the formatting toolbar](https://raw.githubusercontent.com/ricky891/md/main/docs/edit-light.png) | ![View mode, dark theme](https://raw.githubusercontent.com/ricky891/md/main/docs/view-dark.png) |

| Mermaid diagrams (light) | Mermaid diagrams (dark) |
|---|---|
| ![Mermaid flowchart, sequence and pie diagrams, light theme](https://raw.githubusercontent.com/ricky891/md/main/docs/diagrams-light.png) | ![The same diagrams in the dark theme](https://raw.githubusercontent.com/ricky891/md/main/docs/diagrams-dark.png) |

![Folder mode: a handbook folder with the file sidebar, front matter and a local image](https://raw.githubusercontent.com/ricky891/md/main/docs/folder-dark.png)

## Command line

![md CLI demo](https://raw.githubusercontent.com/ricky891/md/main/docs/cli.gif)

```sh
md README.md     # open a file
md notes.md      # new file — created when you first save
md docs/         # browse a folder of markdown files
md               # start with an empty document (or your last session)
```

## Install

### Download

Grab the archive for your platform from the [Releases](../../releases) page:

| Platform | Archive |
|---|---|
| macOS (Apple Silicon) | `md-<version>-aarch64-apple-darwin.tar.gz` |
| macOS (Intel) | `md-<version>-x86_64-apple-darwin.tar.gz` |
| Linux (x86_64) | `md-<version>-x86_64-unknown-linux-gnu.tar.gz` |

**macOS:** drag `md.app` into `/Applications`. The app is ad-hoc signed rather than notarized, so the first time either right-click it and choose **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/md.app
```

To use it from the terminal as well:

```sh
ln -s /Applications/md.app/Contents/MacOS/md /usr/local/bin/md
```

**Linux:** put `md` somewhere on your `PATH`. To get md in your file manager's **Open With** menu, copy `md.desktop` to `~/.local/share/applications/` and `md.png` to `~/.local/share/icons/hicolor/256x256/apps/`.

### Build from source

You need [Rust](https://rustup.rs). On Linux you also need a few system libraries:

```sh
# Debian/Ubuntu
sudo apt install libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev
```

Then use `build.sh`:

```sh
./build.sh             # release binary at target/release/md
./build.sh --app       # macOS: also build target/release/md.app
./build.sh --install   # build and install (see below)
```

`--install` puts `md.app` in `/Applications` (using `sudo` only if that folder isn't writable) and links `~/.local/bin/md` on macOS. On Linux it installs `~/.local/bin/md` along with the desktop entry and icon. Either way, md is then registered for **Open With** on markdown files.

## Keyboard shortcuts

<kbd>Cmd</kbd> on macOS, <kbd>Ctrl</kbd> elsewhere.

| Shortcut | Action |
|---|---|
| <kbd>Cmd</kbd>+<kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | View / Edit / Split mode |
| <kbd>Cmd</kbd>+<kbd>E</kbd> | Cycle modes |
| <kbd>Cmd</kbd>+<kbd>N</kbd> | New document |
| <kbd>Cmd</kbd>+<kbd>O</kbd> / <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>O</kbd> | Open file / folder… |
| <kbd>Cmd</kbd>+<kbd>S</kbd> / <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>S</kbd> | Save / Save As… |
| <kbd>Cmd</kbd>+<kbd>W</kbd> | Close document |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>]</kbd> | Next document (add <kbd>Shift</kbd> / use <kbd>[</kbd> for previous) |
| <kbd>Cmd</kbd>+<kbd>\</kbd> | Show or hide the sidebar |
| <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>E</kbd> | Export as HTML |
| <kbd>Cmd</kbd>+<kbd>P</kbd> | Print (opens a print-ready page in your browser) |
| <kbd>Cmd</kbd>+<kbd>Z</kbd> / <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>Z</kbd> | Undo / Redo |
| <kbd>Cmd</kbd>+<kbd>F</kbd> | Find |
| <kbd>Alt</kbd>+<kbd>Cmd</kbd>+<kbd>F</kbd> | Find and replace |
| <kbd>Cmd</kbd>+<kbd>G</kbd> / <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>G</kbd> | Next / previous match |
| <kbd>Cmd</kbd>+<kbd>B</kbd> / <kbd>I</kbd> | Bold / italic |
| <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>X</kbd> | Strikethrough |
| <kbd>Cmd</kbd>+<kbd>K</kbd> | Insert link |
| <kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Tab</kbd> | Indent / outdent list items |
| <kbd>Cmd</kbd>+<kbd>+</kbd> / <kbd>−</kbd> / <kbd>0</kbd> | Zoom in / out / reset |
| <kbd>Cmd</kbd>+<kbd>T</kbd> | Toggle light/dark |
| <kbd>Cmd</kbd>+<kbd>,</kbd> | Settings |
| <kbd>F1</kbd> (or <kbd>Cmd</kbd>+<kbd>?</kbd> on macOS) | Help: the built-in user guide |

You can also drag files or folders onto the window to open them, and paste images straight into the editor. In the unsaved-changes dialog, <kbd>Enter</kbd> saves, <kbd>Esc</kbd> cancels and <kbd>Cmd</kbd>+<kbd>D</kbd> discards.

Settings (<kbd>Cmd</kbd>+<kbd>,</kbd>) cover the theme, zoom, the formatting toolbar, line numbers, smart lists, synced scrolling, auto-save and reopening your last session.

## Development

```sh
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt
```

Project layout:

| Path | What |
|---|---|
| `src/main.rs` | CLI parsing, logging, startup |
| `src/app/` | The egui app: documents and commands (`mod.rs`), per-document state (`tab.rs`), rendering (`ui.rs`), find & replace, preferences, key bindings, scroll sync, link routing |
| `src/preview.rs` | What the preview shows: front matter split, diagrams, heading anchors and outline |
| `src/mermaid.rs` | Mermaid rendering: a `mermaid://` image loader backed by a background render thread, and inline SVG for export |
| `src/export.rs` | Standalone HTML export and print pages |
| `src/folder.rs` | Folder mode: the tree of markdown files |
| `src/document.rs` | The open document: text with revision tracking, dirty state, atomic saves |
| `src/history.rs` | Undo/redo with grouped typing and a memory budget |
| `src/format.rs` | Formatting toolbar and smart-list editing (pure functions) |
| `src/html.rs` | Rewrites inline/block HTML into displayable markdown for the preview |
| `src/command.rs` | The commands shared by shortcuts, toolbar and native menus |
| `src/events.rs` | Inbox for native menu clicks and OS "open file" requests |
| `src/platform/` | Platform integration; `macos/` has the menu bar, "Open With", the default-app setting and recent documents |
| `src/fonts.rs`, `src/theme.rs` | System and icon fonts; colour palettes, shapes and type scale |
| `src/watcher.rs` | Live reload when the file changes on disk |
| `tests/cli.rs` | End-to-end CLI tests |

Set `MD_LOG=debug` to log diagnostics (such as files received from Finder) to stderr.

### Regenerating the README media

The README refers to its images by full `raw.githubusercontent.com` URLs rather than relative paths, because the GitHub mobile app doesn't load relative images. Keep new images the same way.

Screenshots are captured by the app itself (built with the `screenshot` feature), so they're reproducible:

```sh
cargo build --release --features screenshot
MD_SCREENSHOT=docs/split-dark.png MD_THEME=dark MD_MODE=split \
  ./target/release/md docs/demo.md
```

`MD_THEME` is `light`, `dark` or `system`, and `MD_MODE` is `view`, `edit` or `split`. `MD_SIDEBAR=1` shows the sidebar. With the `screenshot` feature, `MD_FIND=<text>` also opens the find bar with that query.

The terminal demo is recorded with [VHS](https://github.com/charmbracelet/vhs):

```sh
./build.sh && vhs demo/cli.tape
```

### Releasing

Push a version tag, and GitHub Actions builds every platform and attaches the archives (with SHA-256 checksums) to a new release:

```sh
git tag v0.1.0
git push origin v0.1.0
```

## Acknowledgements

Mermaid diagrams are rendered by [mermaid-rs-renderer](https://github.com/1jehuang/mermaid-rs-renderer).
## License

[MIT](LICENSE)
