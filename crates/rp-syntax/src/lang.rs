//! Dil kayıtları ve algılama. Söz dizimi kümesi ilk gereksinimde yüklenir.
use crate::{Language, PLAIN_TEXT};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// Bir dilin ayrıştırılması için gerekenler.
#[derive(Clone, Copy)]
pub struct Grammar {
    pub set: &'static SyntaxSet,
    pub syntax: &'static SyntaxReference,
}

struct Registry {
    languages: Vec<Language>,
    /// `languages` ile aynı sırada; `PLAIN_TEXT` hariç.
    grammars: Vec<Grammar>,
    by_name: HashMap<&'static str, usize>,
    /// Uzantı veya dosya adı → `languages` sırası. Hem özgün hem küçük harfli anahtarlar.
    by_ext: HashMap<String, usize>,
}

fn bundled() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

/// two-face'in saf Rust kümesinde bulunmayan diller. YAML derlemek ~60 ms sürdüğü için hazır
/// döküm yüklenir; kaynakları `assets/*.sublime-syntax` (yenileme: `tests::custom_dump_is_current`).
fn custom() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(|| {
        // Döküm testle doğrulanır; yüklenemezse yalnızca bu diller listede görünmez.
        syntect::dumps::from_reader(&include_bytes!("../assets/custom.packdump")[..]).unwrap_or_default()
    })
}

/// syntect adı → arayüzde görünen ad.
const RENAMED: &[(&str, &str)] = &[
    ("Bourne Again Shell (bash)", "Shell (Bash)"),
    ("Batch File", "Batch"),
    ("Comma Separated Values", "CSV"),
    ("Tab Separated Values", "TSV"),
    ("Semi-Colon Separated Values", "CSV (Semicolon)"),
    ("Pipe Separated Values", "CSV (Pipe)"),
    ("TypeScriptReact", "TypeScript JSX"),
    ("VimL", "Vim Script"),
    ("Gomod", "Go Module"),
    ("Gosum", "Go Checksums"),
    ("Requirements.txt", "Python Requirements"),
    ("log", "Log"),
    ("syslog", "Syslog"),
    ("nginx", "Nginx"),
    ("gnuplot", "Gnuplot"),
    ("jcl", "JCL"),
    ("jsonnet", "Jsonnet"),
    ("orgmode", "Org Mode"),
    ("varlink", "Varlink"),
];

/// Kullanıcıya anlamlı olmayan veya yalnızca başka dillerin parçası olan tanımlar.
const SKIPPED: &[&str] = &[
    "Plain Text",
    "Highlight non-printables",
    "Command Help",
    // Yerine istek dosyalarını da tanıyan kendi tanımımız kullanılır.
    "HTTP Request and Response",
    "Separated Values",
    "camlp4",
    "dir",
];

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut entries: Vec<(&'static str, Grammar)> = [bundled(), custom()]
            .into_iter()
            .flat_map(|set| set.syntaxes().iter().map(move |syntax| Grammar { set, syntax }))
            .filter(|g| !g.syntax.hidden && !SKIPPED.contains(&g.syntax.name.as_str()))
            .map(|g| {
                let name = g.syntax.name.as_str();
                let shown = RENAMED.iter().find(|(from, _)| *from == name);
                (shown.map_or(name, |(_, to)| to), g)
            })
            .collect();
        entries.sort_by_cached_key(|(name, _)| (name.to_lowercase(), *name));
        entries.dedup_by_key(|(name, _)| *name);

        let mut languages = vec![PLAIN_TEXT];
        let mut by_name = HashMap::from([(PLAIN_TEXT.name, 0)]);
        let mut by_ext = HashMap::new();
        for (i, (name, grammar)) in entries.iter().enumerate() {
            languages.push(Language {
                name,
                line_comment: line_comment(name),
            });
            by_name.insert(*name, i + 1);
            for ext in &grammar.syntax.file_extensions {
                by_ext.insert(ext.clone(), i + 1);
            }
        }
        // Küçük harfli anahtarlar özgün anahtarları ezmez.
        for (i, (_, grammar)) in entries.iter().enumerate() {
            for ext in &grammar.syntax.file_extensions {
                by_ext.entry(ext.to_lowercase()).or_insert(i + 1);
            }
        }
        Registry {
            languages,
            grammars: entries.into_iter().map(|(_, g)| g).collect(),
            by_name,
            by_ext,
        }
    })
}

