use super::*;
use syntect::parsing::SyntaxDefinition;

/// Kaynak değişince: `RP_SYNTAX_REGEN=1 cargo test -p rp-syntax custom_dump`.
#[test]
fn custom_dump_is_current() {
    let mut builder = SyntaxSet::new().into_builder();
    for source in [
        include_str!("../assets/PowerShell.sublime-syntax"),
        include_str!("../assets/VisualBasic.sublime-syntax"),
        include_str!("../assets/Http.sublime-syntax"),
    ] {
        builder.add(SyntaxDefinition::load_from_str(source, true, None).unwrap());
    }
    let fresh = syntect::dumps::dump_binary(&builder.build());
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/custom.packdump");
    if std::env::var_os("RP_SYNTAX_REGEN").is_some() {
        std::fs::write(path, &fresh).unwrap();
    }
    assert!(
        std::fs::read(path).unwrap() == fresh,
        "döküm eski; RP_SYNTAX_REGEN=1 ile yenileyin"
    );
}

#[test]
fn list_is_sorted_and_plain_text_is_first() {
    let all = languages();
    assert_eq!(all[0], PLAIN_TEXT);
    assert!(all.len() > 150);
    assert!(
        all[1..]
            .windows(2)
            .all(|w| w[0].name.to_lowercase() < w[1].name.to_lowercase())
    );
    assert!(all[1..].iter().all(|l| grammar(*l).is_some()));
    for (from, to) in RENAMED {
        assert!(
            by_syntect_name(from) && grammar(named(to).unwrap()).is_some(),
            "{from}"
        );
    }
}

fn by_syntect_name(name: &str) -> bool {
    bundled().find_syntax_by_name(name).is_some()
}

#[test]
fn line_comments() {
    for (name, comment) in [
        ("Rust", "//"),
        ("C", "//"),
        ("C++", "//"),
        ("C#", "//"),
        ("Java", "//"),
        ("JavaScript", "//"),
        ("TypeScript", "//"),
        ("TypeScript JSX", "//"),
        ("Go", "//"),
        ("Python", "#"),
        ("Ruby", "#"),
        ("Shell (Bash)", "#"),
        ("PowerShell", "#"),
        ("SQL", "--"),
        ("YAML", "#"),
        ("TOML", "#"),
        ("INI", ";"),
        ("Lua", "--"),
        ("Batch", "REM"),
        ("Visual Basic", "'"),
        ("PHP", "//"),
        ("Kotlin", "//"),
        ("Swift", "//"),
        ("Perl", "#"),
        ("R", "#"),
        ("Dockerfile", "#"),
        ("Makefile", "#"),
        ("Haskell", "--"),
    ] {
        assert_eq!(named(name).unwrap().line_comment, Some(comment), "{name}");
    }
    assert_eq!(named("HTML").unwrap().line_comment, None);
}

/// Tablolardaki her ad gerçekten var olmalı; yoksa algılama sessizce düz metne düşer.
#[test]
fn override_targets_exist() {
    let source = include_str!("lang.rs");
    let section = |from: &str, to: &str| {
        let start = source.find(from).unwrap();
        &source[start..start + source[start..].find(to).unwrap()]
    };
    let mut targets: Vec<&str> = vec![];
    for text in [
        section("fn extension_override", "\n}"),
        section("fn file_name_override", "\n}"),
    ] {
        targets.extend(text.split("=> \"").skip(1).map(|t| t.split('"').next().unwrap()));
    }
    assert!(targets.len() > 20);
    for name in targets {
        assert!(named(name).is_some(), "{name}");
    }
    // Yorum tablosundaki adlar da listede olmalı.
    for name in section("fn line_comment", "\n}").split('"').skip(1).step_by(2) {
        if name.chars().next().is_some_and(char::is_alphabetic) && !["REM", "C"].contains(&name) {
            assert!(named(name).is_some(), "{name}");
        }
    }
}

