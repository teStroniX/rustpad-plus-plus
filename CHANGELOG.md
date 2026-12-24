# Changelog

## Unreleased

- HTTP client: build requests in a form or as text in a `.http` file, send them and see the answer
- Test answers: status, time, headers, text and JSON fields; run all requests of a file in order
- Use a value from one answer in the next requests; environments, cookies and copy as cURL
- Encode and convert the selected text: Base64, URL encoding, Unix time and dates, SHA-256
- Show the contents of a JWT in a new tab
- Insert a random GUID at every cursor

## 0.4.0

- The views of the sidebar are now icons on the left edge of the window; click one to open its view, click it again to close the sidebar
- Find in folder is now a panel in the sidebar: it searches while you type, keeps up with the documents you are editing, and shows results from unsaved text
- Replace in folder: preview every change, leave out the ones you do not want, replace one match, one file or everything, and undo it all at once
- Choose the files to search with patterns such as `*.rs, src`, or search only the open files
- Go to file: type a few letters of a name to open a file of the folder, `name:line` to go to a line
- Document outline: functions, types and headings in the sidebar, or as a list to search in
- Click a Git mark to see the text of the last commit and revert the change
- Compare a file with the last commit
- Git panel in the sidebar: stage, commit, push, pull and fetch, switch and create branches, stash, and resolve conflicts
- The status bar shows the current Git branch
- Git history: the commits of the repository or of one file; compare any version side by side
- The end of the current line shows who last changed it and in which commit
- Snippets: type a short name and press Tab to insert a template; ready-made ones for 13 languages, and your own
- Updates: tells you about a new version, and installs it on Windows when you approve; the daily check can be turned off
- Fixed: a file that Git or another program deletes and writes again at once could be reported as deleted
- Fixed: Git marks could stay outdated if the text changed at the moment of a commit

## 0.3.0

- Follow a growing log file live, with error and warning lines in color
- Show only the lines that contain the text you type
- Fold and unfold blocks of code
- Word suggestions from the open documents and the keywords of the language
- Record a macro and replay it once, many times or to the end of the document
- Table view for CSV files, with sorting and filtering
- Tree view for JSON files, with search and copying the path of a field
- Marks next to the lines changed since the last Git commit
- Colored indent guides, with the block around the cursor highlighted; turn them on or off from the toolbar, the View menu or the settings
- Markdown preview, on its own or next to the text
- Rename the open file from the context menu of its tab
- A question when another program changes the file you are looking at: reload it or keep your version
- The installation scripts can make Rustpad++ the default app for text and code files
- Settings > File types: choose which file types open with Rustpad++
- Larger and sharper toolbar icons
- Fixed: dragging the horizontal scroll bar selected text

## 0.2.0

- Runs on Linux (64-bit Intel and AMD) and macOS (Apple silicon and Intel), with packages for both
- On macOS: the usual ⌘ shortcuts and ⌥ word movement, and opening files from Finder
- The installation script adds Rustpad++ to the Start menu, so Windows search shows it by name

## 0.1.0

First public release.

- Opens a 1 GB file in about a quarter of a second
- Tabs above the editor or in the sidebar, split view, folder tree and quick access panel
- Multiple cursors, column selection, bookmarks and line operations
- Find and replace with regular expressions, and search in folders
- Editable side-by-side file comparison
- Built-in terminal, and running the open file with F5
- Formatting and minifying for JSON, SQL, XML, HTML, CSS, SCSS, Less, JavaScript and TypeScript
- Password-encrypted files in the open age format
- Highlighting for 191 language options, 16 themes and a system-following mode
- Session restore and backup of unsaved text
- Turkish and English interface
