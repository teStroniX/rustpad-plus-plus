//! Türkçe ve İngilizce arayüz metinleri.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

macro_rules! strings {
    ($($key:ident: $tr:literal, $en:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        // Kullanılmayan yazıyı Windows derlemesi bulur; ötekilerde yalnızca Windows'a özgü olanlar vardır.
        #[cfg_attr(not(windows), allow(dead_code))]
        pub enum T { $($key),* }

        #[cfg(test)]
        const ALL: &[T] = &[$(T::$key),*];

        impl Lang {
            fn text(self, key: T) -> &'static str {
                match (key, self) {
                    $((T::$key, Lang::Tr) => $tr, (T::$key, Lang::En) => $en,)*
                }
            }
        }
    };
}

strings! {
    // Menüler
    MenuFile: "Dosya", "File";
    MenuEdit: "Düzen", "Edit";
    MenuSearch: "Arama", "Search";
    MenuView: "Görünüm", "View";
    MenuFormat: "Biçim", "Format";
    MenuTools: "Araçlar", "Tools";
    // Alt ile açan harfler; başlıkta geçmelidir.
    KeyFile: "D", "F";
    KeyEdit: "Z", "E";
    KeySearch: "A", "S";
    KeyView: "G", "V";
    KeyFormat: "B", "O";
    KeyTools: "R", "T";
    SubLines: "Satır işlemleri", "Line operations";
    SubCase: "Büyük/küçük harf", "Convert case";
    SubBlank: "Boşluk işlemleri", "Blank operations";
    SubEncode: "Kodla ve dönüştür", "Encode and convert";
    SubCarets: "Çoklu imleç", "Multiple carets";
    SubEol: "Satır sonu", "Line ending";
    // Dosya
    New: "Yeni", "New";
    Open: "Aç…", "Open…";
    OpenFolder: "Klasör aç…", "Open folder…";
    RecentFiles: "Son dosyalar…", "Recent files…";
    ReopenClosed: "Kapatılan dosyayı yeniden aç", "Reopen closed file";
    Save: "Kaydet", "Save";
    SaveAs: "Farklı kaydet…", "Save as…";
    SaveAll: "Tümünü kaydet", "Save all";
    Revert: "Diskten yeniden yükle", "Reload from disk";
    RenameFile: "Yeniden adlandır…", "Rename…";
    RenameTitle: "Dosyayı yeniden adlandır", "Rename file";
    RenameOk: "Yeniden adlandır", "Rename";
    RenameInvalid: "Bu ad dosya adı olamaz.", "This cannot be used as a file name.";
    RenameBusy: "Dosya şu anda okunuyor ya da kaydediliyor.", "The file is being read or saved right now.";
    RenameFailed: "Ad değiştirilemedi: {0}", "Could not rename: {0}";
    CopyPath: "Dosya yolunu kopyala", "Copy file path";
    Reveal: "Gezgin'de göster", "Reveal in Explorer";
    CloseTab: "Sekmeyi kapat", "Close tab";
    CloseOthers: "Diğerlerini kapat", "Close others";
    CloseAll: "Tümünü kapat", "Close all";
    Exit: "Çıkış", "Exit";
    // Düzen
    Undo: "Geri al", "Undo";
    Redo: "Yinele", "Redo";
    Cut: "Kes", "Cut";
    Copy: "Kopyala", "Copy";
    Paste: "Yapıştır", "Paste";
    SelectAll: "Tümünü seç", "Select all";
    DuplicateLines: "Satırı çoğalt", "Duplicate line";
    DeleteLines: "Satırı sil", "Delete line";
    MoveLinesUp: "Satırı yukarı taşı", "Move line up";
    MoveLinesDown: "Satırı aşağı taşı", "Move line down";
    JoinLines: "Satırları birleştir", "Join lines";
    SortAscending: "Satırları artan sırala", "Sort lines ascending";
    SortDescending: "Satırları azalan sırala", "Sort lines descending";
    SortNatural: "Satırları sayısal sırala (a2 < a10)", "Sort lines naturally (a2 < a10)";
    ReverseLines: "Satır sırasını ters çevir", "Reverse line order";
    RemoveDuplicateLines: "Yinelenen satırları sil", "Remove duplicate lines";
    RemoveEmptyLines: "Boş satırları sil", "Remove empty lines";
    Upper: "BÜYÜK HARF", "UPPERCASE";
    Lower: "küçük harf", "lowercase";
    TitleCase: "Sözcük Başı Büyük", "Title Case";
    InvertCase: "Büyük/küçük harfi ters çevir", "Invert case";
    TrimTrailing: "Satır sonu boşluklarını sil", "Trim trailing spaces";
    TrimLeading: "Satır başı boşluklarını sil", "Trim leading spaces";
    TabsToSpaces: "Sekmeleri boşluğa çevir", "Convert tabs to spaces";
    SpacesToTabs: "Boşlukları sekmeye çevir", "Convert spaces to tabs";
    Base64Encode: "Base64'e çevir", "Encode as Base64";
    Base64Decode: "Base64'ü çöz", "Decode Base64";
    UrlEncode: "URL için kodla", "Encode for URL";
    UrlDecode: "URL kodlamasını çöz", "Decode URL";
    TimeToDate: "Unix zamanını tarihe çevir", "Unix time to date";
    DateToTime: "Tarihi Unix zamanına çevir", "Date to Unix time";
    ReadJwt: "JWT içeriğini göster", "Show JWT contents";
    NotJwt: "Seçili metin JWT değil", "The selected text is not a JWT";
    JwtRead: "JWT okundu. İmzası doğrulanmadı", "JWT read. Its signature was not verified";
    JwtExpires: "Son geçerlilik: {0}. İmza doğrulanmadı", "Expires: {0}. The signature was not verified";
    JwtExpired: "Süresi dolmuş: {0}. İmza doğrulanmadı", "Expired: {0}. The signature was not verified";
    Sha256: "SHA-256 özetine çevir", "Replace with SHA-256";
    NewGuid: "GUID ekle", "Insert GUID";
    ToggleComment: "Yorumu aç/kapat", "Toggle comment";
    Indent: "Girintiyi artır", "Indent";
    Outdent: "Girintiyi azalt", "Outdent";
    SelectNextOccurrence: "Sonraki aynı metni de seç", "Select next occurrence";
    AddCaretAbove: "Üste imleç ekle", "Add caret above";
    AddCaretBelow: "Alta imleç ekle", "Add caret below";
    SingleCaret: "Tek imlece dön", "Back to single caret";
    // Arama
    Find: "Bul", "Find";
    Replace: "Değiştir", "Replace";
    FindNext: "Sonrakini bul", "Find next";
    FindPrev: "Öncekini bul", "Find previous";
    MarkAll: "Tümünü işaretle", "Mark all";
    FindInFolder: "Klasörde ara", "Find in folder";
    ReplaceInFolder: "Klasörde değiştir", "Replace in folder";
    NextResult: "Sonraki arama sonucu", "Next search result";
    PrevResult: "Önceki arama sonucu", "Previous search result";
    GoToLine: "Satıra git", "Go to line";
    MatchingBracket: "Eş paranteze git", "Go to matching bracket";
    ToggleBookmark: "Yer imi koy/kaldır", "Toggle bookmark";
    NextBookmark: "Sonraki yer imi", "Next bookmark";
    PrevBookmark: "Önceki yer imi", "Previous bookmark";
    ClearBookmarks: "Yer imlerini temizle", "Clear bookmarks";
    MatchCase: "Büyük/küçük harf duyarlı", "Match case";
    WholeWord: "Tam sözcük", "Whole word";
    Regex: "Düzenli ifade", "Regular expression";
    InSelection: "Yalnızca seçimde ara", "Search in selection only";
    InSelectionShort: "Seçim", "Selection";
    WrapAround: "Sona gelince başa dön", "Wrap around";
    WrapShort: "Başa dön", "Wrap";
    MarkShort: "İşaretle", "Mark";
    ReplaceWith: "Yeni metin", "Replace with";
    ReplaceOne: "Değiştir ve ilerle", "Replace next";
    ReplaceAll: "Tümünü değiştir", "Replace all";
    NoMatches: "Eşleşme yok", "No matches";
    MatchCount: "{0} eşleşme", "{0} matches";
    Wrapped: "Başa dönüldü", "Wrapped";
    ReplacedCount: "{0} yer değiştirildi", "{0} replaced";
    ChooseFolder: "Klasör seç", "Choose folder";
    Search: "Ara", "Search";
    Stop: "Durdur", "Stop";
    ToggleReplace: "Değiştirme kutusunu göster/gizle", "Show or hide the replace box";
    PreserveCase: "Büyük/küçük harf düzenini koru", "Preserve case";
    SearchFilters: "Aranacak klasör ve dosyalar", "Folder and files to search";
    SearchInclude: "Şu dosyalarda: *.rs, src", "Files to include: *.rs, src";
    SearchExclude: "Şunlar hariç: *.log, dist", "Files to exclude: *.log, dist";
    SearchGlobHelp: "Virgülle ayırın. src her yerdeki, ./src yalnızca kökteki klasördür", "Separate with commas. src is a folder anywhere, ./src only the one at the root";
    SearchOpenOnly: "Yalnızca açık dosyalar", "Open files only";
    SearchGitignore: ".gitignore kurallarına uy", "Follow .gitignore";
    SearchOpenFolder: "Açık klasöre dön", "Back to the open folder";
    SearchHere: "Bu klasörde ara…", "Find in this folder…";
    CollapseAll: "Tümünü kapat/aç", "Collapse or expand all";
    ClearResults: "Aramayı temizle", "Clear the search";
    Dismiss: "Listeden çıkar", "Dismiss";
    ReplaceThis: "Değiştir", "Replace";
    ReplaceInFile: "Bu dosyadakileri değiştir", "Replace all in this file";
    Replacing: "Değiştiriliyor…", "Replacing…";
    FolderReplaced: "{1} dosyada {0} yer değiştirildi", "Replaced {0} matches in {1} files";
    FolderChanged: "{0} dosyaya dokunulmadı: aramadan sonra değişmiş ya da şu an düzenlenemiyor", "{0} files were left alone: they changed after the search or cannot be edited now";
    FolderLossy: "{0} dosyaya dokunulmadı: kodlaması birebir geri yazılamıyor", "{0} files were left alone: their encoding cannot be written back exactly";
    FolderUndo: "Son değiştirmeyi geri al", "Undo the last replace";
    FolderUndone: "Değiştirme geri alındı", "The replace was undone";
    FolderUndoFailed: "{0} dosya geri alınamadı: sonradan değişmiş", "{0} files could not be undone: they changed afterwards";
    AskFolderReplace: "{1} dosyada {0} eşleşme değiştirilsin mi?", "Replace {0} matches in {1} files?";
    AskFolderReplaceBody: "Yeni metin: {0}\nAçık olmayan dosyalar doğrudan diskte değişir. İşlemi arama panelinden geri alabilirsiniz.", "New text: {0}\nFiles that are not open are changed directly on the disk. You can undo this from the search panel.";
    AskFolderDeleteBody: "Yeni metin boş; eşleşmeler silinecek.\nAçık olmayan dosyalar doğrudan diskte değişir. İşlemi arama panelinden geri alabilirsiniz.", "The new text is empty, so the matches will be deleted.\nFiles that are not open are changed directly on the disk. You can undo this from the search panel.";
    FolderCount: "{1} dosyada {0} eşleşme", "{0} matches in {1} files";
    FolderTruncated: "İlk {0} eşleşme gösteriliyor; aramayı daraltın", "Showing the first {0} matches; narrow the search";
    // Görünüm
    Palette: "Komut paleti", "Command palette";
    Sidebar: "Klasör paneli", "Folder sidebar";
    QuickAccess: "Kolay erişim", "Quick access";
    WordWrap: "Sözcük kaydırma", "Word wrap";
    Whitespace: "Boşlukları göster", "Show whitespace";
    FilterLines: "Satırları süz", "Filter lines";
    FilterHint: "Gösterilecek satırlarda geçen metin", "Text the shown lines contain";
    FilterCount: "{0} / {1} satır", "{0} of {1} lines";
    Follow: "Dosyayı canlı takip et", "Follow file live";
    Following: "Takip ediliyor · salt okunur", "Following · read-only";
    ReadOnlyNow: "Takip ya da süzme açıkken belge değiştirilemez", "The document cannot be edited while it is followed or filtered";
    SubMacro: "Makro", "Macro";
    MacroRecord: "Makro kaydet / bitir", "Record / stop macro";
    MacroPlay: "Makroyu oynat", "Play macro";
    MacroRepeat: "Makroyu tekrarla…", "Repeat macro…";
    MacroEmpty: "Kayıtta hiçbir işlem yok; önceki makro duruyor", "Nothing was recorded; the previous macro is kept";
    MacroRecorded: "Makro hazır: {0} işlem", "Macro ready: {0} actions";
    MacroRecording: "● Makro kaydediliyor: {0} işlem", "● Recording macro: {0} actions";
    MacroPlaying: "Makro oynatılıyor: {0} tur · Esc durdurur", "Playing macro: {0} rounds · Esc stops";
    MacroTimes: "{0} kez oynat", "Play {0} times";
    MacroToEnd: "Belgenin sonuna kadar oynat", "Play to the end of the document";
    MacroTimesHint: "Kaç kez oynatılsın? Bir sayı yazın", "How many times? Type a number";
    GitMarks: "Git işaretleri", "Git marks";
    GitMarksHint: "Son commit'ten beri değişen satırları kenarda gösterir; F7 sonrakine gider", "Marks the lines changed since the last commit; F7 goes to the next one";
    CompleteWord: "Sözcüğü tamamla", "Complete word";
    Keyword: "Anahtar sözcük", "Keyword";
    Completion: "Sözcük önerileri", "Word suggestions";
    CompletionHint: "Kod yazarken açık belgelerdeki sözcükleri önerir; Tab ile kabul edilir", "Suggests words from the open documents while you write code; Tab accepts";
    SubFold: "Katlama", "Folding";
    ToggleFold: "Bloğu kapat / aç", "Fold / unfold block";
    FoldAll: "Tüm blokları kapat", "Fold all blocks";
    UnfoldAll: "Tüm blokları aç", "Unfold all blocks";
    Folding: "Katlama okları", "Folding arrows";
    FoldingHint: "Satır numaralarının yanındaki oklar blokları kapatıp açar", "Arrows next to the line numbers fold and unfold blocks";
    IndentGuides: "Girinti çizgileri", "Indent guides";
    IndentGuidesHint: "Her girinti düzeyi ayrı renkte; imlecin bulunduğu blok belirginleşir", "One color per indent level; the block around the caret stands out";
    LineNumbers: "Satır numaraları", "Line numbers";
    Toolbar: "Araç çubuğu", "Toolbar";
    MoreTools: "Diğer araçlar", "More tools";
    Minimap: "Minimap", "Minimap";
    ZoomIn: "Yakınlaştır", "Zoom in";
    ZoomOut: "Uzaklaştır", "Zoom out";
    ZoomReset: "Yakınlaştırmayı sıfırla", "Reset zoom";
    Zoom: "%{0}", "{0}%";
    MdPreview: "Önizleme (Markdown, CSV, JSON, HTTP)", "Preview (Markdown, CSV, JSON, HTTP)";
    PreviewSide: "Yan yana Markdown önizlemesi", "Markdown preview to the side";
    PreviewEdit: "Düzenle", "Edit";
    PreviewBoth: "Yan yana", "Side by side";
    TableOnly: "Tablo", "Table";
    TableFilterHint: "Satırları süz", "Filter rows";
    AllColumns: "Tüm sütunlar", "All columns";
    Delimiter: "Sütun ayırıcı", "Column delimiter";
    DelimComma: "Virgül", "Comma";
    DelimSemicolon: "Noktalı virgül", "Semicolon";
    DelimTab: "Sekme", "Tab";
    DelimPipe: "Dikey çizgi", "Pipe";
    HeaderRow: "Başlık", "Header";
    HeaderRowHint: "İlk satır sütun başlıklarıdır", "The first row holds the column titles";
    TableWorking: "Tablo hazırlanıyor…", "Preparing the table…";
    TableCount: "{0} satır, {1} sütun", "{0} rows, {1} columns";
    CopyCell: "Hücreyi kopyala", "Copy cell";
    CopyRow: "Satırı kopyala", "Copy row";
    ShowInText: "Metinde göster", "Show in text";
    SortHint: "Sıralamak için tıklayın", "Click to sort";
    TreeOnly: "Ağaç", "Tree";
    TreeFindHint: "Alan veya değer ara", "Find a field or value";
    TreeWorking: "Ağaç hazırlanıyor…", "Preparing the tree…";
    TreeTooLarge: "Dosya ağaç olarak gösterilemeyecek kadar büyük", "The file is too large for the tree view";
    TreeBroken: "{0}. satırda JSON hatası var; ağaç oraya kadar", "JSON error on line {0}; the tree ends there";
    CopyFieldPath: "Alanın yolunu kopyala", "Copy field path";
    CopyValue: "Değeri kopyala", "Copy value";
    ExpandAll: "Altındakilerin hepsini aç", "Expand everything below";
    PreviewOnly: "Önizleme", "Preview";
    PreviewEmpty: "Önizlenecek bir şey yok", "Nothing to preview";
    PreviewTooLarge: "Belge önizleme için çok büyük", "The document is too large to preview";
    NoteNote: "Not", "Note";
    NoteTip: "İpucu", "Tip";
    NoteImportant: "Önemli", "Important";
    NoteWarning: "Uyarı", "Warning";
    NoteCaution: "Dikkat", "Caution";
    Split: "Bölünmüş görünüm", "Split view";
    MoveToOtherView: "Diğer bölmeye taşı", "Move to other view";
    Run: "Dosyayı çalıştır", "Run file";
    RunLanguage: "{0} dosyaları çalıştırılamaz. Araçlar > Çalıştırma komutları ile komut ekleyebilir veya Biçim menüsünden dili değiştirebilirsiniz.", "{0} files cannot be run. Add a command in Tools > Run commands, or change the language in the Format menu.";
    RunMissing: "{0} için gereken program bulunamadı ({1}). Kurulu ve PATH içinde olmalı.", "No program found to run {0} ({1}). It must be installed and on PATH.";
    RunCommands: "Çalıştırma komutları…", "Run commands…";
    RunInside: "Terminal panelinde çalıştır", "Run in the terminal panel";
    RunInsideHint: "Kapalıysa ayrı bir konsol penceresi açılır. HTML dosyaları her zaman tarayıcıda açılır", "If off, a separate console window opens. HTML files always open in the browser";
    RunHelp: "Dosya çalıştırılırken uzantıya göre kullanılacak komut. Boş bırakılan satırda gri yazılı komut kullanılır.", "The command used to run files with each extension. If a row is empty, the command shown in grey is used.";
    OpenTerminal: "Terminal", "Terminal";
    NewTerminal: "Yeni terminal", "New terminal";
    TerminalWindow: "Ayrı pencerede terminal aç", "Open terminal in a window";
    CloseTerminal: "Terminali kapat", "Close terminal";
    HideTerminal: "Paneli gizle", "Hide panel";
    TerminalEnded: "{0} hemen kapandı. Çıkış kodu: {1}", "{0} closed right away. Exit code: {1}";
    TerminalInside: "Uygulama içinde aç", "Open inside the app";
    TerminalInsideHint: "Kapalıysa ayrı pencerede açılır. Windows Terminal her zaman ayrı penceredir", "If off, terminals open in a separate window. Windows Terminal always uses its own window";
    PickTerminal: "Terminal seçerek aç…", "Open in another terminal…";
    TerminalHere: "Burada terminal aç", "Open terminal here";
    TerminalMissing: "{0} bulunamadı. Ayarlar > Terminal sayfasından başka bir terminal seçebilirsiniz.", "{0} was not found. You can choose another terminal in Settings > Terminal.";
    TerminalEmpty: "Özel terminal komutu boş. Ayarlar > Terminal sayfasından yazabilirsiniz.", "The custom terminal command is empty. You can enter it in Settings > Terminal.";
    TerminalApp: "Açılacak terminal", "Terminal to open";
    TerminalAuto: "Otomatik ({0})", "Automatic ({0})";
    TerminalCustom: "Özel komut", "Custom command";
    TerminalCommandHint: "{dir}: klasörün yolu. Yazılmazsa program zaten o klasörde başlar", "{dir}: path of the folder. Without it, the program still starts in that folder";
    TerminalExample: "Örnek: alacritty --working-directory {dir}", "Example: alacritty --working-directory {dir}";
    TerminalStart: "Başlangıç klasörü", "Starting folder";
    TerminalStartHint: "O klasör yoksa diğeri, ikisi de yoksa kullanıcı klasörü kullanılır", "If there is none, the other one is used, and your user folder if there is neither";
    StartFile: "Açık dosyanın klasörü", "Folder of the open file";
    StartFolder: "Klasör panelindeki klasör", "Folder in the folder panel";
    PageTerminal: "Terminal", "Terminal";
    RunMarks: "{file}: dosyanın yolu   {dir}: klasörü   {name}: uzantısız adı", "{file}: path of the file   {dir}: its folder   {name}: its name without the extension";
    RunExtension: "Uzantı", "Extension";
    RunCommand: "Komut", "Command";
    RunAdd: "Uzantı ekle", "Add extension";
    RunRemove: "Satırı sil", "Remove row";
    RunBrowser: "Varsayılan tarayıcıda açılır", "Opens in the default browser";
    RunNotFound: "Kurulu değil: {0}", "Not installed: {0}";
    RunNoDefault: "Örnek: program {file}", "Example: program {file}";
    RunDone: "Program bitti. Çıkış kodu:", "Program finished. Exit code:";
    RunClose: "Kapatmak için bir tuşa basın.", "Press any key to close.";
    Compare: "Karşılaştır…", "Compare…";
    NextDiff: "Sonraki fark", "Next difference";
    PrevDiff: "Önceki fark", "Previous difference";
    CopyDiffRight: "Farkı sağa aktar", "Copy difference to the right";
    CopyDiffLeft: "Farkı sola aktar", "Copy difference to the left";
    CopyAllRight: "Tüm farkları sağa aktar", "Copy all differences to the right";
    CopyAllLeft: "Tüm farkları sola aktar", "Copy all differences to the left";
    ToRight: "Sağa →", "Right →";
    ToLeft: "← Sola", "← Left";
    DiffsCopied: "{0} fark aktarıldı", "{0} differences copied";
    NoDiffHere: "İmleç bir farkın üzerinde değil. F7 ile bir farka gidin.", "The cursor is not on a difference. Press F7 to go to one.";
    CompareWith: "Neyle karşılaştırılsın?", "Compare with…";
    CompareFile: "Dosya seç…", "Choose a file…";
    CompareSelf: "Dosya kendisiyle karşılaştırılamaz.", "A file cannot be compared with itself.";
    CompareEmpty: "Önce karşılaştırılacak ilk dosyayı açın.", "Open the first file to compare, then try again.";
    Comparing: "Karşılaştırılıyor…", "Comparing…";
    CompareSame: "Fark yok", "No differences";
    CompareOnlyEol: "Metin aynı, yalnızca satır sonları farklı", "The text is the same; only the line endings differ";
    DiffCount: "{0} fark", "Differences: {0}";
    DiffPosition: "Fark {0} / {1}", "Difference {0} / {1}";
    IgnoreSpace: "Boşlukları yok say", "Ignore whitespace";
    IgnoreSpaceHint: "Boşluk ve sekme farklarını gösterme", "Do not show differences in spaces and tabs";
    EndCompare: "Karşılaştırmayı bitir", "End comparison";
    FocusOtherView: "Diğer bölmeye geç", "Focus other view";
    NextTab: "Sonraki sekme", "Next tab";
    PrevTab: "Önceki sekme", "Previous tab";
    FullScreen: "Tam ekran", "Full screen";
    OpenTabs: "Açık sekmeler", "Open tabs";
    NoFolder: "Açık klasör yok", "No folder open";
    Refresh: "Yenile", "Refresh";
    // Biçim
    PickLanguage: "Dil seç…", "Select language…";
    ReopenEncoding: "Kodlamayla yeniden aç…", "Reopen with encoding…";
    ConvertEncoding: "Kodlamaya dönüştür…", "Convert to encoding…";
    PickEol: "Satır sonunu değiştir", "Change line ending";
    EolCrLf: "Windows (CRLF)", "Windows (CR LF)";
    EolLf: "Unix (LF)", "Unix (LF)";
    EolCr: "Eski Mac (CR)", "Classic Mac (CR)";
    Format: "Belgeyi biçimlendir", "Format document";
    Minify: "Belgeyi küçült", "Minify document";
    NoFormat: "{0} için biçimlendirme desteklenmiyor. Desteklenenler: JSON, SQL, XML, HTML, CSS, SCSS, Less, JavaScript, TypeScript", "Formatting is not supported for {0}. Supported: JSON, SQL, XML, HTML, CSS, SCSS, Less, JavaScript, TypeScript";
    PlainText: "Düz metin", "Plain text";
    Encoding: "Kodlama", "Encoding";
    PickCommandHint: "Komut ara", "Search commands";
    // Durum çubuğu
    Untitled: "Yeni {0}", "New {0}";
    Position: "St {0}, Stn {1}", "Ln {0}, Col {1}";
    Carets: "{0} imleç", "{0} carets";
    Selected: "{0} seçili", "{0} selected";
    Length: "{0} bayt", "{0} bytes";
    Lines: "{0} satır", "{0} lines";
    Indexing: "İndeksleniyor %{0}", "Indexing {0}%";
    Saving: "Kaydediliyor…", "Saving…";
    Working: "İşleniyor…", "Working…";
    InsertMode: "EKLE", "INS";
    Overtype: "ÜZERİNE", "OVR";
    Opening: "Açılıyor…", "Opening…";
    // Ayarlar
    Settings: "Ayarlar…", "Settings…";
    About: "Hakkında", "About";
    AboutText: "Büyük dosyalar için hafif metin editörü.", "A lightweight text editor for large files.";
    Version: "Sürüm {0}", "Version {0}";
    UiLanguage: "Arayüz dili", "Interface language";
    PickTheme: "Tema seç…", "Choose theme…";
    ThemeLabel: "Tema", "Theme";
    ThemeLight: "Açık", "Light";
    ThemeDark: "Koyu", "Dark";
    FollowSystem: "Sistemle aynı", "Follow system";
    FontSize: "Yazı boyutu", "Font size";
    Indentation: "Girinti", "Indentation";
    IndentTab: "TAB: {0}", "TAB: {0}";
    IndentSpaces: "Boşluk: {0}", "Spaces: {0}";
    IndentWithTab: "TAB ile girinti", "Indent with tabs";
    IndentWithSpaces: "Boşluk ile girinti", "Indent with spaces";
    IndentWidth: "Genişlik: {0}", "Width: {0}";
    TabWidth: "Sekme genişliği", "Tab width";
    InsertSpaces: "Sekme yerine boşluk ekle", "Insert spaces instead of tabs";
    RespectGitignore: "Klasör aramasında .gitignore kurallarına uy", "Respect .gitignore when searching folders";
    RestoreSession: "Oturumu ve kaydedilmemiş dosyaları geri yükle", "Restore session and unsaved files";
    SettingsBack: "Editöre dön", "Back to editor";
    SettingsEsc: "Esc ile kapanır, değişiklikler hemen uygulanır", "Press Esc to close, changes apply immediately";
    ResetPage: "Bu sayfayı varsayılana döndür", "Reset this page to defaults";
    PageGeneral: "Genel", "General";
    PageLook: "Görünüm", "Appearance";
    PageEditor: "Editör", "Editor";
    PageFiles: "Dosyalar", "Files";
    PageTypes: "Dosya türleri", "File types";
    PageFormat: "Biçimlendirme", "Formatting";
    TypesHelp: "Çift tıklayınca Rustpad++ ile açılacak dosya türleri. Kapatılan tür önceki uygulamasına döner.", "The file types that open with Rustpad++ when you double-click them. A type you turn off returns to its previous app.";
    TypesHelpLocked: "Daha önce Windows'ta uygulama seçtiğiniz türleri yalnızca siz değiştirebilirsiniz: \"Değiştir…\" düğmesine basın, açılan pencerede Rustpad++'ı seçin ve \"her zaman kullan\" kutusunu işaretleyin.", "Types you have already chosen an app for in Windows can only be changed by you: click \"Change…\", select Rustpad++ in the window that opens and tick \"Always use this app\".";
    TypesText: "Metin ve kod", "Text and code";
    TypesOther: "Genellikle başka programla açılan veya çalıştırılan türler", "Types that usually open or run with another program";
    TypesAll: "Metin ve kod türlerini Rustpad++ ile aç", "Open text and code with Rustpad++";
    TypesNone: "Tümünü bırak", "Turn all off";
    TypesLocked: "Windows'ta seçilmiş: {0}", "Chosen in Windows: {0}";
    TypesWindows: "Değiştir…", "Change…";
    TypesLinuxOn: "Metin ve kod dosyaları Rustpad++ ile açılıyor. Değiştirmek için masaüstünüzün varsayılan uygulama ayarını kullanın.", "Text and code files open with Rustpad++. To change this, use the default app settings of your desktop.";
    TypesLinuxOff: "Metin ve kod dosyaları şu anda başka bir uygulamayla açılıyor. Rustpad++'ın kurulum betiğiyle kurulmuş olması gerekir.", "Text and code files currently open with another app. Rustpad++ must have been installed with its installation script.";
    TypesMac: "Finder'da bu türden bir dosya seçin, Dosya > Bilgi Ver'i açın, \"Birlikte aç\" altında Rustpad++'ı seçip \"Tümünü Değiştir\"e tıklayın.", "In Finder, select a file of that type and choose File > Get Info. Select Rustpad++ under \"Open with\" and click \"Change All\".";
    TypeText: "Düz metin", "Plain text";
    TypeLog: "Günlük dosyaları", "Log files";
    TypeConfig: "Ayar dosyaları", "Configuration files";
    TypeSubtitles: "Altyazı", "Subtitles";
    TypeSealed: "Şifreli dosyalar", "Encrypted files";
    TypeOwn: "Metin dosyası", "Text file";
    TypeAbout: "Hafif metin düzenleyici", "Lightweight text editor";
    PageKeys: "Kısayollar", "Shortcuts";
    PageRun: "Çalıştırma", "Running files";
    EditorText: "Editör yazısı", "Editor text";
    FontFamily: "Yazı tipi", "Font";
    FontFamilyHint: "Bilgisayarda kurulu olan eş aralıklı yazı tipleri", "Monospaced fonts installed on this computer";
    FontAuto: "Otomatik", "Automatic";
    LineHeight: "Satır yüksekliği", "Line height";
    LineHeightHint: "Yazı yüksekliğinin katı", "Multiple of the text height";
    WindowParts: "Pencerenin bölümleri", "Parts of the window";
    StatusBar: "Durum çubuğu", "Status bar";
    AutoIndent: "Otomatik girinti", "Automatic indentation";
    AutoIndentHint: "Yeni satır, öncekinin girintisiyle başlar", "A new line starts with the indentation of the previous one";
    Typing: "Yazma", "Typing";
    AutoClose: "Ayraçları ve tırnakları kapat", "Close brackets and quotes";
    AutoCloseHint: "Açılış yazılınca kapanışı da eklenir; seçili metin iki yanından sarılır", "Typing the opening one adds the closing one; selected text is wrapped";
    HighlightLine: "Geçerli satırı vurgula", "Highlight current line";
    Ruler: "Cetvel sütunu", "Ruler column";
    RulerHint: "Bu sütunda dikey çizgi gösterir; 0 ise çizgi yoktur", "Shows a vertical line at this column; 0 means no line";
    Caret: "İmleç", "Caret";
    CaretWidth: "Kalınlık", "Thickness";
    CaretBlink: "Yanıp sönsün", "Blink";
    OnSave: "Kaydederken", "When saving";
    TrimOnSave: "Satır sonundaki boşlukları sil", "Remove trailing whitespace";
    TrimOnSaveHint: "Markdown dosyalarına dokunulmaz; orada anlamı vardır", "Markdown files are left alone, where it has a meaning";
    FinalNewline: "Dosyayı satır sonuyla bitir", "End files with a newline";
    FormatOnSave: "Kaydederken biçimlendir", "Format on save";
    FormatOnSaveHint: "4 MB'a kadar olan dosyalar. İçerik geçersizse dosya olduğu gibi kaydedilir", "Files up to 4 MB. If the content is invalid, the file is saved as it is";
    NewFiles: "Yeni dosyalar", "New files";
    NewEol: "Satır sonu", "Line ending";
    NewEncoding: "Kodlama", "Encoding";
    OtherPrograms: "Başka programların değişiklikleri", "Changes by other programs";
    AutoReload: "Değişen dosyayı sormadan yenile", "Reload changed files without asking";
    AutoReloadHint: "Kaydedilmemiş değişikliğiniz varsa yine sorulur", "You are still asked if you have unsaved changes";
    FormatTypes: "Türler", "Types";
    FormatAll: "Bütün türler", "All types";
    FormatIndentEditor: "Editörle aynı", "Same as the editor";
    FormatIndentTwo: "2 boşluk", "2 spaces";
    FormatIndentFour: "4 boşluk", "4 spaces";
    FormatBlank: "Boş satırları koru", "Keep blank lines";
    FormatBlankHint: "Art arda gelen boş satırlardan biri kalır", "One of several blank lines in a row is kept";
    SqlKeywords: "Anahtar sözcükler", "Keywords";
    SqlKeywordsHint: "Tablo ve sütun adları değişmez", "Table and column names do not change";
    SqlKeep: "Olduğu gibi", "As written";
    SqlColumns: "Her sütun kendi satırında", "Each column on its own line";
    SqlConditions: "AND ve OR satır başında", "AND and OR start a new line";
    JsonArrays: "Kısa dizileri tek satırda tut", "Keep short arrays on one line";
    JsonArraysHint: "80 karaktere sığan, yalnızca sayı, metin ve benzeri değerler içeren diziler", "Arrays that fit in 80 characters and hold only numbers, strings and similar values";
    CssGap: "Kuralların arasında boş satır", "Blank line between rules";
    Preview: "Önizleme", "Preview";
    KeysHelp: "Değiştirmek için tuşa, yeni kısayol için + düğmesine tıklayın.", "Click a shortcut to change it, or + to add one.";
    KeysSearch: "Komut veya tuş ara", "Search commands or keys";
    KeysReset: "Tüm kısayolları varsayılana döndür", "Reset all shortcuts";
    KeysNone: "Eşleşen komut yok", "No matching commands";
    KeyPress: "Yeni tuşlara basın…", "Press the new keys…";
    KeyTaken: "{0} şu an \"{1}\" komutunda", "{0} is used by \"{1}\"";
    KeyTake: "Bu komuta ver", "Use it here";
    KeyRemove: "Kaldır", "Remove";
    KeyAdd: "Kısayol ekle", "Add shortcut";
    KeyDefault: "Varsayılana döndür", "Reset to default";
    KeyFixed: "Bu tuş değiştirilemez", "This key cannot be changed";
    KeyClipboard: "Kesme, kopyalama ve yapıştırma tuşları değiştirilemez", "The cut, copy and paste keys cannot be changed";
    KeyAltMenus: "Alt tek başına menüleri açar; Ctrl ile birlikte kullanın", "Alt alone opens the menus; combine it with Ctrl";
    KeyNeedsCtrl: "Ctrl ile birlikte bir tuş veya F1-F24 kullanın", "Use a key together with Ctrl, or F1-F24";
    KeyTypes: "Bu tuşlar klavyenizde bir karakter yazıyor", "These keys type a character on your keyboard";
    // Güncelleme
    Updates: "Güncelleme", "Update";
    CheckUpdates: "Güncellemeleri denetle…", "Check for updates…";
    UpdateCheck: "Yeni sürümü denetle", "Check for new versions";
    UpdateCheckHint: "Günde bir kez GitHub'a sorulur; hakkınızda bilgi gönderilmez", "Asks GitHub once a day; nothing about you is sent";
    UpdateInstalled: "Kurulu sürüm: {0}", "Installed version: {0}";
    UpdateNew: "Yeni sürüm: {0}", "New version: {0}";
    UpdateChecking: "Denetleniyor…", "Checking…";
    UpdateLatest: "En yeni sürümü kullanıyorsunuz.", "You are using the newest version.";
    UpdateAgain: "Yeniden denetle", "Check again";
    UpdateInstall: "İndir ve kur", "Download and install";
    UpdatePage: "Yayın sayfasını aç", "Open release page";
    UpdateProgress: "{0} / {1} MB", "{0} / {1} MB";
    UpdateHide: "Arka planda indir", "Download in background";
    UpdateReady: "Yeni sürüm kuruldu; yeniden başlatınca açılır.", "The new version is installed; it opens after a restart.";
    UpdateRestart: "Yeniden başlat", "Restart";
    UpdateNoTool: "Denetim için gereken curl programı bulunamadı.", "The curl program needed to check was not found.";
    UpdateNetwork: "GitHub'a ulaşılamadı. {0}", "Could not reach GitHub. {0}";
    UpdateMismatch: "İnen dosya doğrulanamadı; kurulmadı.", "The downloaded file could not be verified and was not installed.";
    UpdatePlace: "Yeni sürüm yerine konamadı: {0}", "Could not put the new version in place: {0}";
    Later: "Sonra", "Later";
    // Kod parçacıkları
    PageSnippets: "Kod parçacıkları", "Snippets";
    Snippet: "Kod parçacığı", "Snippet";
    InsertSnippet: "Kod parçacığı ekle…", "Insert snippet…";
    SnippetEdit: "Kod parçacıklarını düzenle…", "Edit snippets…";
    SnippetHelp: "Adı yazıp Tab'a basınca kalıp açılır; Tab sonraki boş yere geçer.", "Type the name and press Tab to insert the snippet; Tab moves to the next field.";
    SnippetMarks: "$1, $2: doldurulacak yerler. ${1:ad}: varsayılan yazısıyla. $0: en son gidilecek yer. Aynı numaralılar birlikte yazılır. Olağan $ için: \\$", "$1, $2: fields to fill in. ${1:name}: with a default text. $0: where the caret ends. Fields with the same number are typed together. For a plain $: \\$";
    SnippetReady: "Hazır kalıpları kullan", "Use the ready-made snippets";
    SnippetReadyHint: "Aynı adlı kendi kalıbınız hazır olanın yerine geçer", "Your own snippet with the same name replaces the ready-made one";
    SnippetOwn: "Kendi kalıplarınız", "Your snippets";
    SnippetNone: "Henüz yok. Editörde bir metin seçip Düzen menüsünden de ekleyebilirsiniz.", "None yet. You can also select text in the editor and add it from the Edit menu.";
    SnippetAdd: "Yeni ekle", "Add new";
    SnippetName: "Kısa ad", "Short name";
    SnippetAnyLanguage: "Her dil", "Any language";
    SnippetRemove: "Kalıbı sil", "Remove snippet";
    SnippetCustomize: "Kopyasını düzenle", "Edit a copy";
    SnippetCopied: "Kalıplarınıza eklendi; en üstte düzenleyebilirsiniz", "Added to your snippets; edit it at the top";
    // Git geçmişi
    GitHistory: "Geçmiş", "History";
    FileHistory: "Bu dosyanın geçmişi", "History of this file";
    LineCommit: "Satırı değiştiren commit'i göster", "Show the commit that changed this line";
    GitBlame: "Satırı kimin değiştirdiğini göster", "Show who changed the line";
    GitBlameHint: "İmlecin satırının sonunda yazar, zaman ve commit iletisi görünür", "Shows the author, time and commit message at the end of the line with the caret";
    BlameHint: "Sağ tık: satırı değiştiren commit'i göster", "Right-click to show the commit that changed this line";
    BlameNone: "Bu satır için commit bilgisi yok", "There is no commit information for this line";
    HistoryAll: "Bütün commit'leri göster", "Show all commits";
    HistoryEmpty: "Henüz commit yok", "No commits yet";
    HistoryNoFiles: "Değişen dosya yok", "No files changed";
    CompareToday: "Bugünkü haliyle karşılaştır", "Compare with the current file";
    CommitChange: "Bu commit'in yaptığını göster", "Show what this commit changed";
    CopyCommitId: "Commit kimliğini kopyala", "Copy commit ID";
    CopyCommitMessage: "Commit iletisini kopyala", "Copy commit message";
    VersionNone: "yok", "none";
    VersionGone: "Bu dosya artık diskte yok", "This file is no longer on the disk";
    VersionUnread: "Dosyanın bu sürümü okunamadı", "Could not read this version of the file";
    AgoNow: "az önce", "just now";
    AgoMinute: "{0} dakika önce", "{0} minute ago";
    AgoMinutes: "{0} dakika önce", "{0} minutes ago";
    AgoHour: "{0} saat önce", "{0} hour ago";
    AgoHours: "{0} saat önce", "{0} hours ago";
    AgoDay: "{0} gün önce", "{0} day ago";
    AgoDays: "{0} gün önce", "{0} days ago";
    AgoMonth: "{0} ay önce", "{0} month ago";
    AgoMonths: "{0} ay önce", "{0} months ago";
    AgoYear: "{0} yıl önce", "{0} year ago";
    AgoYears: "{0} yıl önce", "{0} years ago";
    // Git paneli
    SubHttp: "HTTP istemcisi", "HTTP client";
    HttpNew: "Yeni HTTP isteği", "New HTTP request";
    HttpRunAll: "Tüm istekleri çalıştır", "Run all requests";
    HttpRequest: "Yeni istek", "New request";
    HttpOnly: "İstek", "Request";
    HttpNone: "Belgede istek yok", "The document has no requests";
    HttpEmpty: "Bu belgede henüz istek yok", "This document has no requests yet";
    HttpAdd: "İstek ekle", "Add request";
    HttpSend: "Gönder", "Send";
    HttpUrlHint: "https://ornek.com/api", "https://example.com/api";
    HttpMethod: "Yöntem", "Method";
    HttpUrl: "Adres", "URL";
    HttpNameHint: "İsteğin adı", "Request name";
    HttpEnv: "Ortam", "Environment";
    HttpNoEnv: "Ortam yok", "No environment";
    HttpEnvHint: "Ortamlar, istek dosyasının yanındaki http-client.env.json dosyasından okunur", "Environments come from the file http-client.env.json next to the request file";
    HttpCurl: "cURL olarak kopyala", "Copy as cURL";
    HttpCopied: "cURL komutu kopyalandı", "cURL command copied";
    HttpForget: "Çerezleri ve alınan değerleri sil", "Clear cookies and saved values";
    HttpParams: "Parametreler", "Params";
    HttpHeaders: "Başlıklar", "Headers";
    HttpAuth: "Yetki", "Auth";
    HttpBody: "Gövde", "Body";
    HttpTests: "Testler", "Tests";
    HttpOptions: "Seçenekler", "Options";
    HttpKey: "Ad", "Name";
    HttpValue: "Değer", "Value";
    HttpRemove: "Satırı kaldır", "Remove row";
    HttpUse: "Gönder", "Include";
    HttpAuthNone: "Yok", "None";
    HttpAuthOther: "Özel", "Custom";
    HttpToken: "Belirteç", "Token";
    HttpUser: "Kullanıcı adı", "User name";
    HttpPassword: "Parola", "Password";
    HttpAuthNote: "Bu bilgi Authorization başlığı olarak dosyaya yazılır. Dosyayı paylaşacaksanız yerine bir ortam değişkeni kullanın: {0}", "This is written to the file as the Authorization header. If you share the file, use an environment variable instead: {0}";
    HttpBodyHint: "Gövde metni; dosyadan göndermek için: < ./dosya.json", "Body text; to send a file: < ./file.json";
    HttpBodyLarge: "Gövde burada düzenlemek için çok büyük; metin görünümünü kullanın", "The body is too large to edit here; use the text view";
    HttpFormat: "Biçimlendir", "Format";
    HttpAddTest: "Hazır test ekle", "Add a ready-made test";
    HttpTestStatus: "Durum kodu 200", "Status is 200";
    HttpTestTime: "Yanıt 500 ms'den kısa", "Response takes less than 500 ms";
    HttpTestJson: "Yanıt JSON", "Response is JSON";
    HttpTestField: "Alan var", "Field exists";
    HttpTestText: "Gövde metni içeriyor", "Body contains text";
    HttpSets: "Yanıttan değişken al", "Save from the response";
    HttpSetsHint: "Sonraki isteklerde {0} olarak kullanılır", "Use it in the next requests as {0}";
    HttpFollow: "Yönlendirmeleri izle", "Follow redirects";
    HttpVerify: "Sertifikayı doğrula", "Verify the certificate";
    HttpVerifyHint: "Yalnızca kendi imzaladığınız sertifikayı kullanan deneme sunucuları için kapatın", "Turn off only for test servers that use a self-signed certificate";
    HttpTimeout: "Zaman sınırı (saniye)", "Timeout (seconds)";
    HttpNotSent: "Yanıtı görmek için isteği gönderin", "Send the request to see the response";
    HttpWaiting: "Yanıt bekleniyor… {0} sn", "Waiting for the response… {0} s";
    HttpPassed: "{0} / {1} test geçti", "{0} / {1} tests passed";
    HttpNoTests: "Bu istek için test yazılmamış", "This request has no tests";
    HttpGot: "gelen: {0}", "got: {0}";
    HttpMissing: "yanıtta yok", "not in the response";
    HttpBroken: "test anlaşılamadı", "the test could not be read";
    HttpBinary: "Metin olmayan içerik, {0}", "Content that is not text, {0}";
    HttpNoBody: "Yanıtın gövdesi boş", "The response has no body";
    HttpCut: "Yanıt çok büyük; yalnızca başı gösteriliyor", "The response is too large; only its beginning is shown";
    HttpMoved: "Yönlendirilen adres: {0}", "Redirected to: {0}";
    HttpOpen: "Yeni sekmede aç", "Open in a new tab";
    HttpCopyBody: "Yanıtı kopyala", "Copy response";
    HttpSummary: "{0} istek, {1} başarılı", "{0} requests, {1} passed";
    HttpNoTool: "İstek göndermek için gereken curl programı bulunamadı", "The curl program needed to send requests was not found";
    HttpCancelled: "İstek durduruldu", "The request was cancelled";
    HttpAddress: "Adres geçersiz; http:// ya da https:// ile başlamalı", "The URL is not valid; it must start with http:// or https://";
    HttpVariable: "Değişken tanımlı değil: {0}. Dosyada tanımlayın ya da ortam seçin.", "The variable {0} is not defined. Define it in the file or choose an environment.";
    HttpLine: "Başlık satırı anlaşılamadı: {0}", "This header line could not be read: {0}";
    HttpFile: "Dosya okunamadı: {0}", "The file could not be read: {0}";
    HttpCertificate: "Sunucunun sertifikası doğrulanamadı. {0}", "The server's certificate could not be verified. {0}";
    HttpNetwork: "Sunucuya ulaşılamadı. {0}", "The server could not be reached. {0}";
    SubGit: "Git", "Git";
    GitPanel: "Git paneli", "Git panel";
    GitPull: "Uzaktaki değişiklikleri al (pull)", "Pull";
    GitPush: "Commit'leri gönder (push)", "Push";
    GitFetch: "Uzaktaki dalları denetle (fetch)", "Fetch";
    GitBranch: "Dal değiştir ya da oluştur…", "Switch or create branch…";
    More: "Diğer işlemler", "More actions";
    GitPullShort: "Al", "Pull";
    GitPushShort: "Gönder", "Push";
    GitPublish: "Dalı yayımla", "Publish branch";
    GitPushing: "Gönderiliyor…", "Pushing…";
    GitPulling: "Alınıyor…", "Pulling…";
    GitFetching: "Denetleniyor…", "Fetching…";
    GitPushed: "Commit'ler gönderildi", "Commits pushed";
    GitPulled: "Uzaktaki değişiklikler alındı", "Changes pulled";
    GitUpToDate: "Uzakta yeni commit yok", "Already up to date";
    GitFetched: "Uzaktaki dallar denetlendi", "Remote branches checked";
    GitCommitted: "Commit yapıldı", "Changes committed";
    GitStashed: "Değişiklikler saklandı", "Changes stashed";
    GitMessage: "Commit iletisi", "Commit message";
    GitCommit: "Commit et", "Commit";
    GitCommitAll: "Hepsini commit et", "Commit all";
    GitCommitPush: "Commit et ve gönder", "Commit and push";
    GitUndoCommit: "Son commit'i geri al", "Undo last commit";
    GitUndoCommitHint: "Değişiklikler dosyalarda kalır", "The changes stay in the files";
    GitStash: "Değişiklikleri sakla (stash)", "Stash changes";
    GitStashPop: "Saklananı geri getir", "Pop the latest stash";
    GitConflicts: "Çakışmalar", "Conflicts";
    GitStaged: "Commit'e girecekler", "Staged changes";
    GitChanges: "Değişiklikler", "Changes";
    GitStage: "Commit'e ekle", "Stage";
    GitStageAll: "Hepsini commit'e ekle", "Stage all";
    GitUnstage: "Commit'ten çıkar", "Unstage";
    GitUnstageAll: "Hepsini commit'ten çıkar", "Unstage all";
    GitDiscard: "Değişiklikleri at", "Discard changes";
    GitDiscardAll: "Bütün değişiklikleri at", "Discard all changes";
    GitDelete: "Dosyayı sil", "Delete file";
    GitOpenFile: "Dosyayı aç", "Open file";
    GitResolved: "Çözüldü olarak işaretle", "Mark as resolved";
    GitMine: "Bu dalın halini al", "Use the version of this branch";
    GitTheirs: "Gelen hali al", "Use the incoming version";
    GitClean: "Değişiklik yok", "No changes";
    GitUnsaved: "Kaydedilmemiş {0} belge commit'e girmez", "{0} unsaved documents are not included";
    GitNoRepo: "Bu klasör bir Git deposunda değil", "This folder is not in a Git repository";
    GitInit: "Burada depo oluştur", "Create a repository here";
    GitDetached: "Dal yok: {0}", "No branch: {0}";
    GitMerging: "Birleştirme sürüyor", "Merge in progress";
    GitRebasing: "Yeniden dizme (rebase) sürüyor", "Rebase in progress";
    GitPicking: "Commit aktarma (cherry-pick) sürüyor", "Cherry-pick in progress";
    GitReverting: "Commit geri alma (revert) sürüyor", "Revert in progress";
    GitContinue: "Sürdür", "Continue";
    GitAbort: "Vazgeç", "Abort";
    GitBranchHint: "Dal adı; yeni bir ad yazarsanız dal oluşturulur", "Branch name; type a new name to create a branch";
    GitNewBranch: "Yeni dal oluştur: {0}", "Create new branch: {0}";
    GitRemoteBranch: "uzak", "remote";
    GitMissing: "Git bulunamadı. Bilgisayara Git kurup Rustpad++'ı yeniden açın.", "Git was not found. Install Git and restart Rustpad++.";
    GitCancelled: "İşlem durduruldu", "Stopped";
    GitNoUpstream: "Bu dal henüz uzakta yok. Önce dalı yayımlayın.", "This branch is not on the remote yet. Publish it first.";
    GitNoRemote: "Bu deponun uzak adresi yok. Terminalde ekleyin: git remote add origin <adres>", "This repository has no remote. Add one in the terminal: git remote add origin <url>";
    GitRejected: "Uzakta sizde olmayan commit'ler var. Önce onları alın, sonra yeniden gönderin.", "The remote has commits that you do not have. Pull them first, then push again.";
    GitConflicted: "Aynı satırlar iki tarafta da değişmiş. Çakışan dosyaları düzeltip çözüldü olarak işaretleyin.", "The same lines changed on both sides. Fix the conflicting files and mark them as resolved.";
    GitMarkers: "{0} dosyasında çakışma işaretleri (<<<<<<<) duruyor. Önce onları düzeltin ve dosyayı kaydedin.", "{0} still has conflict markers (<<<<<<<). Fix them and save the file first.";
    GitPanic: "Git işlemi beklenmedik biçimde durdu", "The Git operation stopped unexpectedly";
    AskGitAbort: "Yarıda duran işlemden vazgeçilsin mi?", "Abort the operation in progress?";
    AskGitAbortBody: "Dosyalar işlemden önceki haline döner; çakışmalarda yaptığınız düzeltmeler kaybolur.", "The files return to their state before the operation; your conflict fixes are lost.";
    GitAbortNow: "İşlemi geri al", "Abort operation";
    AskGitDiscard: "{0} dosyasındaki değişiklikler atılsın mı?", "Discard the changes in {0}?";
    AskGitDiscardAll: "Bütün dosyalardaki değişiklikler atılsın mı?", "Discard the changes in all files?";
    AskGitDiscardBody: "Commit'e eklenmemiş değişiklikler silinir ve geri getirilemez. Yeni dosyalara dokunulmaz.", "Changes that are not staged are lost and cannot be restored. New files are not touched.";
    AskGitDelete: "{0} silinsin mi?", "Delete {0}?";
    AskGitDeleteBody: "Bu yeni dosya hiçbir commit'te yok. Diskten silinir ve geri getirilemez.", "This new file is not in any commit. It is deleted from the disk and cannot be restored.";
    // Kolay erişim ve şifreleme
    FolderTab: "Klasör", "Folder";
    SearchTab: "Ara", "Search";
    OutlineTab: "Ana hat", "Outline";
    Outline: "Belgenin ana hattı", "Document outline";
    OutlineFilter: "Süz", "Filter";
    OutlineEmpty: "Bu belgede işlev, tür ya da başlık bulunamadı", "No functions, types or headings in this document";
    OutlineTooLarge: "Belge ana hat için çok büyük", "The document is too large for an outline";
    OutlineWorking: "Hazırlanıyor…", "Working…";
    GoToFile: "Dosyaya git…", "Go to file…";
    GoToSymbol: "İşleve ya da başlığa git…", "Go to symbol…";
    PickFileHint: "Dosya adı (ad:satır, @işlev, >komut)", "File name (name:line, @symbol, >command)";
    PickSymbolHint: "İşlev, tür ya da başlık", "Function, type or heading";
    ShowChange: "Git değişikliğini göster", "Show Git change";
    RevertChange: "Git değişikliğini geri al", "Revert Git change";
    CompareCommit: "Son commit ile karşılaştır", "Compare with the last commit";
    LastCommitOf: "{0} (son commit)", "{0} (last commit)";
    ChangeOf: "Değişiklik {0} / {1}", "Change {0} of {1}";
    ChangeAdded: "Bu satırlar son commit'te yok", "These lines are not in the last commit";
    ChangeRemoved: "Silinen satırlar", "Deleted lines";
    ChangeOld: "Son commit'teki hali", "In the last commit";
    ChangeMore: "… ve {0} satır daha", "… and {0} more lines";
    CopyOld: "Eski metni kopyala", "Copy the old text";
    PrevChange: "Önceki değişiklik", "Previous change";
    NextChange: "Sonraki değişiklik", "Next change";
    RevertHere: "Geri al", "Revert";
    TabsTab: "Sekmeler", "Tabs";
    LeftView: "Sol görünüm", "Left view";
    RightView: "Sağ görünüm", "Right view";
    AddQuick: "Kolay erişime ekle", "Add to quick access";
    QuickHelp: "Sık kullandığınız dosyaları buraya ekleyin. Dosyalar diskte yerinde kalır.", "Add the files you use often. They stay where they are on disk.";
    QuickAdd: "Ekle", "Add";
    QuickAddActive: "Açık dosyayı ekle", "Add the open file";
    QuickAddFiles: "Dosya seç…", "Choose files…";
    QuickNewFolder: "Yeni klasör", "New folder";
    QuickRename: "Yeniden adlandır", "Rename";
    QuickRemove: "Listeden kaldır", "Remove from the list";
    QuickMissing: "Dosya bulunamadı", "File not found";
    QuickEmpty: "Boş", "Empty";
    QuickCorrupt: "Kolay erişim listesi bozuktu; {0} olarak saklandı.", "The quick access list was corrupt; it was kept as {0}.";
    QuickFailed: "Kolay erişim listesi okunamadı veya yazılamadı: {0}", "The quick access list could not be read or written: {0}";
    AskRemoveFolder: "{0} klasörü listeden kaldırılsın mı?", "Remove the folder {0} from the list?";
    AskRemoveFolderBody: "İçindeki öğeler de listeden kalkar. Diskteki dosyalara dokunulmaz.", "Its items are removed from the list too. The files on disk are not touched.";
    Encrypt: "Dosyayı şifrele…", "Encrypt file…";
    Decrypt: "Şifreyi kaldır", "Remove encryption";
    AskSeal: "{0} şifrelensin mi?", "Encrypt {0}?";
    AskSealBody: "Dosya {0} olur ve şifresiz aslı silinir. Şifresiz halin izi diskte veya eski yedeklerde kalabilir.", "The file becomes {0} and the unencrypted original is deleted. Traces of the original may remain on the disk or in old backups.";
    SealWarning: "Parolayı unutursanız dosya kurtarılamaz.", "If you forget the password, the file cannot be recovered.";
    SealNow: "Şifrele", "Encrypt";
    AskUnlock: "{0} şifreli", "{0} is encrypted";
    AskUnlockBody: "Açmak için parolasını yazın. Parola, uygulama kapanana kadar hatırlanır.", "Enter its password to open it. The password is remembered until the app closes.";
    Unlock: "Aç", "Open";
    AskUnseal: "{0} dosyasının şifresi kaldırılsın mı?", "Remove the encryption of {0}?";
    AskUnsealBody: "Dosya diske şifresiz yazılır ve şifreli hali silinir.", "The file is written to disk unencrypted and the encrypted version is deleted.";
    Password: "Parola", "Password";
    PasswordAgain: "Parola (yeniden)", "Password (again)";
    PasswordShow: "Parolayı göster", "Show the password";
    PasswordMismatch: "Parolalar aynı değil", "The passwords do not match";
    WrongPassword: "Parola yanlış", "Wrong password";
    Sealed: "Şifrelendi: {0}", "Encrypted: {0}";
    Unsealed: "Şifresi kaldırıldı: {0}", "Encryption removed: {0}";
    SealFailed: "{0} için şifre işlemi yapılamadı: {1}", "The encryption of {0} could not be changed: {1}";
    SealSaveFirst: "Önce dosyayı kaydedin.", "Save the file first.";
    SealedDamaged: "dosya bozuk ya da parolayla şifrelenmemiş", "the file is damaged or was not encrypted with a password";
    SealedTooLarge: "şifreli dosyalar en fazla 256 MB olabilir", "encrypted files can be 256 MB at most";
    FileExists: "{0} zaten var", "{0} already exists";
    RunSealed: "Şifreli dosya çalıştırılamaz.", "An encrypted file cannot be run.";
    // Sorular
    Cancel: "Vazgeç", "Cancel";
    Close: "Kapat", "Close";
    Go: "Git", "Go";
    DontSave: "Kaydetme", "Don't save";
    AskSave: "{0} kaydedilsin mi?", "Save {0}?";
    AskSaveBody: "Kaydetmezseniz değişiklikler kaybolur.", "Your changes will be lost if you don't save them.";
    AskQuit: "Çıkmadan önce bu dosyalar kaydedilsin mi?", "Save these files before exiting?";
    AskOverwrite: "Dosya diskte değişmiş", "The file changed on disk";
    AskOverwriteBody: "{0} başka bir program tarafından değiştirilmiş. Kaydederseniz o değişiklikler silinir.", "{0} was changed by another program. Saving will discard those changes.";
    Overwrite: "Üzerine yaz", "Overwrite";
    AskUtf8: "Bu kodlamayla kaydedilemiyor", "Cannot save in this encoding";
    AskUtf8Body: "Belgede {0} kodlamasında bulunmayan karakterler var. Dosyaya dokunulmadı.", "The document has characters that {0} cannot represent. The file was not touched.";
    SaveUtf8: "UTF-8 olarak kaydet", "Save as UTF-8";
    AskLossy: "Dosya kayıpsız yazılamıyor", "The file cannot be written back unchanged";
    AskLossyBody: "{0} bu kodlamayla açılırken bazı baytlar korunamadı. Üzerine kaydederseniz, değiştirmediğiniz yerler de değişebilir.", "Some bytes of {0} could not be preserved when it was opened with this encoding. Overwriting it may also change parts you did not edit.";
    LossyOpened: "{0}: bazı baytlar {1} kodlamasında korunamıyor; kaydetmek dosyayı değiştirir.", "{0}: some bytes cannot be preserved in {1}; saving will change the file.";
    AskChanged: "{0} yenilensin mi?", "Reload {0}?";
    AskReload: "{0} yeniden yüklensin mi?", "Reload {0}?";
    AskReloadBody: "Kaydedilmemiş değişiklikler kaybolur.", "Unsaved changes will be lost.";
    ReloadDiscard: "Yeniden yükle, değişiklikleri at", "Reload and discard changes";
    Reload: "Yeniden yükle", "Reload";
    KeepMine: "Bendekini koru", "Keep mine";
    AskQuitAnyway: "Kaydedilmemiş içerik yedeklenemedi", "Unsaved content could not be backed up";
    QuitAnyway: "Yine de çık", "Exit anyway";
    AlertChanged: "Bu dosya başka bir program tarafından değiştirildi.", "This file was changed by another program.";
    AlertChangedDirty: "Bu dosya başka bir program tarafından değiştirildi; sizde de kaydedilmemiş değişiklikler var.", "This file was changed by another program, and you have unsaved changes.";
    AlertDeleted: "Bu dosya diskten silindi. İçeriği yalnızca burada duruyor.", "This file was deleted from disk. Its content now exists only here.";
    // Bildirimler
    OpenFailed: "{0} açılamadı: {1}", "Could not open {0}: {1}";
    SaveFailed: "{0} kaydedilemedi: {1}", "Could not save {0}: {1}";
    FileMissing: "Dosya bulunamadı: {0}", "File not found: {0}";
    AlreadyOpen: "{0} başka bir sekmede açık; üzerine kaydedilmedi.", "{0} is open in another tab; it was not overwritten.";
    NotOnDisk: "Belge henüz diske kaydedilmedi.", "The document has not been saved to disk yet.";
    StillIndexing: "Dosya hâlâ indeksleniyor; bitince düzenlenebilir.", "The file is still being indexed; it can be edited when that finishes.";
    InternalError: "iç hata", "internal error";
    BackupUnread: "Kaydedilmemiş bir içerik geri yüklenemedi; sonraki açılışta yeniden denenecek: {0}", "Some unsaved content could not be restored; it will be tried again next time: {0}";
    OperationFailed: "İşlem yapılamadı: {0}", "The operation failed: {0}";
    DocumentChanged: "Belge bu sırada değişti; işlem uygulanmadı.", "The document changed meanwhile; nothing was applied.";
    SettingsCorrupt: "Ayar dosyası bozuktu; {0} olarak saklandı ve varsayılanlar kullanıldı.", "The settings file was corrupt; it was kept as {0} and defaults are used.";
    SettingsUnreadable: "Ayarlar okunamadı veya yazılamadı: {0}", "Settings could not be read or written: {0}";
    SessionFailed: "Oturum klasörü kullanılamıyor; kaydedilmemiş içerik yedeklenmeyecek: {0}", "The session folder is unavailable; unsaved content will not be backed up: {0}";
    BackupFailed: "Kaydedilmemiş içerik yedeklenemedi: {0}", "Unsaved content could not be backed up: {0}";
}

