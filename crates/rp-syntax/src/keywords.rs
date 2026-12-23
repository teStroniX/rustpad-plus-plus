//! Sözcük tamamlamada önerilen anahtar sözcükler.

/// Dilin anahtar sözcükleri ve sık kullanılan yerleşik adları; bilinmeyen dilde boş.
pub fn keywords(language: &str) -> impl Iterator<Item = &'static str> {
    list(language).iter().flat_map(|l| l.split_ascii_whitespace())
}

const C: &str = "auto break case char const continue default define do double else enum extern float for goto if \
    include inline int long nullptr register restrict return short signed sizeof static struct switch \
    typedef union unsigned void volatile while bool true false NULL size_t int8_t int16_t int32_t int64_t \
    uint8_t uint16_t uint32_t uint64_t printf malloc free memcpy strlen ifdef ifndef endif pragma";
const CPP: &str = "alignas alignof and catch class concept consteval constexpr constinit const_cast co_await \
    co_return co_yield decltype delete dynamic_cast explicit export final friend mutable namespace new \
    noexcept not operator or override private protected public reinterpret_cast requires static_assert \
    static_cast template this thread_local throw try typeid typename using virtual std string vector map \
    unordered_map unique_ptr shared_ptr make_unique make_shared move cout endl optional";
const JS: &str = "async await break case catch class const continue debugger default delete do else export extends \
    false finally for from function get if import in instanceof let new null of return set static super \
    switch this throw true try typeof undefined var void while with yield console document window Array \
    Boolean Date Error JSON Map Math Number Object Promise RegExp Set String Symbol length prototype \
    constructor addEventListener querySelector setTimeout setInterval fetch require module exports";
const TS: &str = "abstract any as asserts boolean declare enum implements infer interface is keyof namespace never \
    number object override private protected public readonly satisfies string symbol type unique unknown \
    Partial Pick Omit Record Readonly Required ReturnType";
const CSS: &str = "align-content align-items align-self animation background background-color background-image border \
    border-bottom border-color border-left border-radius border-right border-top bottom box-shadow \
    box-sizing color column-gap content cursor display filter flex flex-direction flex-grow flex-shrink \
    flex-wrap float font font-family font-size font-weight gap grid grid-area grid-column grid-row \
    grid-template-columns grid-template-rows height justify-content justify-items left letter-spacing \
    line-height list-style margin margin-bottom margin-left margin-right margin-top max-height max-width \
    min-height min-width object-fit opacity order outline overflow overflow-x overflow-y padding \
    padding-bottom padding-left padding-right padding-top pointer-events position right text-align \
    text-decoration text-overflow text-transform top transform transition user-select vertical-align \
    visibility white-space width word-break z-index absolute auto block center fixed hidden important \
    inherit initial inline inline-block none relative solid space-between sticky transparent media \
    keyframes supports root hover active focus before after not nth-child";
const HTML: &str = "article aside audio body button canvas checkbox class code datalist details dialog div DOCTYPE \
    fieldset figure figcaption footer form head header hidden href html iframe image img input label \
    legend lang link main meta method name nav onclick ol option output placeholder progress readonly \
    rel required script section select span src strong style summary svg table target tbody td template \
    textarea tfoot thead title type ul value video width height charset content disabled";
const SQL: &str = "ADD ALL ALTER AND AS ASC BEGIN BETWEEN BIGINT BY CASCADE CASE CAST CHECK COALESCE COLUMN COMMIT \
    CONSTRAINT CONVERT COUNT CREATE CROSS CURRENT_TIMESTAMP DATABASE DATE DATETIME DECIMAL DECLARE \
    DEFAULT DELETE DESC DISTINCT DROP ELSE END EXEC EXECUTE EXISTS FALSE FOREIGN FROM FULL FUNCTION \
    GETDATE GROUP HAVING IDENTITY INDEX INNER INSERT INT INTEGER INTERSECT INTO ISNULL JOIN KEY LEFT \
    LIKE LIMIT MERGE NOLOCK NOT NULL NVARCHAR OFFSET ORDER OUTER OVER PARTITION PRIMARY PROCEDURE \
    REFERENCES REPLACE RETURN RETURNS RIGHT ROLLBACK ROW_NUMBER SCHEMA SELECT SET SUBSTRING SUM TABLE \
    THEN TOP TRANSACTION TRIGGER TRUE TRUNCATE UNION UNIQUE UPDATE USING VALUES VARCHAR VIEW WHEN WHERE \
    WHILE WITH";
const JAVA: &str = "abstract assert boolean break byte case catch char class const continue default double else enum \
    extends false final finally float for if implements import instanceof int interface long native new \
    null package permits private protected public record return sealed short static strictfp super switch \
    synchronized this throw throws transient true try var void volatile while yield String Integer Long \
    Boolean Object List ArrayList Map HashMap Optional Override System StringBuilder Exception println";
