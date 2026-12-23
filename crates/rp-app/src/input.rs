//! Tuşların basıldıkları sırayla işlenmesi.
//!
//! Tek karede gelen olaylar egui'de aynı odağı görür: "c" ve Esc birlikte gelirse harf, Esc'in odak
//! verdiği editöre yazılırdı. Bu eklenti, komut çalıştıran ya da odağı değiştiren tuşu ve sonrasını
//! kendi karelerine böler. egui Esc ve Sekme'yi kare başında işlediğinden bölme ondan öncedir.
use crate::commands::chord_at;
use egui::{Context, Event, Id, Key, Modifiers, Plugin, RawInput};

/// Odağın bulunduğu yer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Editor,
    /// Tek satırlık metin alanı.
    Field,
    /// Menü, düğme ya da hiçbiri; her tuş odağı taşıyabilir.
    Other,
}

const MAC: bool = cfg!(target_os = "macos");

#[derive(Default)]
pub struct KeyOrder {
    /// Sonraki karelere kalan olaylar.
    waiting: Vec<Event>,
    /// Son karede odakta olan editör; sonradan çizilen bir pencere odağı almış olabilir.
    pub editor: Option<Id>,
    /// Odak bir yere taşınıyor; yerine varana dek tuşlar bekler.
    pub moving: bool,
    /// Açık pencerenin, odağı alması gereken metin alanı.
    pub target: Option<Id>,
    /// Art arda beklenen kareler.
    held: u8,
    /// Bu karede işlenen ya da sırada bekleyen giriş var.
    pub busy: bool,
}

/// Odak hiç varmazsa tuşlar sonsuza dek beklemesin.
const MAX_HOLD: u8 = 6;

impl KeyOrder {
    /// Sonraki karelere kalan olay var.
    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
}

impl Plugin for KeyOrder {
    fn debug_name(&self) -> &'static str {
        "KeyOrder"
    }
    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let new = std::mem::replace(&mut input.events, std::mem::take(&mut self.waiting));
        input.events.extend(new);
        let focused = ctx.memory(|m| m.focused());
        let moving = self.moving || self.target.is_some_and(|t| focused != Some(t));
        if moving && self.held < MAX_HOLD && input.events.iter().any(is_input) {
            self.held += 1;
            self.busy = true;
            self.waiting = std::mem::take(&mut input.events);
            return;
        }
        self.held = 0;
        let focus = if focused.is_some() && self.editor == focused {
            Focus::Editor
        } else if ctx.text_edit_focused() {
            Focus::Field
        } else {
            Focus::Other
        };
        self.waiting = split_batch(&mut input.events, focus);
        self.busy = !self.waiting.is_empty() || input.events.iter().any(is_input);
    }
}