impl Lang {
    /// Sistemin kendi adlarıyla arayüz metni.
    pub fn t(self, key: T) -> &'static str {
        let own = if cfg!(target_os = "macos") {
            match key {
                T::Reveal => Some(("Finder'da göster", "Reveal in Finder")),
                T::KeyAltMenus => Some((
                    "⌥ tek başına karakter yazar; ⌘ ile birlikte kullanın",
                    "⌥ alone types characters; combine it with ⌘",
                )),
                T::KeyNeedsCtrl => Some((
                    "⌘ ile birlikte bir tuş veya F1-F24 kullanın",
                    "Use a key together with ⌘, or F1-F24",
                )),
                _ => None,
            }
        } else if cfg!(not(windows)) && key == T::Reveal {
            Some(("Dosya yöneticisinde göster", "Show in file manager"))
        } else {
            None
        };
        let own = own.or_else(|| {
            let hint = (
                "Kapalıysa sistemin terminal uygulamasında açılır",
                "If off, terminals open in the terminal application of the system",
            );
            (cfg!(not(windows)) && key == T::TerminalInsideHint).then_some(hint)
        });
        match (own, self) {
            (Some((tr, _)), Self::Tr) => tr,
            (Some((_, en)), Self::En) => en,
            _ => self.text(key),
        }
    }
    pub fn is_turkish(self) -> bool {
        self == Self::Tr
    }
    pub fn other(self) -> Self {
        match self {
            Self::Tr => Self::En,
            Self::En => Self::Tr,
        }
    }
    /// Windows görüntü dili Türkçe ise Türkçe.
    #[cfg(windows)]
    pub fn system() -> Self {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            safe fn GetUserDefaultUILanguage() -> u16;
        }
        // Alt 10 bit birincil dildir; LANG_TURKISH = 0x1F.
        if GetUserDefaultUILanguage() & 0x3FF == 0x1F {
            Self::Tr
        } else {
            Self::En
        }
    }
    #[cfg(target_os = "macos")]
    pub fn system() -> Self {
        let first = objc2_foundation::NSLocale::preferredLanguages().firstObject();
        match first {
            Some(l) if l.to_string().starts_with("tr") => Self::Tr,
            _ => Self::En,
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn system() -> Self {
        let set = |k| std::env::var(k).ok().filter(|v| !v.is_empty());
        let lang = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
        match lang {
            Some(l) if l.starts_with("tr") => Self::Tr,
            _ => Self::En,
        }
    }
}

/// `{0}`, `{1}` yer tutucularını doldurur. Değerlerin içindeki `{0}` yeniden işlenmez.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let digit = rest.as_bytes().get(i + 1).map(|b| b.wrapping_sub(b'0') as usize);
        let arg = digit.and_then(|d| args.get(d));
        if let (Some(a), Some(b'}')) = (arg, rest.as_bytes().get(i + 2)) {
            out.push_str(a);
            rest = &rest[i + 3..];
        } else {
            out.push('{');
            rest = &rest[i + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// Binlik ayraçlı sayı; dar bölünmez boşluk her iki dilde de okunur.
pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() * 2);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_match_between_languages() {
        for &k in ALL {
            for n in 0..3 {
                let p = format!("{{{n}}}");
                assert_eq!(Lang::Tr.t(k).contains(&p), Lang::En.t(k).contains(&p), "{k:?}");
            }
            // Yer tutucu numarasız yazılırsa doldurulmaz.
            assert!(
                !Lang::Tr.t(k).contains("{}") && !Lang::En.t(k).contains("{}"),
                "{k:?}"
            );
            assert!(!Lang::Tr.t(k).is_empty() && !Lang::En.t(k).is_empty());
        }
    }

    #[test]
    fn fill_and_number() {
        assert_eq!(fill("{1}-{0}-{2}-{", &["a{1}", "b"]), "b-a{1}-{2}-{");
        assert_eq!(number(1234567), "1\u{a0}234\u{a0}567");
        assert_eq!(number(123), "123");
    }
}
