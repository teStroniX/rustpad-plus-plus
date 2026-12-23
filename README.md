# Rustpad++

[![Latest release](https://img.shields.io/github/v/release/teStroniX/rustpad-plus-plus)](https://github.com/teStroniX/rustpad-plus-plus/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

A lightweight text editor for Windows, Linux and macOS that opens very large files without making you wait. It is written in Rust with egui, needs nothing else installed, and has a Turkish and English interface.

![Rustpad++ with the folder tree, a Python file and its output in the terminal panel](docs/images/main.png)

**[Download](#download)** · [Features](#features) · [Shortcuts](#shortcuts) · [Known limitations](#known-limitations) · [Building](#building)

## Download

Get the latest version from [Releases](https://github.com/teStroniX/rustpad-plus-plus/releases/latest).

| File | For |
|---|---|
| `rustpad-plus-plus-<version>-windows-x64.zip` | 64-bit Windows 10 or 11, with an installation script |
| `rustpad.exe` | The same program alone; run it from any folder |
| `rustpad-plus-plus-<version>-linux-x64.tar.gz` | 64-bit Linux with X11 or Wayland, glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36), with an installation script |
| `rustpad-plus-plus-<version>-macos.zip` | macOS 11 or later, for Apple silicon and Intel |
| `SHA256SUMS.txt` | Checksums of the files |

### Windows

The program is not code-signed, so Windows SmartScreen may warn you the first time. You can compare the checksum before running it:

```powershell
Get-FileHash .\rustpad.exe
```

To install it for your user, extract the zip and run the script in it. It copies the program to `%USERPROFILE%\Apps\Rustpad++`, adds Rustpad++ to the Start menu and "Open with Rustpad++" to the context menu of files. It does not need administrator rights.

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

The menu text and messages follow the Windows display language; choose one yourself with `-Language tr` or `-Language en`. To update, close Rustpad++ and run the script of the new version. `-Uninstall` removes the program, the menu entries and the file types, and keeps your settings and backups.

The script also asks whether Rustpad++ should be the **default app** for text and code files; `-Default` and `-NoDefault` answer in advance. File types that you gave to another app earlier can only be changed by you, because Windows does not let programs do it: the script lists them and opens the Default apps page of Settings. You can change the choice for each type later in Rustpad++ under Settings > File types.

The same files are also available as the NuGet package `RustpadPlusPlus` in [Packages](https://github.com/teStroniX/rustpad-plus-plus/pkgs/nuget/RustpadPlusPlus). GitHub asks for an account and a token with the `read:packages` permission to download NuGet packages.

### Linux

Extract the archive and run the script in it. It installs the program to `~/.local/bin` and adds Rustpad++ to the application menu, for your user only. It also asks whether Rustpad++ should be the default app for text and code files (`--default` and `--no-default` answer in advance). Run the script of a new version to update; `--uninstall` removes everything except your settings and backups.

```sh
tar -xzf rustpad-plus-plus-*-linux-x64.tar.gz
./rustpad-plus-plus-*-linux-x64/install.sh
```

### macOS

Extract the zip and move `Rustpad++` to the Applications folder. The app is not notarized by Apple, so macOS blocks it the first time. Try to open it once, then go to System Settings > Privacy & Security and choose "Open Anyway".

To make it the default app for a file type, select a file in Finder, choose File > Get Info, select Rustpad++ under "Open with" and click "Change All".

## Features

### Large files

- The text of a 1 GB UTF-8 file appears in about a quarter of a second, and its lines are indexed in the background. The whole program then uses about 61 MB of private memory. ([Measurements](docs/PROJECT_PLAN.md))
- Large files are read from the disk as needed instead of being loaded into memory, and editing them stays fast.
- Searching, sorting, saving and other long operations run in the background, so the window keeps responding.
- Very long lines are supported; only the visible part is drawn.

### Editing

- **Multiple cursors:** add cursors above and below, select the next occurrence of the same text, or select a column with Alt+drag. Typing, pasting and line operations work at every cursor.
- **Line operations:** duplicate, delete, move, join and reverse lines; remove duplicate or empty lines; sort ascending, descending or naturally (`a2` before `a10`).
- **Text operations:** upper, lower, title and inverted case; trim leading or trailing spaces; convert between tabs and spaces; toggle comments with the syntax of the language.
- **Typing help:** automatic indentation, automatic closing of brackets and quotes, matching bracket highlighting and jumping.
- **Word suggestions** while you write code, from the open documents and the keywords of the language. Tab accepts; Ctrl+Space opens the list anywhere.
- **Macros:** record what you type, your cursor movements, searches and line operations, then replay them once, any number of times or to the end of the document. One undo takes back the whole replay.
- **Folding** closes and opens blocks with the arrows next to the line numbers.
- **Git marks** show the lines added, changed or removed since the last commit, next to the text and on the scroll bar. Git must be installed.
- **Indent guides** in a different color for each level. The block around the cursor stands out, so you can see where it starts and ends. The step is detected from the file. A toolbar button turns them on or off.
- **Bookmarks** on lines, which move with the text.
- Undo and redo for all of these, including operations on the whole document.

### Search

- Find and replace with match case, whole word, regular expression, wrap around and search in selection.
- Every match can be marked in the text, and the number of matches is shown.
- **Find in folder** lists the results by file and can follow the rules in `.gitignore`.
- Go to a line, or to a line and column.

### Log files

- **Follow** a file that is still being written: new lines appear by themselves and the view stays at the end. The document is read-only meanwhile.
- Error, warning and debug lines have their own colors.
- **Show only matching lines** hides every line that does not contain the text or regular expression you type. It works in any file and keeps up with a log you follow.

### Files, tabs and panels

- Tabs above the editor, or as a list in the sidebar; reorder them by dragging. A closed tab can be reopened.
- **Split view** with two editors side by side, also for two places in the same document.
- **Folder tree** of the folder you are working in.
- **Quick access** for the files you use often: group them in folders of your own and arrange them by dragging. It is only a list; the files stay where they are on disk.
- **Command palette** with every command and its shortcut, and a list of recent files.
- Toolbar, status bar, minimap and full screen. Click an item in the status bar to change the indentation, encoding, line endings or language.
- Rename the open file from the context menu of its tab.
- Drop files on the window to open them. A file opened from the file manager becomes a tab in the running window.

### Markdown

- **Preview** a Markdown file on its own or next to the text. Side by side, the preview follows your typing and scrolling.
- Headings, lists, task lists, tables, quotes, notes and highlighted code blocks, in the colors of the theme. Images are shown as links.
- Links to other files open in a tab, and web links open in the browser.

### CSV and JSON

- **CSV as a table**, on its own or next to the text: aligned columns, a fixed header, sorting by number, date or text, and filtering in all columns or one. The delimiter is detected. Sorting and filtering change only the view, not the file.
- **JSON as a tree**, on its own or next to the text: open and close branches, search fields and values, and copy a value or the path of a field, such as `$.orders[3].total`.
- Double-click a cell or a value to go to it in the text.

### Safety of your work

- Your session is restored at the next start: open files, cursor positions and unsaved text.
- Unsaved text is backed up while you work, so it survives a crash.
- A file is replaced only after the new content has been written completely.
- When another program changes an open file, you are asked whether to reload it or keep your version. You are also told if the file is deleted, and nothing is overwritten without asking.

### Encrypted files

![Encrypting a file listed in quick access](docs/images/encrypt.png)

- Encrypt a file with a password, then open, edit and save it like any other. `notes.txt` becomes `notes.txt.age`.
- The text is decrypted only in memory. The file, and the backups of its unsaved text, are always written encrypted.
- The original is deleted only after the encrypted copy has been read back from the disk and opened successfully.
- The format is the open [age](https://age-encryption.org) standard, so other age tools can open your files too.
- The password is remembered until the program closes and is never saved.

> **A forgotten password cannot be recovered.** Traces of the unencrypted original may also remain on the disk or in older backups. Encrypted files can be up to 256 MB.

### Comparison

![Two configuration files compared side by side](docs/images/compare.png)

- Compare two files side by side with matching lines aligned. Added (`+`), removed (`−`) and changed (`●`) lines are marked next to the line numbers and on the scroll bar, and the changed parts of a line are highlighted.
- Both sides stay editable, and the comparison follows your changes.
- Copy one difference, the selected ones or all of them from one side to the other.
- Differences in whitespace can be ignored.

### Terminal and running files

- **Built-in terminal** with tabs, in the folder of the open file or of the folder tree. Use PowerShell, Command Prompt or Git Bash on Windows, zsh, Bash, fish or PowerShell on Linux and macOS, or a command of your own. Terminals can also open in a separate window.
- **F5 runs the open file** in the terminal panel or in its own window, with the program installed for its language: Python, JavaScript, TypeScript, PowerShell, Batch (Windows), Bash, Ruby, PHP, Perl, Lua, R, Julia, Dart, Go, Java, C#, Rust, C and C++. HTML files open in the browser.
- Rust, Go and C# files that belong to a project run the project.
- The command for each file extension can be changed.

### Formatting

- Format or minify JSON, SQL, XML, HTML, CSS, SCSS, Less, JavaScript and TypeScript.
- Set the indentation, blank lines, short JSON arrays, SQL keyword case, and line breaks for SQL columns and conditions.
- Formatting on save can be turned on for the types you choose. If the content is invalid, the file is saved as it is.
- On save, trailing spaces can be removed and a final line ending added.

### Languages and encodings

- Syntax highlighting for 191 language options, detected from the file name or the first line.
- Encodings are detected on opening. A file can be reopened with another encoding or converted: UTF-8 with or without BOM, UTF-16, Windows-1250 to 1258, ISO-8859-2 and 15, KOI8-R, IBM866, Shift_JIS, EUC-JP, GB18030, Big5 and EUC-KR.
- Before saving, you are warned if the chosen encoding cannot store a character.
- Windows (CRLF), Unix (LF) and classic Mac (CR) line endings.

### Appearance and settings

- 16 themes with live preview, or follow the system: our own dark and light, Dracula, One Dark, One Light, Monokai, Nord, Tokyo Night, Catppuccin Mocha and Latte, Gruvbox and Solarized in dark and light, GitHub Dark and Light. Some colors are adjusted for readability.
- A full-screen settings page for the font, line height, ruler, cursor, whitespace marks, word wrap, defaults for new files and more. Changes apply immediately.
- **File types:** choose which types open with Rustpad++ when you double-click them. A type you turn off returns to its previous app. For types that already have an app chosen in Windows, the page opens the Windows window for choosing another one (Windows; on Linux, all text and code types are set together).
- Every shortcut can be changed.

## Shortcuts

These are the defaults; change them in Settings > Shortcuts. The command palette lists the rest.

On macOS, use ⌘ instead of Ctrl and ⌥ instead of Alt. These differ: replace ⌥⌘F, next / previous match ⌘G / ⇧⌘G, go to line ⌥⌘G, move line ⌥⇧⌘↑ / ↓, toggle comment ⌘/, full screen ⇧⌘↩, fold ⌥⌘M, suggest words ⌥Esc, next / previous tab ⌃Tab / ⌃⇧Tab. ⌥← / → moves by word, ⌘← / → to the ends of the line and ⌘↑ / ↓ to the ends of the document.

| Shortcut | Action |
|---|---|
| **General** | |
| Ctrl+Shift+P | Command palette |
| Ctrl+, | Settings |
| F11 | Full screen |
| **Files and tabs** | |
| Ctrl+N / Ctrl+O | New / open |
| Ctrl+S / Ctrl+Alt+S / Ctrl+Shift+S | Save / save as / save all |
| Ctrl+W / Ctrl+Shift+T | Close tab / reopen the closed tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Ctrl+Shift+O | Recent files |
| Ctrl+Shift+M | Markdown preview, CSV table or JSON tree |
| **Panels** | |
| Ctrl+Shift+E / Ctrl+Shift+K / Ctrl+Shift+B | Folder tree / quick access / open tabs in the sidebar |
| F8 | Go to the other half of the split view |
| **Search** | |
| Ctrl+F / Ctrl+H / Ctrl+Shift+F | Find / replace / find in folder |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+Shift+L | Show only matching lines |
| Ctrl+G | Go to line |
| Ctrl+B | Go to the matching bracket |
| Ctrl+F2 / F2 / Shift+F2 | Toggle / next / previous bookmark |
| **Editing** | |
| Ctrl+D / Ctrl+L / Ctrl+J | Duplicate / delete / join lines |
| Ctrl+Shift+↑ / ↓ | Move line |
| Ctrl+U / Ctrl+Shift+U | Lower / upper case |
| Ctrl+Q | Toggle comment |
| Ctrl+Shift+D | Also select the next occurrence |
| Ctrl+Alt+↑ / ↓ | Add a cursor above / below |
| Alt+drag | Column selection |
| Ctrl+Space | Suggest words |
| Ctrl+M | Fold / unfold the block |
| Ctrl+Shift+R / Ctrl+R | Record or stop a macro / play it |
| **Running and terminal** | |
| F5 | Run the open file |
| Shift+F5 / Ctrl+Shift+F5 | Show or hide the terminal / new terminal |
| **Comparison** | |
| Ctrl+F7 | Start / end comparison |
| F7 / Shift+F7 | Next / previous difference, or change since the last commit |
| F9 / Shift+F9 | Copy the difference to the right / left |

## Command line

`rustpad [file[:line[:column]]] [-n<line>] [-multiInst]`

If the program is already running, the file opens as a tab in the existing window. `-multiInst` opens a new window.

Settings and backups are stored in `%APPDATA%\Rustpad++` on Windows, `~/.config/rustpad-plus-plus` on Linux and `~/Library/Application Support/Rustpad++` on macOS. Set the `RUSTPAD_DATA_DIR` environment variable to use another location.

## Known limitations

- Unsaved changes in documents larger than 64 MB are not backed up and are lost in a crash. On a normal exit you are asked whether to save them.
- Files over 64 MB that are not UTF-8 are converted first when opened; this step cannot be cancelled.
- Lines longer than 16 KB are not highlighted. In files over 64 MB, long block comments may be coloured incorrectly.
- The program may crash if the disk or network share of an open large file is disconnected.
- On Linux and macOS it may also crash if another program shortens an open file larger than 64 MB.
- After sorting a very large document, bookmarks reach their places with a short delay (about 1 s for 100 MB).
- Comparison does not count line ending types (CRLF/LF) as differences and turns word wrap off. Differences inside lines longer than 4 KB are not marked. In changed blocks longer than about 4000 lines, lines are paired in order rather than by similarity.
- The CSV table and the JSON tree are for reading; editing is done in the text. JSON files over 1 GB are not shown as a tree.
- Macros are kept until the program closes. Mouse actions are not recorded.
- Git marks are not shown for documents over 64 MB.
- There are no plugins, printing or right-to-left text.

## Building

You need Rust (version in `rust-toolchain.toml`) and, on Windows, the Visual Studio C++ build tools and the Windows SDK; on macOS, the Xcode command line tools; on Linux, a C compiler.

```sh
cargo build --release -p rp-app
```

The output is in `target/release`. On Windows, `scripts\install.ps1` also installs a build of your own; `scripts/package-linux.sh` and `scripts/package-macos.sh` make the packages.

```sh
cargo test --workspace
```

| Crate | Purpose |
|---|---|
| `rp-text` | Piece tree, line index, undo, encodings, safe saving |
| `rp-search` | Document and folder search |
| `rp-ops` | Line and selection operations, formatting |
| `rp-diff` | Line and in-line differences between two documents |
| `rp-syntax` | Language detection, highlighting |
| `rp-editor` | egui editor widget |
| `rp-app` | The application |

Design decisions: [docs/PROJECT_PLAN.md](docs/PROJECT_PLAN.md). Changes in each version: [CHANGELOG.md](CHANGELOG.md).

A tag such as `v0.1.0` that matches the version in `Cargo.toml` builds, tests and publishes that version with [GitHub Actions](.github/workflows/release.yml).

## License

[MIT](LICENSE). Third-party libraries are covered by their own licenses, listed in `THIRD-PARTY-LICENSES.txt` in the download.
