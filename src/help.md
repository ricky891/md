# md Help

md is a small, fast app for reading and writing Markdown. This guide covers everything it can do. It is an ordinary md document, so you can scroll it, search it with {cmd}F, and jump around with the outline in the sidebar.

## Contents

- [Opening files](#opening-files)
- [Viewing and editing](#viewing-and-editing)
- [Writing Markdown](#writing-markdown)
- [Find and replace](#find-and-replace)
- [The sidebar](#the-sidebar)
- [Saving](#saving)
- [Images, diagrams and front matter](#images-diagrams-and-front-matter)
- [Export and print](#export-and-print)
- [Settings](#settings)
- [The command line](#the-command-line)
- [Keyboard shortcuts](#keyboard-shortcuts)

## Opening files

- **Open a file:** choose **File ▸ Open…** or press {cmd}O.
- **Open a folder:** press {shift}{cmd}O, or drop a folder on the window. Its Markdown files appear under **Folder** in the sidebar.
- **Drag and drop:** drop one or more Markdown files on the window to open them.
- **From Finder or your file manager:** right-click a Markdown file and choose **Open With ▸ md**. On macOS, **Settings ▸ Default app ▸ Make default** makes md open Markdown files when you double-click them.
- **Recent files:** on macOS, right-click md's Dock icon or use **File ▸ Open Recent**.
- **New document:** press {cmd}N or click the pencil icon at the top of the sidebar.

Each open document is listed under **Documents** in the sidebar. Click one to switch to it, or use {shift}{cmd}] and {shift}{cmd}[ to move between them. Close the current one with {cmd}W.

## Viewing and editing

md has three modes. Switch between them with the buttons at the top right, or with the keyboard:

| Mode | Shortcut | What you see |
|---|---|---|
| View | {cmd}1 | The rendered document, ready to read |
| Edit | {cmd}2 | The Markdown source |
| Split | {cmd}3 | Source on the left, live preview on the right |

{cmd}E cycles through the three. Files open in View; a new, empty document opens in Split.

In Split, the preview follows the editor as you scroll, and the other way round. You can turn this off in Settings.

**Links:** web links open in your browser, links to other Markdown files open them in md, and links like `#some-heading` jump to that heading.

## Writing Markdown

The **formatting toolbar** above the editor inserts Markdown for you: headings, bold, italic, strikethrough, code, links, images, lists, task lists, quotes, code blocks, tables, horizontal rules and footnotes. Select some text first to format it. The buttons toggle, so pressing **B** on bold text makes it plain again. When the window is narrow, the buttons that don't fit move into the **⋯** menu at the end of the toolbar.

**Smart lists:** press Enter in a list, quote or task list and md starts the next item for you, numbering included. Press Enter on an empty item to end the list. Tab and {shift}Tab indent and outdent list items.

**Undo and redo:** {cmd}Z and {shift}{cmd}Z. Typing is grouped into natural steps, and each toolbar action is its own step.

**Paste an image:** copy an image, then paste it into the editor. md saves it to an `assets` folder next to the document and inserts the link. The document must be saved first, so md knows where to put the image.

md supports GitHub-flavored Markdown: tables, task lists, strikethrough, footnotes and syntax-highlighted code blocks. Common HTML tags such as `<kbd>`, `<b>`, `<br>` and `<img>` render as they would on GitHub.

## Find and replace

- {cmd}F opens find. Every match is highlighted in both the editor and the preview.
- Enter or {cmd}G goes to the next match; {shift}Enter or {shift}{cmd}G goes to the previous one.
- {alt}{cmd}F opens find and replace. Use **Replace** for the current match or **All** for every match.
- Esc closes the find card.

## The sidebar

Show or hide the sidebar with {cmd}\\ or the sidebar icon at its top. It has three sections, and you can collapse each one by clicking its name:

- **Documents:** your open documents. A dot means unsaved changes; hover over a document to close it.
- **Outline:** the headings of the current document. Click one to jump to it.
- **Folder:** the Markdown files in the open folder. Click one to open it.

**Settings** and **Help** are at the bottom of the sidebar.

## Saving

- {cmd}S saves; {shift}{cmd}S saves under a new name. A new document asks where to save it the first time.
- A dot next to the title, or next to the document in the sidebar, means there are unsaved changes.
- If you close a document or quit with unsaved changes, md asks what to do. Enter saves, Esc cancels and {cmd}D discards the changes.
- **Auto-save** (off by default, in Settings) saves a second after you stop typing.
- **Changes made elsewhere:** if another program changes an open file, md reloads it. If you also have unsaved edits, md asks which version to keep.

## Images, diagrams and front matter

**Images:** local PNG, JPEG, GIF, WebP and SVG images display in the preview. Paths are relative to the document, for example `![Logo](images/logo.png)`.

**Web images and badges:** images from the internet show too, including README badges such as `![CI](https://github.com/you/repo/actions/workflows/ci.yml/badge.svg)` or `![License](https://img.shields.io/badge/license-MIT-blue)`. To stop md from downloading anything, turn off **Settings ▸ Web images**.

**Mermaid diagrams:** put a diagram in a code block marked `mermaid` and md draws it, in colours that match the theme:

````markdown
```mermaid
flowchart LR
    Write --> Preview --> Share
```
````

Flowcharts, sequence, class, state, ER, pie, Gantt, timeline, journey, mindmap, git graph, XY and quadrant charts are supported. If a diagram has a mistake, md shows the error above its source.

**Front matter:** YAML (between `---` lines) or TOML (between `+++` lines) at the top of a document shows as a small table instead of stray text.

## Export and print

- **Export as HTML** ({shift}{cmd}E, or the **⋯** menu next to the title) saves a standalone web page with light and dark styles, including diagrams.
- **Export as PDF** (File menu, or the **⋯** menu) saves the document as a PDF laid out like the HTML export, with page breaks for your default paper size. On Linux it opens the print-ready page in your browser instead, where you can save a PDF.
- **Print** ({cmd}P) opens a print-ready page in your browser. Print it from there, or save it as a PDF.

## Settings

Open Settings with {cmd}, or from the bottom of the sidebar.

- **Theme:** System (follow your computer), Light or Dark. {cmd}T switches between light and dark at any time.
- **Zoom:** make everything larger or smaller. {cmd}+, {cmd}− and {cmd}0 do the same from the keyboard.
- **Formatting toolbar, Line numbers, Smart lists, Sync scrolling:** turn these editor helpers on or off. Line numbers are also in **View ▸ Show Line Numbers** on macOS; a long line that wraps keeps a single number, and the number of the line you're on is brighter.
- **Auto-save:** save automatically a second after you stop typing.
- **Web images:** show images from the internet, such as badges. When off, md doesn't contact other websites.
- **Reopen last session:** when md starts without a file, reopen the documents you had open last time.
- **Default app** (macOS): make md the app Markdown files open in.

md remembers your settings, window size and zoom between launches.

## The command line

```sh
md                  # an empty document
md notes.md         # open a file (it is created when you first save)
md docs/            # open a folder
md --help           # all options
```

On macOS, `./build.sh --install` puts md in Applications and links the `md` command into `~/.local/bin`.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| {cmd}1 / {cmd}2 / {cmd}3 | View / Edit / Split |
| {cmd}E | Cycle modes |
| {cmd}N | New document |
| {cmd}O | Open a file |
| {shift}{cmd}O | Open a folder |
| {cmd}S / {shift}{cmd}S | Save / Save As |
| {cmd}W | Close the document |
| {shift}{cmd}] / {shift}{cmd}[ | Next / previous document |
| {cmd}\\ | Show or hide the sidebar |
| {shift}{cmd}E | Export as HTML |
| {cmd}P | Print |
| {cmd}Z / {shift}{cmd}Z | Undo / Redo |
| {cmd}F | Find |
| {alt}{cmd}F | Find and replace |
| {cmd}G / {shift}{cmd}G | Next / previous match |
| {cmd}B / {cmd}I | Bold / italic |
| {shift}{cmd}X | Strikethrough |
| {cmd}K | Insert a link |
| Tab / {shift}Tab | Indent / outdent a list item |
| {cmd}+ / {cmd}− / {cmd}0 | Zoom in / out / actual size |
| {cmd}T | Switch light and dark |
| {cmd}, | Settings |
| {help} | This help |

Found a problem or have an idea? Open an issue at {issues}.