const CS: &str = "abstract async await base bool break byte case catch char checked class const continue decimal \
    default delegate double dynamic else enum event explicit extern false finally fixed float for foreach \
    get global goto if implicit in init int interface internal is lock long nameof namespace new null \
    object operator out override params partial private protected public readonly record ref required \
    return sbyte sealed set short sizeof stackalloc static string struct switch this throw true try \
    typeof uint ulong unchecked unsafe ushort using value var virtual void volatile when where while with \
    yield region endregion Console WriteLine Dictionary Enumerable Exception Guid DateTime List Task \
    IEnumerable ToString FirstOrDefault Select Where ToList";
const RUST: &str = "as async await break const continue crate dyn else enum extern false fn for if impl in let loop \
    match mod move mut pub ref return self Self static struct super trait true type unsafe use where while \
    bool char str String Vec Option Some None Result Ok Err Box Rc Arc HashMap HashSet i8 i16 i32 i64 \
    i128 isize u8 u16 u32 u64 u128 usize f32 f64 println format derive Debug Clone Copy Default PartialEq \
    unwrap expect iter collect into_iter to_string to_owned unwrap_or unwrap_or_default";
const PYTHON: &str = "and as assert async await break case class continue def del elif else except False finally for \
    from global if import in is lambda match None nonlocal not or pass raise return self True try while \
    with yield print len range str int float list dict set tuple bool bytes enumerate zip open super \
    isinstance property staticmethod classmethod sorted reversed __init__ __name__ __main__ Exception \
    ValueError TypeError KeyError";
const GO: &str = "break case chan const continue default defer else fallthrough for func go goto if import interface \
    map package range return select struct switch type var append bool byte cap close complex64 copy \
    delete error false float32 float64 int int32 int64 iota len make new nil panic print println recover \
    rune string true uint uint32 uint64 any context fmt Println Printf Errorf";
const PHP: &str = "abstract and array as break callable case catch class clone const continue declare default do echo \
    else elseif empty enum extends final finally fn for foreach function global goto if implements \
    include include_once instanceof interface isset list match namespace new null or print private \
    protected public readonly require require_once return static string switch this throw trait true try \
    unset use var while yield false count strlen str_replace in_array array_map array_filter __construct";
const RUBY: &str = "alias and attr_accessor attr_reader begin break case class def defined do else elsif end ensure \
    extend false for if in include initialize lambda module next nil not or private protected puts raise \
    redo require rescue retry return self super then true unless until when while yield";
const KOTLIN: &str = "abstract annotation as break by catch class companion const constructor continue crossinline data \
    do else enum external false final finally for fun get if import in infix init inline inner interface \
    internal is lateinit null object open operator out override package private protected public reified \
    return sealed set super suspend this throw true try typealias val var vararg when where while String \
    Int Long Boolean Double List Map println listOf mapOf mutableListOf";
const SWIFT: &str = "actor as associatedtype async await break case catch class continue default defer deinit do else \
    enum extension fallthrough false fileprivate final for func get guard if import in init inout internal \
    is lazy let mutating nil open operator override private protocol public repeat required rethrows \
    return self Self set some static struct subscript super switch throw throws true try typealias var \
    weak where while String Int Double Bool Array Dictionary Optional print";
const DART: &str = "abstract as assert async await break case catch class const continue covariant default deferred do \
    dynamic else enum export extends extension external factory false final finally for get if implements \
    import in interface is late library mixin new null operator part required rethrow return set static \
    super switch sync this throw true try typedef var void while with yield String int double bool List \
    Map Future Stream Widget BuildContext override build print";
const SCALA: &str = "abstract case catch class def do else enum extends extension false final finally for given if \
    implicit import lazy match new null object override package private protected return sealed super this \
    throw trait true try type using val var while with yield String Int Option Some None List Map Seq";
const SHELL: &str = "alias bg break case cd continue declare do done echo elif else esac eval exec exit export false fi \
    for function getopts if in local printf pwd read readonly return select set shift source test then \
    trap true type ulimit umask unalias unset until wait while awk cat chmod chown curl cut find grep \
    head mkdir sed sort tail tar touch xargs";
const POWERSHELL: &str = "Begin Break Catch Class Continue Data Do DynamicParam Else ElseIf End Exit Filter Finally For \
    ForEach From Function If In Param Process Return Switch Throw Trap Try Until Using While \
    CmdletBinding Mandatory Parameter Add-Content ConvertFrom-Json ConvertTo-Json Copy-Item ForEach-Object \
    Get-ChildItem Get-Command Get-Content Get-Date Get-Item Get-Process Get-Service Import-Module \
    Invoke-RestMethod Invoke-WebRequest Join-Path Move-Item New-Item New-Object Out-File Out-Null \
    Read-Host Remove-Item Select-Object Set-Content Set-Location Sort-Object Split-Path Start-Process \
    Start-Sleep Stop-Process Test-Path Where-Object Write-Error Write-Host Write-Output";
