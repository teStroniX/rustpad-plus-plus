# Rustpad++ Project Plan

Date: 2026-12-22

## 1. Goal

A lightweight, modern-looking text editor for Windows that offers the Notepad++ features used in everyday work and does not stall on very large files.

### Success criteria

| Criterion | Target |
|---|---|
| First screen of a 1 GB UTF-8 file appears | < 500 ms |
| Line index of a 1 GB file completes in the background | < 3 s |
| Additional private memory (private bytes) with a 1 GB file open | < 100 MB |
| From key press to buffer update in a large file | < 1 ms |
| Scrolling | 60 fps |
| Empty start | < 500 ms |
| Size of the single .exe file | < 20 MB |

These are targets; they are measured in stage 4 and reported with the actual values.

### Out of scope (v1)

Notepad++ plugin (DLL) compatibility, macro recording, LSP/autocompletion, printing, FTP, macOS/Linux packages, right-to-left text layout.

## 2. Technical decisions

| Topic | Decision | Reason | Rejected |
|---|---|---|---|
| User interface | egui/eframe 0.38 | Pure Rust, a single exe, no CPU use when idle. Makes it easy to write a custom editor widget that draws only the visible lines | **Tauri:** the webview is heavy and weak with large text. **gpui:** fast, but its API has not settled and documentation is scarce. **Slint/Iced:** a custom editor surface takes more effort |
| Rendering | glow (OpenGL) | Smaller binary and lower memory use than wgpu | wgpu; if driver problems appear, switching takes a single Cargo feature |
| Text structure | Byte-based piece tree | Edits the file without copying it. Invalid UTF-8 bytes are also preserved exactly when saving | **Rope (ropey):** loads the whole file into memory and requires valid UTF-8 |
| File reading | Into memory below 64 MB, mmap above | Large files open instantly. With small files, other programs are not blocked | mmap for everything |
| Line index | Sparse checkpoints, multi-core scan in the background | A full line table for a 1 GB file wastes memory | Storing the position of every line |
| Encoding | encoding_rs + chardetng | UTF-8, UTF-8 BOM, UTF-16 LE/BE, Windows-1254 and others | |
| Search | regex (bytes) | Guaranteed linear time; works on the buffer piece by piece and can be cancelled | PCRE: locks up on pathological patterns |
| Highlighting | syntect + two-face | Many ready-made languages, pure Rust build | **tree-sitter:** a C build for each language, large binary |

In very large files (over 64 MB), highlighting starts from the visible lines. The file is not scanned from the beginning, so long block comments may be coloured incorrectly. This is a deliberate trade-off for speed.

### Safe saving

The content is written to a temporary file in the same folder, flushed to disk, and then put in place of the original file. If the operation is interrupted, the original file is not damaged. For a file opened with mmap, the mapping is released at the moment of replacement and set up again with the new file.

## 3. Features (v1)

- **File:** tabs, drag and drop, recent files, session restore (including unsaved tabs), warning about external changes, opening from the command line
- **Editing:** undo/redo, multiple cursors, column selection, duplicate/move/delete line, toggle comment, indentation, bracket matching, upper/lower case
- **Line operations:** sorting, removing duplicates, trimming trailing spaces
- **Search:** find/replace, regex, mark all, find in folder, go to line
- **View:** dark/light theme, line numbers, word wrap, show whitespace, zoom, minimap, split view
- **Format:** encoding detection/conversion, CRLF/LF/CR
- **Extras:** command palette (Ctrl+Shift+P), bookmarks, folder tree, formatting by document type

Shortcuts are the same as in Notepad++ wherever possible. The interface languages are Turkish and English.

## 4. Architecture

```
Rustpad++/
  crates/
    rp-text/     piece tree, line index, undo, encodings, file reading/writing
    rp-search/   buffer and folder search, replacing
    rp-diff/     differences between two documents (patience anchors + Myers)
    rp-ops/      line and selection operations, format/minify by document type
    rp-syntax/   language detection, incremental highlighting
    rp-editor/   egui editor widget: drawing, cursor, selection, keyboard/mouse
    rp-app/      window, tabs, panels, settings, session
```

Dependency direction: `rp-app` → `rp-editor`, `rp-search`, `rp-ops`, `rp-diff` → `rp-text`; `rp-editor` → `rp-syntax` → `rp-text`. `rp-text`, `rp-search`, `rp-ops`, `rp-diff` and `rp-syntax` know nothing about the user interface and are tested on their own.

- A buffer snapshot (`Snapshot`) is cheap to copy. Searching, indexing and saving work on it in the background, so the interface does not freeze.
- Long tasks can be cancelled and report their progress.
- For very long lines (for example, 100 MB of JSON on a single line), only the visible column range is processed.

## 5. Stages and division of work

| Stage | Work | Who | Done when |
|---|---|---|---|
| 0 | Rust installation, workspace, git, shared interfaces (`Buffer`, `Snapshot`, `Edit`) | Lead | The workspace builds |
| 1 | `rp-text` | Agent A | Random edits give the same result as a simple model (proptest); save/open is identical byte for byte |
| 1 | `rp-search` and `rp-ops` | Agent B | Tests pass, including matches that fall on a piece boundary |
| 1 | `rp-syntax` | Agent C | The incremental result is the same as highlighting from scratch |
| 1 | `rp-app`: theme, tabs, menu, palette, panels, settings, session | Agent D | The app opens and tabs work |
| 1 | `rp-editor`: drawing, cursor, selection, keyboard/mouse | Agent E | Only visible lines are processed, command tests pass |
| 2 | Merging the branches, end-to-end integration | Lead | All tests and clippy are clean |
| 3 | Independent code review and fixes | Reviewer agent + Lead | No important findings remain |
| 4 | Performance measurement, release build | Lead | The criteria are measured and reported |

The five tasks in stage 1 run in parallel; each agent writes only to its own crate. Only the lead changes the shared interface.

## 6. Risks

| Risk | Mitigation |
|---|---|
| Data loss | Saving through a temporary file, byte-level round-trip tests, backup of unsaved content |
| Another program changes a file opened with mmap | Size/time monitoring and a warning. While the file is open, other programs may be unable to shorten it |
| Huge files that are not UTF-8 | Converted in the background to a temporary UTF-8 file; needs extra disk space |
| Old OpenGL driver or remote desktop | Option to switch to wgpu |
| The name "Rustpad++" evokes the Notepad++ trademark | Should be assessed before a public release; does not affect personal use |

## 7. Measured results (2026-12-22)

Release build, 1 GB UTF-8 file, file in the disk cache, Windows 10, 16 threads.

| Criterion | Target | Measured |
|---|---|---|
| Text appears on screen | < 500 ms | 218–232 ms |
| Line index | < 3 s | 113 ms |
| Total private memory of the app | additional < 100 MB | 61 MB (48 MB when empty) |
| Single edit | < 1 ms | median 0.004 ms, maximum 0.97 ms |
| Scrolling, worst frame (excluding the graphics card) | < 16 ms | 8.3 ms |
| Empty start, window | < 500 ms | 35 ms; first run 345 ms |
| .exe size | < 20 MB | 15.2 MB |

Saving over the same file, including the flush to disk, varied between 0.9 and 5.9 s from run to run.