#[test]
fn detection_table() {
    for (path, first_line, expected) in [
        ("a.rs", "", "Rust"),
        ("A.RS", "", "Rust"),
        ("a.py", "", "Python"),
        ("a.c", "", "C"),
        ("a.h", "", "C++"),
        ("a.cpp", "", "C++"),
        ("a.cs", "", "C#"),
        ("a.fs", "", "F#"),
        ("a.java", "", "Java"),
        ("a.js", "", "JavaScript"),
        ("a.mjs", "", "JavaScript"),
        ("a.ts", "", "TypeScript"),
        ("a.tsx", "", "TypeScript JSX"),
        ("a.vue", "", "Vue Component"),
        ("a.json", "", "JSON"),
        ("a.jsonc", "", "JSON"),
        ("tsconfig.JSONC", "", "JSON"),
        ("a.log", "", "Log"),
        ("app.log.1", "", "Log"),
        ("app.log.2026-01-01", "", "Log"),
        ("a.csproj", "", "XML"),
        ("a.sqlproj", "", "XML"),
        ("web.config", "<?xml version=\"1.0\"?>", "XML"),
        ("web.config", "", "XML"),
        ("app.config", "[core]", "INI"),
        ("a.sln", "", "INI"),
        ("a.slnx", "", "XML"),
        ("a.xaml", "", "XML"),
        ("a.svg", "", "XML"),
        ("a.ps1", "", "PowerShell"),
        ("a.PSM1", "", "PowerShell"),
        ("a.bat", "", "Batch"),
        ("a.CMD", "", "Batch"),
        ("a.vb", "", "Visual Basic"),
        ("a.vbs", "", "Visual Basic"),
        ("a.sql", "", "SQL"),
        ("a.yml", "", "YAML"),
        ("a.toml", "", "TOML"),
        ("Cargo.lock", "", "TOML"),
        ("a.ini", "", "INI"),
        ("a.reg", "", "INI"),
        ("a.conf", "", "INI"),
        ("nginx.conf", "", "Nginx"),
        (".editorconfig", "", "INI"),
        ("a.md", "", "Markdown"),
        ("a.html", "", "HTML"),
        ("a.cshtml", "", "HTML"),
        ("a.html.twig", "", "HTML (Twig)"),
        ("a.css", "", "CSS"),
        ("a.csv", "", "CSV"),
        ("a.http", "", "HTTP"),
        ("a.rest", "", "HTTP"),
        ("a.diff", "", "Diff"),
        ("a.lua", "", "Lua"),
        ("a.go", "", "Go"),
        ("go.mod", "", "Go Module"),
        ("a.rb", "", "Ruby"),
        ("a.sh", "", "Shell (Bash)"),
        (".bashrc", "", "Shell (Bash)"),
        ("Dockerfile", "", "Dockerfile"),
        ("dockerfile.dev", "", "Dockerfile"),
        ("Makefile", "", "Makefile"),
        ("CMakeLists.txt", "", "CMake"),
        (".gitignore", "", "Git Ignore"),
        (".env.local", "", "DotENV"),
        ("a.txt", "#!/bin/bash", "Plain Text"),
        ("not.unknownext", "", "Plain Text"),
        ("script", "#!/usr/bin/env python3", "Python"),
        ("script", "#!/usr/bin/env -S node --x", "JavaScript"),
        ("script", "#!/bin/sh", "Shell (Bash)"),
        ("script", "#!/usr/bin/perl -w", "Perl"),
        ("script", "#!/usr/bin/pwsh", "PowerShell"),
        ("dosya", "\u{feff}<?xml version=\"1.0\"?>", "XML"),
        ("dosya", "<!DOCTYPE html>", "HTML"),
        ("dosya", "<?php", "PHP"),
        ("dosya", "{\"a\": 1}", "JSON"),
        ("dosya", "diff --git a/x b/x", "Diff"),
        ("dosya", "merhaba", "Plain Text"),
        ("c", "", "Plain Text"),
        ("", "", "Plain Text"),
    ] {
        let found = detect(Some(Path::new(path)), first_line);
        assert_eq!(found.name, expected, "{path:?} {first_line:?}");
    }
    assert_eq!(detect(None, ""), PLAIN_TEXT);
    assert_eq!(detect(None, "<?xml version='1.0'?>").name, "XML");
    assert_eq!(detect(None, &"ğ".repeat(5000)), PLAIN_TEXT);
}
