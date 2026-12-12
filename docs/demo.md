# md

A **lightweight** markdown viewer & editor, written entirely in *Rust*.

## Features

- [x] View, edit, or split mode
- [x] Light and dark themes
- [x] Live reload when the file changes on disk
- [x] Find with highlighted matches
- [ ] ~~Bloat~~

| Shortcut | Action       |
|----------|--------------|
| `Cmd+1`  | View         |
| `Cmd+2`  | Edit         |
| `Cmd+3`  | Split        |
| `Cmd+T`  | Toggle theme |
| `Cmd+F`  | Find         |

```rust
fn main() {
    println!("Hello from md!");
}
```

> Tip: run `md notes.md` to create a new file.[^1]

[^1]: It is written on first save.