pub fn languages() -> &'static [Language] {
    &registry().languages
}

/// Düz metin veya bilinmeyen dil için `None`; düz metinde hiçbir şey yüklenmez.
pub fn grammar(language: Language) -> Option<Grammar> {
    if language.name == PLAIN_TEXT.name {
        return None;
    }
    let r = registry();
    let index = *r.by_name.get(language.name)?;
    r.grammars.get(index.checked_sub(1)?).copied()
}

fn line_comment(name: &str) -> Option<&'static str> {
    Some(match name {
        "ActionScript" | "C" | "C#" | "C++" | "CMake C Header" | "CMake C++ Header" | "CUE" | "D"
        | "Dart" | "F#" | "GLSL" | "Go" | "Go Module" | "Graphviz (DOT)" | "Groovy" | "Java"
        | "JavaScript" | "JavaScript (Rails)" | "Jsonnet" | "Kotlin" | "Less" | "LiveScript"
        | "Objective-C" | "Objective-C++" | "Odin" | "Pascal" | "PHP" | "Protocol Buffer" | "QML"
        | "Rust" | "SCSS" | "Sass" | "Scala" | "Solidity" | "Stylus" | "Swift" | "SystemVerilog"
        | "TypeScript" | "TypeScript JSX" | "Typst" | "Verilog" | "WGSL" | "Zig" | "JSON" => "//",
        "AWK"
        | "Apache Conf"
        | "Authorized Keys"
        | "CMake"
        | "CMakeCache"
        | "Cabal"
        | "Caddyfile"
        | "CoffeeScript"
        | "Crontab"
        | "Crystal"
        | "Dockerfile"
        | "Dockerfile (with bash)"
        | "DotENV"
        | "Elixir"
        | "Fish"
        | "GDScript (Godot Engine)"
        | "Git Attributes"
        | "Git Commit"
        | "Git Config"
        | "Git Ignore"
        | "Git Mailmap"
        | "Git Rebase Todo"
        | "Gnuplot"
        | "GraphQL"
        | "HTTP"
        | "JQ"
        | "Java Properties"
        | "Julia"
        | "Known Hosts"
        | "Makefile"
        | "NSIS"
        | "Nginx"
        | "Nim"
        | "Ninja"
        | "Nix"
        | "Perl"
        | "PowerShell"
        | "Protocol Buffer (TEXT)"
        | "Puppet"
        | "Python"
        | "Python Requirements"
        | "R"
        | "Rego"
        | "Robot Framework"
        | "Ruby"
        | "Ruby on Rails"
        | "SSH Config"
        | "SSHD Config"
        | "Shell (Bash)"
        | "TOML"
        | "Tcl"
        | "Terraform"
        | "Varlink"
        | "Vyper"
        | "YAML"
        | "debsources"
        | "fstab"
        | "resolv" => "#",
        "Ada" | "AppleScript" | "Elm" | "Haskell" | "Idris" | "Lean 4" | "Literate Haskell" | "Lua"
        | "PureScript" | "SQL" | "SQL (Rails)" | "VHDL" => "--",
        "INI" | "Clojure" | "LLVM" | "Lisp" | "Racket" | "x86_64 Assembly" => ";",
        "BibTeX" | "Erlang" | "LaTeX" | "MATLAB" | "Rd (R Documentation)" | "TeX" => "%",
        "ASP" | "Visual Basic" => "'",
        "AsciiDoc (Asciidoctor)" => "//",
        "Batch" => "REM",
        "Fortran (Modern)" | "Fortran Namelist" => "!",
        "Fortran (Fixed Form)" => "C",
        "Vim Script" => "\"",
        "Groff/troff" | "Manpage" => ".\\\"",
        "JCL" => "//*",
        "COBOL" | "ACUCOBOL" | "OpenCOBOL" => "*>",
        "Textile" => "###.",
        "reStructuredText" => "..",
        "Org Mode" => "#",
        _ => return None,
    })
}

