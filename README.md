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

Later versions can be installed from inside the program: see [Updates](#updates).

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
- **Encode and convert** the selected text with Edit > Encode and convert. Nothing leaves your computer, so it is safe for keys and tokens:
  - Base64 and URL encoding, in both directions. Base64 with the URL-safe alphabet, without padding or split into lines is also decoded.
  - Unix time to a UTC date and back. Seconds, milliseconds, microseconds and nanoseconds are recognized by their size; a date without a time zone counts as UTC.
  - The contents of a JWT in a new tab, with its expiry date. Put the cursor on the token or select it. The signature is not checked.
  - The SHA-256 of the text, and a random GUID at every cursor.
- **Typing help:** automatic indentation, automatic closing of brackets and quotes, matching bracket highlighting and jumping.
- **Indent guides** in a different color for each level. The block around the cursor stands out, so you can see where it starts and ends. The step is detected from the file. A toolbar button turns them on or off.
- **Bookmarks** on lines, which move with the text.
- Undo and redo for all of these, including operations on the whole document.

### Code folding

![Two folded blocks in a TypeScript file](docs/images/folding.png)

- Point at the line numbers and an arrow appears next to every line that opens a block. Click it to close or open the block, or press Ctrl+M with the cursor inside.
- A closed block leaves a small `···` box behind; click it to open the block again.
- View > Folding closes or opens all blocks at once.
- Blocks are found from the indentation, so folding works in every language.

### Word suggestions

![Suggestions for the letters tot in a TypeScript file](docs/images/completion.png)

- After two letters, a list of matching words appears while you write code. The words come from the open documents and the keywords of the language.
- Tab accepts the suggestion, ↑ and ↓ choose another one, and Esc closes the list.
- Ctrl+Space opens the list anywhere, also in plain text. The automatic list can be turned off in the settings.

### Snippets

![A SELECT query made from the letters sel, with the first field selected](docs/images/snippets.png)

- Type a short name such as `sel` in a SQL file and press Tab: it becomes a ready-made `SELECT` query. Tab goes to the next field to fill in, Shift+Tab goes back, and Esc ends it.
- Fields that repeat, such as the counter of a `for` loop, are typed together.
- There are ready-made snippets for SQL, C#, JavaScript, TypeScript, Python, Rust, Go, Java, PowerShell, Bash, HTML, CSS and Markdown. Edit > Insert snippet lists the ones for the current language.
- Add your own under Settings > Snippets, for one language or for all. To start from existing text, select it and choose Edit > Edit snippets. Your snippet replaces a ready-made one with the same name.

### Macros

![A macro that has changed three lines, and the list for repeating it](docs/images/macro.png)

Record a change once and let Rustpad++ repeat it. For example, to put `python ` in front of every line:

1. Press Ctrl+Shift+R to start recording.
2. Type `python `, then press ↓ and Home to go to the start of the next line.
3. Press Ctrl+Shift+R to stop.
4. Press Ctrl+R to play it once, or choose Tools > Macro > Repeat macro to play it any number of times or to the end of the document.

Typing, cursor movements, searches and line operations are recorded. One undo takes back the whole replay, however many times it ran.

### Git

![The Git panel with a commit message, staged changes and changed files](docs/images/git-panel.png)

Press Ctrl+Shift+G, or click the branch name in the status bar, to work with the repository of the open file or folder.

- **Commit:** write a message and press Ctrl+Enter. Add only the files you choose with `+`; if you choose none, all changes are committed.
- **Push and pull** with one button each. The arrows show how many commits are waiting on either side. Open documents are refreshed after a pull.
- **Branches:** click the branch name to switch, or type a new name to create one. A new branch is published with one button.
- **Conflicts** are listed separately. Fix the file in the editor and mark it as resolved, take one side from its context menu, or abort the whole operation.
- Discard the changes in a file, stash and restore changes, undo the last commit that you have not pushed, or create a repository.
- Your own Git runs the commands, so your sign-in, SSH keys, hooks and settings apply. Errors are shown in the panel as Git reports them.

### Git history

![The history of a repository, with an old version of a file next to the next one](docs/images/history.png)

- The History tab of the Git panel lists the commits. Click one to see its files, and click a file to see what the commit changed, side by side.
- Choose "History of this file" from the context menu of the text to follow a single file, also through renames. Click a version to compare it with the file as it is today.
- The end of the current line shows who last changed it, when and in which commit. Its context menu opens that commit. This can be turned off in the settings.

### Git changes in the text

![The text of the last commit shown under a changed line, with a button to revert it](docs/images/git.png)

- In a file that belongs to a Git repository, the lines you changed since the last commit are marked next to the text: green for added, blue for changed, and a small red arrow where lines were removed.
- The scroll bar shows the same marks for the whole file. F7 and Shift+F7 go to the next and previous change.
- **Click a mark** to see the text of the last commit. From there you can revert the change, copy the old text or go to the next change.
- Ctrl+Alt+Z reverts the change at the cursor, or all changes in the selection. Undo brings them back.
- Ctrl+Shift+F7 compares the whole file with the last commit, side by side.
- The marks follow your typing, and disappear when you commit, also from another program.
- Git must be installed. The marks can be turned off in the settings.

### Search

- Find and replace with match case, whole word, regular expression, wrap around and search in selection.
- Every match can be marked in the text, and the number of matches is shown.
- Go to a line, or to a line and column.

### Find and replace in a folder

![Results in the sidebar, with the old text crossed out next to the new text](docs/images/search.png)

Press Ctrl+Shift+F to search the open folder, or Ctrl+Shift+H to replace in it.

- **Results appear while you type.** Searching 26,000 files (610 MB) takes under half a second on our test computer.
- **Open documents are searched as you see them**, including unsaved text, and the results follow your editing.
- **Every change is shown before it is made:** the old text crossed out, the new text next to it. Take a match or a file off the list to leave it as it is.
- Replace one match, one file or everything. Regular expression groups (`$1`) work in the new text, and upper and lower case can be kept.
- **Undo the whole replace** with one button in the panel, also in files that are not open.
- A file that changed after the search is left alone, and you are told about it.
- Limit the search with patterns such as `*.rs, src` or `!*.log`, to the open files, or to one folder from the context menu of the folder tree. The rules in `.gitignore` can be followed.
- F4 and Shift+F4 go to the next and previous result. ↑ and ↓ in the search box bring back earlier searches.

### Go to a file or a symbol

![The outline of a TypeScript file in the sidebar, and the list of files that match the letters typed](docs/images/files.png)

- **Ctrl+P** opens a file of the folder by a few letters of its name, in order: `crt` finds `cart.ts`. Type `cart.ts:20` to go to a line. With nothing typed, Enter returns to the previous file.
- **The outline** in the sidebar lists the functions, types and modules of the code, the headings of a Markdown file, or the sections of a settings file. The one around the cursor is highlighted; click another one to go to it.
- **Ctrl+Alt+O** searches in the same list. Typing `@` in the file list does the same, and `>` lists the commands.

### Log files

![A log file being followed, with errors in red and warnings in yellow](docs/images/follow.png)

**Follow a file while another program writes to it.** Turn it on from the toolbar or with View > Follow file live.

- New lines appear by themselves and the view stays at the end. Scroll up to read, and the view stays where you are.
- The document is read-only while you follow it, so your typing never mixes with the program's output.
- Error, warning and debug lines have their own colors, so problems stand out.

![Only the lines that contain the word error, with their original line numbers](docs/images/filter.png)

**Show only the lines you need** with Ctrl+Shift+L.

- Type a text and all other lines are hidden. The line numbers stay the original ones, and the number of matching lines is shown.
- Match case, whole word and regular expressions are available.
- It works in any file, and keeps up with a log you are following. The file itself does not change.

### Files, tabs and panels

- Tabs above the editor, or as a list in the sidebar; reorder them by dragging. A closed tab can be reopened.
- **Split view** with two editors side by side, also for two places in the same document.
- **Icons on the left edge** open the folder tree, search, Git, outline, quick access and open tabs. Point at one to see its name; click the active one to hide the sidebar.
- **Folder tree** of the folder you are working in.
- **Quick access** for the files you use often: group them in folders of your own and arrange them by dragging. It is only a list; the files stay where they are on disk.
- **Command palette** with every command and its shortcut, and a list of recent files.
- Toolbar, status bar, minimap and full screen. Click an item in the status bar to change the indentation, encoding, line endings or language.
- Rename the open file from the context menu of its tab.
- Drop files on the window to open them. A file opened from the file manager becomes a tab in the running window.

### Markdown

![A Markdown file next to its preview](docs/images/markdown.png)

- **Preview** a Markdown file on its own or next to the text. Side by side, the preview follows your typing and scrolling.
- Headings, lists, task lists, tables, quotes, notes and highlighted code blocks, in the colors of the theme. Images are shown as links.
- Links to other files open in a tab, and web links open in the browser.

### CSV as a table

![A CSV file as a table, sorted by total and filtered to one product](docs/images/table.png)

Open a CSV or TSV file and choose the table with the buttons above it or with Ctrl+Shift+M: on its own, or next to the text.

- Columns are aligned and the header stays in view while you scroll.
- **Sort** by clicking a header. Numbers, dates and text are each sorted correctly, including numbers such as `1.234,56`.
- **Filter** the rows by a text, in all columns or in one.
- The delimiter (comma, semicolon, tab or `|`) is detected, and can be changed from the menu.
- Copy a cell or a row, or double-click a cell to go to it in the text.

Sorting and filtering change only the view; the file stays as it is.

### JSON as a tree

![A JSON file as a tree of fields and values](docs/images/tree.png)

Open a JSON file and choose the tree with the same buttons or with Ctrl+Shift+M: on its own, or next to the text.

- Open and close branches, one at a time or all together. Every object and list shows how many items it has.
- **Search** in field names and values.
- **Copy the path** of a field, such as `$.orders[1].customer.city`, or copy its value.
- Double-click a value to go to it in the text. Open branches stay open while you edit.
- Comments, trailing commas and files with one JSON value per line are accepted. If there is an error, its line is shown and the tree is drawn up to that point.

### HTTP client

![Four requests with their results, and the tests of the selected one](docs/images/http.png)

Send HTTP requests and test the answers without leaving the editor. Choose **Tools > HTTP client > New HTTP request**, or open a `.http` or `.rest` file and choose the request view with the same buttons or with Ctrl+Shift+M.

- **A form for each request**: method, URL, query parameters, authorization, headers and body. Ctrl+Enter sends it.
- **Requests are plain text.** The form edits the `.http` file, so requests can be kept in Git, compared and shared. In the text, F5 sends the request at the caret.
- **The answer** shows the status, time, size, headers and the body, with JSON laid out and coloured. Copy it or open it in a new tab.
- **Tests** check the status, the time, a header, the text or a JSON field of the answer.
- **Run all requests** of a file in order and see which ones passed. It starts without the cookies and values of earlier runs.
- **Use an answer in the next request**: save a field such as a token as a variable. Cookies are kept too. Both stay in memory and are gone when the tab closes.
- **Environments** such as `dev` and `test` are read from `http-client.env.json` next to the file. Keep secrets in `http-client.private.env.json` and leave that file out of Git.
- **Copy as cURL** to use the request in a terminal.

```http
@host = https://example.com

### Sign in
# @test status == 200
# @set token = body.token
POST {{host}}/login
Content-Type: application/json

{"user": "ada", "password": "{{password}}"}

### List orders
# @test time < 500
# @test header Content-Type contains json
# @test body.items.length > 0
# @test body.items[0].id exists
GET {{host}}/orders?page=1
Authorization: Bearer {{token}}
```

Tests compare with `==`, `!=`, `<`, `<=`, `>`, `>=`, `contains`, `matches` (a regular expression) and `exists`. `{{$guid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}` and `{{$randomInt 1 100}}` give a new value each time. A line such as `< ./file.json` in the body sends the contents of a file, and `# @no-redirect`, `# @insecure` and `# @timeout 10` set the options of a request.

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

### Updates

![The update window with the notes of the new version](docs/images/update.png)

- Once a day, Rustpad++ asks GitHub whether there is a new version, and shows it in the status bar. Apart from the Git commands and HTTP requests you start yourself, this is the only time the program connects to the internet, and it sends nothing about you or your files. Turn it off under Settings > General.
- On Windows, one click downloads and installs the new version. The download is checked against the SHA-256 checksum published with the release. Your open files and unsaved text come back after the restart.
- On Linux and macOS, the button opens the release page.
- Tools > Check for updates asks right away.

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
| Ctrl+P | Go to a file of the folder |
| Ctrl+Shift+O | Recent files |
| Ctrl+Shift+M | Markdown preview, CSV table, JSON tree or HTTP request |
| **Panels** | |
| Ctrl+Shift+E / Ctrl+Shift+K / Ctrl+Shift+B | Folder tree / quick access / open tabs in the sidebar |
| F8 | Go to the other half of the split view |
| **Search** | |
| Ctrl+F / Ctrl+H | Find / replace |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+Shift+F / Ctrl+Shift+H | Find / replace in the folder |
| F4 / Shift+F4 | Next / previous result in the folder |
| Ctrl+Shift+L | Show only matching lines |
| Ctrl+G | Go to line |
| Ctrl+Alt+O | Go to a function, type or heading |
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
| **Comparison and Git** | |
| Ctrl+Shift+G | Git panel (no default shortcut on macOS) |
| Ctrl+F7 | Start / end comparison |
| Ctrl+Shift+F7 | Compare with the last commit |
| Ctrl+Alt+Z | Revert the Git change at the cursor |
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
- The HTTP client does not run scripts written for other programs, and does not support WebSocket, gRPC or client certificates. It shows the first 50 MB of an answer. It needs `curl`, which Windows and macOS include.
- Macros are kept until the program closes. Mouse actions are not recorded.
- The Git panel does not clone repositories, force a push or add part of a file to a commit; use the terminal for these. Git 2.26 or later is needed.
- Git marks are not shown for documents over 64 MB, and the author of a line for documents over 4 MB.
- Snippets are not expanded while a macro is recorded.
- An update does not change the "Open with" menu entries; run the install script of the new version if its notes ask for it.
- Find in folder lists the first 50,000 matches. Files with encodings that cannot be written back exactly are not changed by a replace. A replace that touches more than 256 MB of files that are not open, or one such file over 64 MB, cannot be undone.
- The outline is made for documents up to 8 MB, in the languages whose definitions mark functions and types.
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
| `rp-search` | Search and replace in documents and folders |
| `rp-ops` | Line and selection operations, formatting |
| `rp-diff` | Line and in-line differences between two documents |
| `rp-syntax` | Language detection, highlighting, outline |
| `rp-editor` | egui editor widget |
| `rp-app` | The application |

Design decisions: [docs/PROJECT_PLAN.md](docs/PROJECT_PLAN.md). Changes in each version: [CHANGELOG.md](CHANGELOG.md).

A tag such as `v0.1.0` that matches the version in `Cargo.toml` builds, tests and publishes that version with [GitHub Actions](.github/workflows/release.yml).

## License

[MIT](LICENSE). Third-party libraries are covered by their own licenses, listed in `THIRD-PARTY-LICENSES.txt` in the download.
