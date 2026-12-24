//! Kodlama ve dönüştürme komutları.
use super::{Env, start};
use crate::commands::Cmd;
use egui::{Key, Modifiers};
use rp_editor::Command;
use rp_ops::Op;

fn run(e: &mut Env, cmd: Cmd) {
    e.app().queue.push(cmd);
    e.h.run_steps(3);
}

fn text(e: &mut Env) -> String {
    let s = e.app().ws.active_doc().unwrap().buffer.snapshot();
    String::from_utf8(s.read(0..s.len())).unwrap()
}

#[test]
fn converts_and_undoes() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    e.type_text("1766587919");
    run(&mut e, Cmd::Op(Op::TimeToDate));
    assert_eq!(e.app().toasts.0.len(), 1, "seçim yokken söylenmeli");
    run(&mut e, Cmd::Edit(Command::SelectAll));
    run(&mut e, Cmd::Op(Op::TimeToDate));
    assert_eq!(text(&mut e), "2025-12-24T14:51:59Z");
    // Sonuç seçili kalır; ardından bir başkası uygulanabilir.
    run(&mut e, Cmd::Op(Op::DateToTime));
    assert_eq!(text(&mut e), "1766587919");
    run(&mut e, Cmd::Edit(Command::Undo));
    assert_eq!(text(&mut e), "2025-12-24T14:51:59Z");
    e.keys(Modifiers::NONE, Key::End);
    run(&mut e, Cmd::Op(Op::NewGuid));
    assert_eq!(text(&mut e).len(), 20 + 36);
}

#[test]
fn jwt_opens_in_a_new_tab() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = start(dir.path(), &[]);
    let token = "\"eyJhbGciOiJub25lIn0.eyJzdWIiOiJhIiwiZXhwIjoxNzY2NTg3OTE5fQ.x_y\"";
    e.app().apply_edits(
        &[rp_text::Edit {
            range: 0..0,
            insert: format!("token = {token}\n").into_bytes(),
        }],
        vec![rp_text::Selection::caret(20)],
    );
    let old = text(&mut e);
    run(&mut e, Cmd::ReadJwt);
    let json: serde_json::Value = serde_json::from_str(&text(&mut e)).unwrap();
    assert_eq!(json["payload"]["sub"], "a");
    let d = e.app().ws.active_doc().unwrap();
    assert_eq!(d.hl.language().name, "JSON");
    assert!(e.app().toasts.0[0].text.contains("2025-12-24T14:51:59Z"));
    run(&mut e, Cmd::ReadJwt);
    assert_eq!(e.app().ws.docs.len(), 2, "JWT olmayan metin sekme açmaz");
    let first = *e.app().ws.docs.keys().min().unwrap();
    let s = e.app().ws.docs[&first].buffer.snapshot();
    assert_eq!(s.read(0..s.len()), old.as_bytes());
}