const BATCH: &str = "call cd cls copy del dir echo else endlocal errorlevel exist exit for goto if md mkdir move not off \
    pause popd pushd rd rem ren rmdir set setlocal enabledelayedexpansion shift start title type xcopy";
const LUA: &str = "and break do else elseif end false for function goto if in local nil not or repeat return then true \
    until while ipairs pairs print require self setmetatable string table tostring tonumber type";
const PERL: &str = "bless chomp close defined delete die each else elsif eval exists foreach for if join keys last \
    length local map my next open our package print printf push qw redo ref require return shift sort \
    split sprintf strict sub substr undef unless unshift until use values warn warnings while";
const PASCAL: &str = "and array as begin case class const constructor destructor div do downto else end except exit \
    finally for function if implementation in inherited initialization interface is mod nil not object of \
    or out override private procedure program property protected public published record repeat set string \
    then to try type unit until uses var virtual while with Integer Boolean String True False";
const VB: &str = "And As Boolean ByRef ByVal Call Case Catch Class Const Dim Do Double Each Else ElseIf End Enum Error \
    Exit False Finally For Friend Function Get Handles If Implements Imports In Inherits Integer Interface \
    Is Let Long Loop Me Mod Module MsgBox MustInherit MyBase Namespace New Next Not Nothing Object On \
    Option Or Overrides Private Property Protected Public ReDim Return Select Set Shared String Structure \
    Sub Then Throw To True Try Until While With";
const R: &str = "break else FALSE for function if in Inf library NA NaN next NULL repeat return TRUE while c cbind \
    data.frame factor lapply length list matrix mean names paste print rbind read.csv sapply seq sum \
    summary vector";
const DOCKER: &str = "ADD ARG AS CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL MAINTAINER ONBUILD RUN SHELL \
    STOPSIGNAL USER VOLUME WORKDIR";
const CMAKE: &str = "add_compile_options add_custom_command add_custom_target add_executable add_library \
    add_subdirectory cmake_minimum_required configure_file else elseif endforeach endfunction endif \
    endmacro enable_testing find_library find_package foreach function if include include_directories \
    install link_directories list macro message option project set set_target_properties string \
    target_compile_definitions target_compile_features target_compile_options target_include_directories \
    target_link_libraries target_sources PRIVATE PUBLIC INTERFACE REQUIRED CMAKE_CXX_STANDARD";
const JSON: &str = "true false null";
const YAML: &str = "true false null";

fn list(language: &str) -> &'static [&'static str] {
    match language {
        "C" | "Objective-C" => &[C],
        "C++" | "Objective-C++" => &[C, CPP],
        "C#" => &[CS],
        "Java" => &[JAVA],
        "Groovy" => &[JAVA],
        "JavaScript" | "JavaScript (Rails)" => &[JS],
        "TypeScript" | "TypeScript JSX" => &[JS, TS],
        "Vue Component" | "Svelte" => &[JS, HTML],
        "CSS" | "SCSS" | "Sass" | "Less" | "Stylus" => &[CSS],
        "HTML" => &[HTML, CSS, JS],
        "SQL" => &[SQL],
        "Rust" => &[RUST],
        "Python" => &[PYTHON],
        "Go" => &[GO],
        "PHP" => &[PHP, HTML],
        "Ruby" | "Ruby on Rails" => &[RUBY],
        "Kotlin" => &[KOTLIN],
        "Swift" => &[SWIFT],
        "Dart" => &[DART],
        "Scala" => &[SCALA],
        "Shell (Bash)" | "Fish" => &[SHELL],
        "PowerShell" => &[POWERSHELL],
        "Batch" => &[BATCH],
        "Lua" => &[LUA],
        "Perl" => &[PERL],
        "Pascal" => &[PASCAL],
        "Visual Basic" => &[VB],
        "R" => &[R],
        "Dockerfile" | "Dockerfile (with bash)" => &[DOCKER],
        "CMake" => &[CMAKE],
        "JSON" => &[JSON],
        "YAML" => &[YAML],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages;

    #[test]
    fn lists_belong_to_known_languages() {
        // Kaynaktaki her dil adı gerçekten listede olmalı.
        let source = include_str!("keywords.rs");
        let table = source.split("match language {").nth(1).unwrap();
        for line in table.lines().take_while(|l| !l.trim().starts_with("_ =>")) {
            let names = line.split("=>").next().unwrap();
            for name in names.split('"').skip(1).step_by(2) {
                assert!(languages().iter().any(|l| l.name == name), "{name}");
                assert!(keywords(name).count() > 2, "{name}");
            }
        }
        assert_eq!(keywords("Plain Text").count(), 0);
    }
}