/// syntect listelerinde eksik veya Windows'ta başka anlama gelen uzantılar (küçük harf).
fn extension_override(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "h" => "C++",
        "fs" => "F#",
        "tfstate" => "JSON",
        "mjs" | "cjs" | "es6" | "jsm" => "JavaScript",
        "jsx" => "TypeScript JSX",
        "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" | "webmanifest" | "har" | "map"
        | "code-workspace" | "avsc" | "json" => "JSON",
        "config" | "csproj" | "vbproj" | "fsproj" | "vcxproj" | "props" | "targets" | "resx" | "nuspec"
        | "manifest" | "slnx" | "axaml" | "xaml" | "wsdl" | "xsl" | "xhtml" | "filters" | "user"
        | "ruleset" | "plist" | "kml" | "gpx" | "vsixmanifest" | "ps1xml" | "wxs" | "wxi" | "wxl"
        | "xliff" | "xlf" | "resw" | "dbml" | "edmx" | "rdlc" | "rdl" | "atom" => "XML",
        "sln" | "conf" | "cnf" | "inf" | "service" | "timer" | "socket" | "npmrc" | "prefs" | "theme" => {
            "INI"
        }
        "cshtml" | "vbhtml" | "razor" | "aspx" | "ascx" | "master" | "htm" | "hta" => "HTML",
        "ksh" | "command" | "zsh-theme" => "Shell (Bash)",
        "psm1" | "psd1" | "ps1" => "PowerShell",
        "vb" | "vbs" | "bas" | "vba" => "Visual Basic",
        "csv" => "CSV",
        "rest" => "HTTP",
        "hlsl" | "fx" | "cu" | "cuh" | "ino" | "ixx" | "cppm" | "tpp" => "C++",
        "mdx" => "Markdown",
        "eyaml" | "clang-format" | "clang-tidy" => "YAML",
        "psql" | "pgsql" | "tsql" | "plsql" | "pks" | "pkb" | "prc" => "SQL",
        "err" | "out" => "Log",
        "txt" | "text" | "nfo" | "tab" | "help" | "dir" | "group" => PLAIN_TEXT.name,
        _ if ext.ends_with("proj") => "XML",
        _ => return None,
    })
}

fn file_name_override(name: &str) -> Option<&'static str> {
    Some(match name {
        "nginx.conf" => "Nginx",
        "httpd.conf" | "apache2.conf" => "Apache Conf",
        "yarn.lock" | ".clang-format" | ".clang-tidy" => "YAML",
        ".dockerignore" | ".npmignore" | ".prettierignore" | ".eslintignore" => "Git Ignore",
        ".babelrc" | ".eslintrc" | ".prettierrc" | ".jshintrc" | "composer.lock" | "flake.lock" => "JSON",
        ".npmrc" => "INI",
        ".gitconfig" => "Git Config",
        "containerfile" => "Dockerfile",
        "cmakecache.txt" => "CMakeCache",
        "vagrantfile" => "Ruby",
        _ if name.starts_with("dockerfile.") => "Dockerfile",
        _ if name.starts_with("makefile.") => "Makefile",
        _ if name.starts_with(".env.") => "DotENV",
        _ => return None,
    })
}

fn named(name: &str) -> Option<Language> {
    if name == PLAIN_TEXT.name {
        return Some(PLAIN_TEXT);
    }
    let r = registry();
    r.by_name.get(name).map(|&i| r.languages[i])
}

fn by_extension(ext: &str) -> Option<Language> {
    let r = registry();
    let found = r.by_ext.get(ext).or_else(|| r.by_ext.get(&ext.to_lowercase()));
    found.map(|&i| r.languages[i])
}