fn is_input(e: &Event) -> bool {
    matches!(
        e,
        Event::Key { .. }
            | Event::Text(_)
            | Event::Ime(_)
            | Event::Paste(_)
            | Event::PasteImage(_)
            | Event::Cut
            | Event::Copy
            | Event::PointerButton { .. }
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Typing,
    Shortcut(Key, Modifiers),
    /// Odağı değiştirebilir; tekrarı da ayrı karede işlenir.
    MovesFocus,
}

/// Tuşun ürettiği metin mi? AltGr'nin ürettiği karakter tuşun harfi değildir.
fn is_letter_of(text: Option<&Event>, key: Key) -> bool {
    matches!(text, Some(Event::Text(t)) if t.to_uppercase() == key.name() || (t == " " && key == Key::Space))
}

fn step(events: &[Event], i: usize, focus: Focus) -> Step {
    let Event::Key {
        key,
        pressed,
        modifiers: m,
        ..
    } = &events[i]
    else {
        return Step::Typing;
    };
    let next = events.get(i + 1);
    let moves = match key {
        // Alt'a tek başına basıp bırakmak menü çubuğunu odaklar.
        Key::AltLeft => !pressed && !MAC,
        Key::AltRight | Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight => false,
        _ if !pressed => false,
        _ => {
            if let Some((k, m)) = chord_at(events, i) {
                return Step::Shortcut(k, m);
            }
            let types = matches!(next, Some(Event::Text(_)));
            let menu = !MAC && m.alt && !m.command && (!types || is_letter_of(next, *key));
            menu || match focus {
                Focus::Editor => *key == Key::Escape,
                Focus::Field => matches!(key, Key::Escape | Key::Enter | Key::Tab),
                Focus::Other => true,
            }
        }
    };
    if moves { Step::MovesFocus } else { Step::Typing }
}

/// Komut ya da odak tuşundan önce yazı geldiyse tuşu ve sonrasını, böyle bir tuşla başlıyorsa ondan
/// sonrakileri ayırıp döndürür. Aynı kısayolun tekrarı (basılı tutma) bölünmez.
fn split_batch(events: &mut Vec<Event>, focus: Focus) -> Vec<Event> {
    let acts = |e: &Event| is_input(e) && !matches!(e, Event::Key { pressed: false, .. });
    let mut first = None;
    let cut = (0..events.len()).find(|&i| {
        let now = step(events, i, focus);
        if now == Step::Typing && !acts(&events[i]) {
            return false;
        }
        // Tuşun kendi harfi tuşla birlikte gider.
        let own = i > 0
            && matches!(&events[i - 1], Event::Key { key, pressed: true, .. } if is_letter_of(Some(&events[i]), *key));
        match first {
            None => {
                first = Some(now);
                false
            }
            Some(Step::Typing) => now != Step::Typing,
            Some(_) if own => false,
            Some(Step::MovesFocus) => true,
            Some(shortcut) => now != shortcut,
        }
    });
    cut.map_or_else(Vec::new, |i| events.split_off(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: Key, modifiers: Modifiers, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }
    fn text(s: &str) -> Event {
        Event::Text(s.into())
    }
    fn frames(mut all: Vec<Event>, focus: Focus) -> Vec<Vec<Event>> {
        let mut out = vec![];
        while !all.is_empty() {
            let rest = split_batch(&mut all, focus);
            out.push(std::mem::replace(&mut all, rest));
        }
        out
    }

    #[test]
    fn batches_split_around_shortcuts() {
        let n = ev(Key::N, Modifiers::COMMAND, true);
        let z = ev(Key::Z, Modifiers::COMMAND, true);
        let up = ev(Key::A, Modifiers::NONE, false);
        let all = vec![up.clone(), text("a"), up.clone(), n.clone(), text("b"), z.clone()];
        assert_eq!(
            frames(all, Focus::Editor),
            [
                vec![up.clone(), text("a"), up.clone()],
                vec![n],
                vec![text("b")],
                vec![z.clone()]
            ]
        );
        // Basılı tutulan kısayol ve AltGr ile yazılan karakter bölünmez.
        let altgr = ev(Key::Q, Modifiers::COMMAND | Modifiers::ALT, true);
        for one in [vec![z.clone(), up, z], vec![text("a"), altgr, text("@")]] {
            assert_eq!(frames(one, Focus::Editor).len(), 1);
        }
    }

    #[test]
    fn focus_keys_split_by_focus() {
        let none = Modifiers::NONE;
        let c = || vec![ev(Key::C, none, true), text("c")];
        let count = |k: Key, focus| {
            let mut all = c();
            all.extend([ev(k, none, true), ev(k, none, false), ev(k, none, true)]);
            all.extend(c());
            frames(all, focus).len()
        };
        for (k, editor, field) in [
            (Key::Escape, 4, 4),
            (Key::Enter, 1, 4),
            (Key::Tab, 1, 4),
            (Key::B, 1, 1),
        ] {
            assert_eq!(count(k, Focus::Editor), editor, "{k:?}");
            assert_eq!(count(k, Focus::Field), field, "{k:?}");
        }
        // Alt+harf kendi metniyle kalır, sonrası bekler. macOS'ta ⌥ yalnızca yazar.
        let mut all = vec![ev(Key::F, Modifiers::ALT, true), text("f")];
        all.extend(c());
        let f = frames(all, Focus::Editor);
        assert_eq!(
            f.iter().map(Vec::len).collect::<Vec<_>>(),
            if MAC { vec![4] } else { vec![2, 2] }
        );
    }
}
