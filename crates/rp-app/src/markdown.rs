//! Markdown metnini önizlemenin çizeceği bloklara çevirir.
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, OffsetIter, Options, Parser, Tag, TagEnd,
};
use std::rc::Rc;

/// Bundan derin iç içe geçme çizilmez; kötü niyetli dosya yığını taşırmasın.
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<Rc<str>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub style: Style,
}

pub type Inline = Vec<Run>;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Görev listesindeki kutunun durumu.
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Info,
    Tip,
    Important,
    Warning,
    Caution,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Inline),
    Para(Inline),
    Code {
        lang: String,
        text: String,
    },
    Quote(Option<Note>, Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<Item>,
    },
    Table {
        align: Vec<Alignment>,
        /// İlk satır başlıktır.
        rows: Vec<Vec<Inline>>,
    },
    Rule,
}

/// En üst düzeydeki blok ve kaynaktaki başlangıcı.
#[derive(Clone, Debug, PartialEq)]
pub struct Top {
    pub at: usize,
    pub block: Block,
}

struct Reader<'a> {
    it: OffsetIter<'a>,
}

pub fn parse(text: &str) -> Vec<Top> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let it = Parser::new_ext(text, options).into_offset_iter();
    Reader { it }.blocks(0, &mut None)
}

/// Başlıkların düzeyi, düz metni ve kaynaktaki yeri; alıntı ve listedekiler dahil.
pub fn headings(text: &str) -> Vec<(u8, String, std::ops::Range<usize>)> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut out = vec![];
    let mut open: Option<(u8, String, std::ops::Range<usize>)> = None;
    for (e, at) in Parser::new_ext(text, options).into_offset_iter() {
        match e {
            Event::Start(Tag::Heading { level, .. }) => {
                let line = text[at.clone()].lines().next().unwrap_or_default();
                open = Some((level as u8, String::new(), at.start..at.start + line.len()));
            }
            Event::End(TagEnd::Heading(_)) => out.extend(open.take().filter(|h| !h.1.trim().is_empty())),
            Event::Text(t) | Event::Code(t) => {
                if let Some(h) = &mut open {
                    h.1.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(h) = &mut open {
                    h.1.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}

fn plain(tops: Vec<Top>) -> Vec<Block> {
    tops.into_iter().map(|t| t.block).collect()
}

fn push(out: &mut Inline, text: &str, style: &Style) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(r) if r.style == *style => r.text.push_str(text),
        _ => out.push(Run {
            text: text.to_owned(),
            style: style.clone(),
        }),
    }
}

/// Etiketler atılır, aradaki yazı kalır; `<br>` satır atlatır.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if rest.starts_with("<!--") {
            let Some(end) = rest.find("-->") else { return out };
            rest = &rest[end + 3..];
            continue;
        }
        if rest.get(..3).is_some_and(|t| t.eq_ignore_ascii_case("<br")) {
            out.push('\n');
        }
        let Some(end) = rest.find('>') else { return out };
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

impl Reader<'_> {
    /// Açık etiketin kapanışına kadar atlar.
    fn skip(&mut self) {
        let mut depth = 1;
        for (e, _) in self.it.by_ref() {
            match e {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return;
            }
        }
    }

    /// Kapanışa kadar düz yazı (kod bloğu, HTML).
    fn raw(&mut self) -> String {
        let mut out = String::new();
        for (e, _) in self.it.by_ref() {
            match e {
                Event::End(_) => break,
                Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => out.push_str(&t),
                _ => {}
            }
        }
        out
    }

    fn inline(&mut self, depth: usize) -> Inline {
        let mut out = vec![];
        while let Some((e, _)) = self.it.next() {
            if matches!(e, Event::End(_)) {
                break;
            }
            self.inline_event(e, &Style::default(), &mut out, depth);
        }
        out
    }

    fn inline_event(&mut self, e: Event<'_>, style: &Style, out: &mut Inline, depth: usize) {
        let tag = match e {
            Event::Text(t) | Event::InlineMath(t) | Event::DisplayMath(t) => return push(out, &t, style),
            Event::Code(t) => {
                let code = Style {
                    code: true,
                    ..style.clone()
                };
                return push(out, &t, &code);
            }
            Event::SoftBreak => return push(out, " ", style),
            Event::HardBreak => return push(out, "\n", style),
            Event::Html(t) | Event::InlineHtml(t) => return push(out, &strip_tags(&t), style),
            Event::Start(tag) => tag,
            _ => return,
        };
        if depth > MAX_DEPTH {
            return self.skip();
        }
        let mut inner = style.clone();
        let mut image = None;
        match tag {
            Tag::Strong => inner.bold = true,
            Tag::Emphasis => inner.italic = true,
            Tag::Strikethrough => inner.strike = true,
            Tag::Link { dest_url, .. } => inner.link = Some(Rc::from(&*dest_url)),
            Tag::Image { dest_url, .. } => {
                // Resmin yerinde adı durur; tıklanınca açılır.
                if inner.link.is_none() {
                    inner.link = Some(Rc::from(&*dest_url));
                }
                inner.italic = true;
                image = Some((out.len(), dest_url));
            }
            _ => {}
        }
        let before = out.iter().map(|r| r.text.len()).sum::<usize>();
        while let Some((e, _)) = self.it.next() {
            if matches!(e, Event::End(_)) {
                break;
            }
            self.inline_event(e, &inner, out, depth + 1);
        }
        if let Some((_, url)) = image
            && out.iter().map(|r| r.text.len()).sum::<usize>() == before
        {
            push(out, url.rsplit('/').next().unwrap_or(&url), &inner);
        }
    }

    /// Kapanışa kadar bloklar. Sıkı listelerde yazı paragrafsız gelir; araya giren satır içi
    /// olaylar tek paragrafta toplanır.
    fn blocks(&mut self, depth: usize, task: &mut Option<bool>) -> Vec<Top> {
        let mut out: Vec<Top> = vec![];
        let mut loose: Option<(usize, Inline)> = None;
        while let Some((e, r)) = self.it.next() {
            let at = r.start;
            let block = match e {
                Event::End(_) => break,
                Event::TaskListMarker(on) => {
                    *task = Some(on);
                    continue;
                }
                Event::Rule => Some(Block::Rule),
                Event::Start(tag) if is_block(&tag) => {
                    if let Some((at, i)) = loose.take() {
                        out.push(Top {
                            at,
                            block: Block::Para(i),
                        });
                    }
                    if depth > MAX_DEPTH {
                        self.skip();
                        continue;
                    }
                    self.block(tag, depth)
                }
                e => {
                    let (_, i) = loose.get_or_insert_with(|| (at, vec![]));
                    self.inline_event(e, &Style::default(), i, depth);
                    continue;
                }
            };
            if let Some((at, i)) = loose.take() {
                out.push(Top {
                    at,
                    block: Block::Para(i),
                });
            }
            out.extend(block.map(|block| Top { at, block }));
        }
        if let Some((at, i)) = loose {
            out.push(Top {
                at,
                block: Block::Para(i),
            });
        }
        out.retain(|t| !matches!(&t.block, Block::Para(i) if i.is_empty()));
        out
    }

    fn block(&mut self, tag: Tag<'_>, depth: usize) -> Option<Block> {
        Some(match tag {
            Tag::Paragraph => {
                let mut task = None;
                // Gevşek görev listesinde kutu paragrafın içindedir; çağıran görmez, yazıya girer.
                let mut i = vec![];
                while let Some((e, _)) = self.it.next() {
                    match e {
                        Event::End(_) => break,
                        Event::TaskListMarker(on) => task = Some(on),
                        e => self.inline_event(e, &Style::default(), &mut i, depth),
                    }
                }
                if let Some(on) = task {
                    let mark = if on { "☑ " } else { "☐ " };
                    i.insert(
                        0,
                        Run {
                            text: mark.into(),
                            style: Style::default(),
                        },
                    );
                }
                Block::Para(i)
            }
            Tag::Heading { level, .. } => Block::Heading(
                match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                },
                self.inline(depth),
            ),
            Tag::BlockQuote(kind) => {
                let kind = kind.map(|k| match k {
                    BlockQuoteKind::Note => Note::Info,
                    BlockQuoteKind::Tip => Note::Tip,
                    BlockQuoteKind::Important => Note::Important,
                    BlockQuoteKind::Warning => Note::Warning,
                    BlockQuoteKind::Caution => Note::Caution,
                });
                Block::Quote(kind, plain(self.blocks(depth + 1, &mut None)))
            }
            Tag::CodeBlock(kind) => {
                let lang = match &kind {
                    CodeBlockKind::Fenced(info) => {
                        let first = info.split([' ', ',', '{']).next().unwrap_or_default();
                        first.to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                code(lang, self.raw())
            }
            Tag::MetadataBlock(_) => code("yaml".into(), self.raw()),
            Tag::HtmlBlock => {
                let text = strip_tags(&self.raw());
                let lines: Vec<_> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                let mut i = vec![];
                push(&mut i, &lines.join("\n"), &Style::default());
                Block::Para(i)
            }
            Tag::List(start) => {
                let mut items = vec![];
                while let Some((e, _)) = self.it.next() {
                    match e {
                        Event::Start(_) => {
                            let mut task = None;
                            let blocks = plain(self.blocks(depth + 1, &mut task));
                            items.push(Item { task, blocks });
                        }
                        Event::End(TagEnd::List(_)) => break,
                        _ => {}
                    }
                }
                Block::List { start, items }
            }
            Tag::Table(align) => {
                let mut rows = vec![];
                while let Some((e, _)) = self.it.next() {
                    match e {
                        Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(vec![]),
                        Event::Start(Tag::TableCell) => {
                            let cell = self.inline(depth);
                            if let Some(r) = rows.last_mut() {
                                r.push(cell);
                            }
                        }
                        Event::End(TagEnd::Table) => break,
                        _ => {}
                    }
                }
                Block::Table { align, rows }
            }
            _ => {
                self.skip();
                return None;
            }
        })
    }
}

fn code(lang: String, mut text: String) -> Block {
    while text.ends_with(['\n', '\r']) {
        text.pop();
    }
    Block::Code { lang, text }
}

fn is_block(t: &Tag<'_>) -> bool {
    !matches!(
        t,
        Tag::Strong
            | Tag::Emphasis
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

pub fn text_of(i: &Inline) -> String {
    i.iter().map(|r| r.text.as_str()).collect()
}

/// Başlığın `#bağlantı` adı; GitHub'ın kuralıyla.
pub fn slug(i: &Inline) -> String {
    text_of(i)
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// `%20` gibi kaçışları çözer; çözülemeyen aynen kalır.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()));
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks(s: &str) -> Vec<Block> {
        plain(parse(s))
    }
    fn para(s: &str) -> Inline {
        match blocks(s).remove(0) {
            Block::Para(i) => i,
            b => panic!("{b:?}"),
        }
    }

    #[test]
    fn inline_styles() {
        let i = para("a **b *c*** `d` ~~e~~ [f](http://x)\ng  \nh<br>i");
        let marks: Vec<_> = i
            .iter()
            .map(|r| {
                let s = &r.style;
                let flags = [s.bold, s.italic, s.code, s.strike, s.link.is_some()];
                (r.text.as_str(), flags.map(u8::from))
            })
            .collect();
        assert_eq!(
            marks,
            [
                ("a ", [0, 0, 0, 0, 0]),
                ("b ", [1, 0, 0, 0, 0]),
                ("c", [1, 1, 0, 0, 0]),
                (" ", [0, 0, 0, 0, 0]),
                ("d", [0, 0, 1, 0, 0]),
                (" ", [0, 0, 0, 0, 0]),
                ("e", [0, 0, 0, 1, 0]),
                (" ", [0, 0, 0, 0, 0]),
                ("f", [0, 0, 0, 0, 1]),
                (" g\nh\ni", [0, 0, 0, 0, 0]),
            ]
        );
        assert_eq!(text_of(&para("![](img/logo.png) ![ad](b.png)")), "logo.png ad");
    }

    #[test]
    fn structure_and_positions() {
        let text = "---\nk: v\n---\n# Bir\n\n- [x] a\n- b\n  1. c\n\n> [!TIP]\n> d\n\n```rs x\nfn a() {}\n```\n\n|h|i|\n|-|:-:|\n|1|2|\n\n***\n\n<p align=\"center\">\n  <b>html</b>\n</p>\n";
        let tops = parse(text);
        let starts: Vec<_> = tops.iter().map(|t| text[..t.at].lines().count()).collect();
        assert_eq!(starts, [0, 3, 5, 9, 12, 16, 20, 22]);
        let b = plain(tops);
        assert!(matches!(&b[0], Block::Code { lang, text } if lang == "yaml" && text == "k: v"));
        assert!(matches!(&b[1], Block::Heading(1, i) if text_of(i) == "Bir"));
        let Block::List { start: None, items } = &b[2] else {
            panic!("{:?}", b[2]);
        };
        assert_eq!([items[0].task, items[1].task], [Some(true), None]);
        assert!(matches!(
            &items[1].blocks[..],
            [Block::Para(_), Block::List { start: Some(1), .. }]
        ));
        assert!(matches!(&b[3], Block::Quote(Some(Note::Tip), q) if q.len() == 1));
        assert!(matches!(&b[4], Block::Code { lang, text } if lang == "rs" && text == "fn a() {}"));
        assert!(matches!(&b[5], Block::Table { rows, align } if rows.len() == 2 && align.len() == 2));
        assert_eq!(b[6], Block::Rule);
        assert!(matches!(&b[7], Block::Para(i) if text_of(i) == "html"));
    }

    #[test]
    fn headings_are_listed_with_their_places() {
        let text = "---\na: b\n---\n# Bir `iki`\n\nx\n\nÜç\n===\n\n```\n# kod\n```\n### *Dört*\n#\n";
        let all = headings(text);
        let show: Vec<_> = all.iter().map(|h| (h.0, &*h.1, &text[h.2.clone()])).collect();
        let want = [
            (1, "Bir iki", "# Bir `iki`"),
            (1, "Üç", "Üç"),
            (3, "Dört", "### *Dört*"),
        ];
        assert_eq!(show, want);
    }

    #[test]
    fn hostile_nesting_is_cut() {
        for s in [
            ">".repeat(50_000) + "a",
            "- ".repeat(20_000) + "a",
            "*a **b ".repeat(20_000),
        ] {
            parse(&s);
        }
    }

    #[test]
    fn links() {
        assert_eq!(slug(&para("Çok Güzel, `Kod`!")), "çok-güzel-kod");
        assert_eq!(percent_decode("a%20b%C3%A7%zz%"), "a bç%zz%");
    }
}
