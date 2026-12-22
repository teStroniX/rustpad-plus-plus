# Rustpad++

A lightweight text editor for Windows. It keeps the habits you know from Notepad++ and opens very large files without making you wait. Written in Rust with egui.

Rustpad++ is an independent project. It is not affiliated with or endorsed by Notepad++.

## Features

- Tabs above the editor or as a list in the sidebar, toolbar, split view, folder tree, command palette, Turkish and English interface
- 16 themes with live preview: our own dark and light, Dracula, One Dark, One Light, Monokai, Nord, Tokyo Night, Catppuccin Mocha and Latte, Gruvbox and Solarized in dark and light, GitHub Dark and Light (some colors are adjusted for readability)
- Multiple cursors, column selection, bookmarks, line operations
- Run the open file with F5 in the terminal panel or in its own console window, using the installed program for its language (Python, JavaScript, PowerShell, Go, Rust and others); the command for each extension can be changed in the settings
- Quick access panel for the files you use often, with folders and drag and drop; the files stay where they are on disk
- Password-encrypted files in the open [age](https://age-encryption.org) format: open, edit and save them without writing plain text to disk, including backups. A forgotten password cannot be recovered
- Built-in terminal with tabs in the folder of the file or the open folder: PowerShell, Command Prompt, Git Bash or your own command; it can also open in a separate window (including Windows Terminal)
- Format or minify the document by its type: JSON, SQL, XML, HTML, CSS, SCSS, Less, JavaScript and TypeScript; indentation, SQL keyword case, line breaks and formatting on save can be set
- Full-screen settings page: font, line height, ruler, bracket closing, clean-up on save, defaults for new files and more
- Every shortcut can be changed
- Find and replace with regex support, and search in folders
- Side-by-side file comparison: aligned, editable on both sides (`+` added, `−` removed and `●` changed next to the line numbers), with copying of differences from one side to the other
- 191 language options, minimap, word wrap
- Encoding detection and conversion (UTF-8, UTF-16, Windows-1254 and others)
- Session restore and backup of unsaved text

## Building

You need Rust (version in `rust-toolchain.toml`), the Visual Studio C++ build tools and the Windows SDK.

```powershell
cargo build --release -p rp-app
```

Output: `target\release\rustpad.exe`. It is a single file and needs no installation.

```powershell
cargo test --workspace
```

## Installation

The script copies the app to `%USERPROFILE%\Apps\Rustpad++` and adds "Open with Rustpad++" to the context menu of files. The menu text and the script's messages follow the Windows display language (Turkish or English); add `-Language tr` or `-Language en` to choose it yourself. It does not need administrator rights. To update, close Rustpad++ and run it again.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\install.ps1
```

Add `-Uninstall` to remove it; settings and backups are kept.

## Usage

`rustpad.exe [file[:line[:column]]] [-n<line>] [-multiInst]`

If the app is already running, the file opens as a tab in the existing window. `-multiInst` opens a new window.

Default shortcuts; change them in Settings > Shortcuts (Ctrl+,).

| Shortcut | Action |
|---|---|
| Ctrl+Shift+P | Command palette (all commands) |
| Ctrl+F / Ctrl+H / Ctrl+Shift+F | Find / replace / find in folder |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+G | Go to line |
| Ctrl+D / Ctrl+L | Duplicate / delete line |
| Ctrl+Shift+↑ / ↓ | Move line |
| Ctrl+Q | Toggle comment |
| Ctrl+Shift+D | Also select the next occurrence |
| Ctrl+Alt+↑ / ↓ | Add a cursor above / below |
| Alt+drag | Column selection |
| F5 | Run the open file |
| Ctrl+Shift+K / Ctrl+Shift+B | Show or hide quick access / the list of open tabs in the sidebar |
| Shift+F5 / Ctrl+Shift+F5 | Show or hide the terminal / new terminal |
| Ctrl+F7 | Start / end comparison |
| F7 / Shift+F7 | Next / previous difference |
| F9 / Shift+F9 | Copy the difference to the right / left (or all differences in the selection) |
| Ctrl+F2 / F2 | Toggle bookmark / go to the next one |

Settings and backups are stored in `%APPDATA%\Rustpad++`. Set the `RUSTPAD_DATA_DIR` environment variable to use another location.

## Known limitations

- Unsaved changes in documents larger than 64 MB are not backed up and are lost in a crash. On a normal exit you are asked whether to save them.
- Files over 64 MB that are not UTF-8 are converted first when opened; this step cannot be cancelled.
- Lines longer than 16 KB are not highlighted. In files over 64 MB, long block comments may be coloured incorrectly.
- The app may crash if the disk or network share of an open large file is disconnected.
- After sorting a very large document, bookmarks reach their places with a short delay (about 1 s for 100 MB).
- Comparison does not count line ending types (CRLF/LF) as differences and turns word wrap off. Differences inside lines longer than 4 KB are not marked. In changed blocks longer than about 4000 lines, lines are paired in order rather than by similarity.
- There are no plugins, macros, printing or right-to-left text.

## Structure

| Crate | Purpose |
|---|---|
| `rp-text` | Piece tree, line index, undo, encodings, safe saving |
| `rp-search` | Document and folder search |
| `rp-ops` | Line and selection operations |
| `rp-diff` | Line and in-line differences between two documents |
| `rp-syntax` | Language detection, highlighting |
| `rp-editor` | egui editor widget |
| `rp-app` | The application |

Design decisions: [docs/PROJECT_PLAN.md](docs/PROJECT_PLAN.md)

## License

[MIT](LICENSE). Third-party libraries are covered by their own licenses.