fn by_path(path: &Path, first_line: &str) -> Option<Language> {
    let name = path.file_name()?.to_string_lossy();
    let lower = name.to_lowercase();
    if let Some(found) = file_name_override(&lower) {
        return named(found);
    }
    // En uzun uzantıdan kısaya: "a.html.twig" → "html.twig", "twig".
    let mut suffixes = lower.match_indices('.').map(|(i, _)| (i, &lower[i + 1..]));
    let last_ext = lower.rfind('.').map(|i| &lower[i + 1..]);
    // Tam ad: "Makefile", ".bashrc", "Cargo.lock". `.txt` dosyaları kümeyi yüklemeden düz metindir;
    // bilinen birkaç ad ayrıktır. Kısa ad ("c", "h") uzantı sanılmasın.
    let known_txt = ["cmakelists.txt", "requirements.txt", "todo.txt"].contains(&lower.as_str());
    if name.len() > 2
        && (last_ext != Some("txt") || known_txt)
        && let Some(found) = by_extension(&name)
    {
        return Some(found);
    }
    if last_ext == Some("config") && !first_line.is_empty() && !first_line.trim_start().starts_with('<') {
        return named("INI");
    }
    // Döndürülmüş günlükler: "app.log.1", "app.log.2024-01-01".
    if let Some((_, rotated)) = lower.rsplit_once(".log.")
        && rotated.starts_with(|c: char| c.is_ascii_digit())
    {
        return named("Log");
    }
    suffixes.find_map(|(at, ext)| {
        if let Some(found) = extension_override(ext) {
            return named(found);
        }
        // Büyük harfe duyarlı kayıtlar (".C", ".R") için özgün yazım denenir.
        let original = name.get(at + 1..).unwrap_or(ext);
        by_extension(original)
    })
}

fn by_first_line(line: &str) -> Option<Language> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let line = &line[..line.floor_char_boundary(512)];
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("<?xml") {
        return named("XML");
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
        return named("HTML");
    }
    if lower.starts_with("<?php") {
        return named("PHP");
    }
    if trimmed.starts_with("{\"") || trimmed.starts_with("[{") || trimmed == "{" {
        return named("JSON");
    }
    if trimmed == "---" {
        return named("YAML");
    }
    if let Some(command) = trimmed.strip_prefix("#!") {
        // "/usr/bin/env -S python3 -u" → "python3"
        let program = command
            .split_whitespace()
            .map(|word| word.rsplit(['/', '\\']).next().unwrap_or(word))
            .find(|word| *word != "env" && !word.starts_with('-') && !word.contains('='))?;
        let program = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        return match program {
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "ash" => named("Shell (Bash)"),
            "pwsh" | "powershell" => named("PowerShell"),
            "python" | "pypy" | "uv" => named("Python"),
            "node" | "nodejs" | "bun" => named("JavaScript"),
            "deno" | "ts-node" | "tsx" => named("TypeScript"),
            "awk" | "gawk" => named("AWK"),
            "Rscript" => named("R"),
            "lua" | "luajit" => named("Lua"),
            "php" => named("PHP"),
            "groovy" => named("Groovy"),
            _ => by_syntect_first_line(line),
        };
    }
    by_syntect_first_line(line)
}

fn by_syntect_first_line(line: &str) -> Option<Language> {
    let syntax = bundled().find_syntax_by_first_line(line)?;
    let r = registry();
    let index = r.grammars.iter().position(|g| g.syntax.name == syntax.name)?;
    Some(r.languages[index + 1])
}

pub fn detect(path: Option<&Path>, first_line: &str) -> Language {
    // En sık durum (.txt ve boş yeni belge) söz dizimi kümesini yüklemeden sonuçlanır.
    if path.is_none() && first_line.trim().is_empty() {
        return PLAIN_TEXT;
    }
    path.and_then(|p| by_path(p, first_line))
        .or_else(|| by_first_line(first_line))
        .unwrap_or(PLAIN_TEXT)
}

#[cfg(test)]
#[path = "lang_tests.rs"]
mod tests;
