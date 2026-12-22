//! syntect kapsamlarını (scope) `TokenKind` değerine eşler. Metin karşılaştırması kapsam başına bir kez yapılır.
use crate::TokenKind::{self, *};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use syntect::parsing::Scope;

/// Kapsamın yığındaki etkisi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Raw {
    /// Rengi etkilemez; alttaki kapsam geçerli kalır.
    Pass,
    /// Dizgi içine gömülü kod: alttaki rengi sıfırlar.
    Reset,
    /// Eşleme anahtarı: içindeki dizgi `Property` olur.
    Key,
    Kind(TokenKind),
}

/// Yığının en üstündeki etkili tür.
pub fn effective(stack: &[Raw]) -> TokenKind {
    let mut string = false;
    for r in stack.iter().rev() {
        match *r {
            Raw::Pass => {}
            Raw::Kind(String) => string = true,
            Raw::Key => return Property,
            _ if string => return String,
            Raw::Reset => return Text,
            Raw::Kind(k) => return k,
        }
    }
    if string { String } else { Text }
}

#[derive(Default)]
pub struct ScopeHasher(u64);

impl Hasher for ScopeHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b.into());
        }
    }
    fn write_u64(&mut self, v: u64) {
        let x = (self.0 ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 32);
    }
}

#[derive(Default)]
pub struct KindCache(HashMap<Scope, Raw, BuildHasherDefault<ScopeHasher>>);

impl KindCache {
    pub fn get(&mut self, scope: Scope) -> Raw {
        *self
            .0
            .entry(scope)
            .or_insert_with(|| classify(&scope.build_string()))
    }
}

/// İlk eşleşen önek geçerlidir; özel olanlar genel olanlardan önce gelir.
const RULES: &[(&str, Raw)] = &[
    ("comment", Raw::Kind(Comment)),
    ("punctuation.definition.comment", Raw::Kind(Comment)),
    ("punctuation.definition.string", Raw::Kind(String)),
    ("punctuation.definition.heading", Raw::Kind(Heading)),
    ("punctuation.definition.annotation", Raw::Kind(Macro)),
    ("punctuation.decorator", Raw::Kind(Macro)),
    ("punctuation.definition.keyword", Raw::Pass),
    ("punctuation.definition.variable", Raw::Pass),
    ("punctuation.definition.constant", Raw::Pass),
    ("punctuation.definition.entity", Raw::Pass),
    ("punctuation.definition.preprocessor", Raw::Pass),
    ("punctuation.definition.inserted", Raw::Pass),
    ("punctuation.definition.deleted", Raw::Pass),
    ("punctuation", Raw::Kind(Punctuation)),
    ("constant.character", Raw::Kind(Escape)),
    ("constant.other.placeholder", Raw::Kind(Escape)),
    ("constant.numeric", Raw::Kind(Number)),
    ("constant", Raw::Kind(Constant)),
    ("string", Raw::Kind(String)),
    ("keyword.other.unit", Raw::Kind(Number)),
    ("keyword.name.ini", Raw::Kind(Property)),
    ("keyword.command.rem", Raw::Kind(Comment)),
    ("keyword.other.preprocessor", Raw::Kind(Macro)),
    ("keyword.control.preprocessor", Raw::Kind(Macro)),
    ("keyword.control.directive", Raw::Kind(Macro)),
    ("keyword.control.import.define", Raw::Kind(Macro)),
    ("keyword.control.import.include", Raw::Kind(Macro)),
    ("keyword.operator.word", Raw::Kind(Keyword)),
    ("keyword.operator.new", Raw::Kind(Keyword)),
    ("keyword.operator.expression", Raw::Kind(Keyword)),
    ("keyword.operator.logical.python", Raw::Kind(Keyword)),
    ("keyword.operator", Raw::Kind(Operator)),
    ("keyword", Raw::Kind(Keyword)),
    ("storage.type.primitive", Raw::Kind(Type)),
    ("storage.type.builtin", Raw::Kind(Type)),
    ("storage", Raw::Kind(Keyword)),
    ("entity.name.tag", Raw::Kind(Tag)),
    ("entity.other.attribute-name", Raw::Kind(Attribute)),
    ("entity.other.pseudo-class", Raw::Kind(Attribute)),
    ("entity.other.pseudo-element", Raw::Kind(Attribute)),
    ("entity.name.function", Raw::Kind(Function)),
    ("entity.name.section", Raw::Kind(Heading)),
    ("entity.section", Raw::Kind(Heading)),
    ("entity.name.table", Raw::Kind(Heading)),
    ("entity.name.constant", Raw::Kind(Constant)),
    ("entity.name.macro", Raw::Kind(Macro)),
    ("entity.name.label", Raw::Kind(Constant)),
    ("entity.name.variable", Raw::Kind(Variable)),
    ("entity.name", Raw::Kind(Type)),
    ("entity.other.inherited-class", Raw::Kind(Type)),
    ("support.macro", Raw::Kind(Macro)),
    ("support.type.property-name", Raw::Kind(Property)),
    ("support.variable.property", Raw::Kind(Property)),
    ("support.variable", Raw::Kind(Variable)),
    ("support.constant", Raw::Kind(Constant)),
    ("support.type", Raw::Kind(Type)),
    ("support.class", Raw::Kind(Type)),
    ("support", Raw::Kind(Function)),
    ("variable.annotation", Raw::Kind(Macro)),
    ("variable.function", Raw::Kind(Function)),
    ("variable.language", Raw::Kind(Keyword)),
    ("variable.other.constant", Raw::Kind(Constant)),
    ("variable.other.enummember", Raw::Kind(Constant)),
    ("variable.other.member", Raw::Kind(Property)),
    ("variable.other.property", Raw::Kind(Property)),
    ("variable.object.property", Raw::Kind(Property)),
    ("variable", Raw::Kind(Variable)),
    ("markup.heading", Raw::Kind(Heading)),
    ("markup.underline.link", Raw::Kind(Link)),
    ("markup.inserted", Raw::Kind(Inserted)),
    ("markup.deleted", Raw::Kind(Deleted)),
    ("markup.raw.inline", Raw::Kind(String)),
    ("markup.quote", Raw::Kind(Comment)),
    ("markup.error", Raw::Kind(Invalid)),
    ("markup.warning", Raw::Kind(Constant)),
    ("markup.info", Raw::Kind(Keyword)),
    ("markup.debug", Raw::Kind(Comment)),
    ("markup.trace", Raw::Kind(Comment)),
    ("markup.raw", Raw::Reset),
    ("markup.list", Raw::Reset),
    ("meta.diff.header", Raw::Kind(Heading)),
    ("meta.diff.range", Raw::Kind(Macro)),
    ("meta.mapping.key", Raw::Key),
    ("meta.mapping.value", Raw::Reset),
    ("meta.template.expression", Raw::Reset),
    ("meta.group.expansion", Raw::Reset),
    ("invalid.deprecated", Raw::Pass),
    ("invalid", Raw::Kind(Invalid)),
];

fn classify(scope: &str) -> Raw {
    let is = |prefix: &str| {
        scope
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    if is("entity.name.tag") && (scope.ends_with(".yaml") || scope.ends_with(".toml")) {
        return Raw::Kind(Property);
    }
    if (is("meta") || is("source") || is("text") || is("interpolated"))
        && ["interpolat", "embedded"].iter().any(|w| scope.contains(w))
    {
        return Raw::Reset;
    }
    RULES
        .iter()
        .find(|(prefix, _)| is(prefix))
        .map_or(Raw::Pass, |&(_, raw)| raw)
}
