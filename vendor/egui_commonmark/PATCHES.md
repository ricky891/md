# Local patches to egui_commonmark 0.27.0

This is egui_commonmark 0.27.0 from crates.io, used through
`[patch.crates-io]` in md's `Cargo.toml`. Changes are marked `md patch:`.

- `src/lib.rs` (`List`): list items start a new row with `Ui::end_row`
  instead of a `"\n"` label, and nested levels are indented with space instead
  of a label of spaces. Selecting across a multi-line list item no longer
  paints a block over the next item's bullet and first letters.
- `src/lib.rs` (`newline`, imported by `src/parsers/pulldown.rs`): every
  line break between blocks (paragraphs, headings, quotes, lists) uses
  `end_row` plus an empty, unselectable text-height space instead of the
  backend's `"\n"` label, which drew a tall selection block over the start of
  the block after a tall one.
- `src/parsers/pulldown.rs` (`item_list_wrapping`): an item's first row is one
  text line tall, so bullets line up with their text and the first line is
  spaced like the others.

To update: copy the new release over `src/`, then reapply these changes.
