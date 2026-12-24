//! HTTP istemcisi: bu bilgisayarda açılan küçük bir sunucuya gerçek istekler gönderilir.
use super::{Env, start};
use crate::commands::Cmd;
use crate::http::client::Client;
use crate::http::send::Failure;
use crate::ui::http_view::{FormPage, ReplyPage};
use crate::ui::preview::Mode;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Seen = Arc<Mutex<Vec<Vec<u8>>>>;

/// Gelen isteği saklar ve yoluna göre yanıtlar.
fn serve() -> (String, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", l.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let log = log.clone();
            std::thread::spawn(move || answer(s, &log));
        }
    });
    (host, seen)
}

fn answer(mut s: TcpStream, log: &Seen) {
    let mut raw = vec![];
    let mut buf = [0; 4096];
    let (head, length) = loop {
        let n = s.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(i) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..i]).into_owned();
            let length = head.lines().find_map(|l| {
                let (n, v) = l.split_once(':')?;
                n.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())?
            });
            break (head, i + 4 + length.unwrap_or(0));
        }
    };
    while raw.len() < length {
        match s.read(&mut buf) {
            Ok(n) if n > 0 => raw.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    log.lock().unwrap().push(raw);
    let path = head.split(' ').nth(1).unwrap_or("").to_owned();
    let (status, extra, body): (&str, &str, &[u8]) = match path.split('?').next().unwrap() {
        "/login" => (
            "200 OK",
            "Set-Cookie: sid=abc; Path=/\r\nContent-Type: application/json\r\n",
            br#"{"token":"t-1","list":[1,2]}"#,
        ),
        "/move" => ("302 Found", "Location: /end\r\n", b""),
        "/slow" => {
            std::thread::sleep(Duration::from_secs(20));
            ("200 OK", "", b"")
        }
        "/bin" => ("200 OK", "Content-Type: image/png\r\n", b"\x89PNG\0\x01"),
        "/no" => ("404 Not Found", "", b"yok"),
        _ => ("200 OK", "Content-Type: text/plain\r\n", "tamam ş".as_bytes()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes()).and_then(|()| s.write_all(body));
}

fn open(text: &str) -> (tempfile::TempDir, Env, Seen) {
    let (host, seen) = serve();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("istek ş.http");
    fs::write(&file, text.replace("HOST", &host)).unwrap();
    let e = start(&d.path().join("data ş"), &[&file]);
    (d, e, seen)
}

fn run(e: &mut Env, c: Cmd) {
    e.app().queue.push(c);
    e.h.run_steps(4);
}

fn client(a: &crate::app::App) -> &Client {
    &a.ws.active_tab().unwrap().preview.http
}

fn finish(e: &mut Env) {
    e.until("yanıt", |a| !client(a).is_running());
}

fn sent(seen: &Seen, i: usize) -> String {
    String::from_utf8_lossy(&seen.lock().unwrap()[i]).into_owned()
}

/// Alanın içeriğini değiştirir.
fn write(e: &mut Env, label: &str, text: &str) {
    e.h.get_by_label(label).focus();
    e.h.run_steps(2);
    e.keys(Modifiers::COMMAND, Key::A);
    e.type_text(text);
}

#[test]
fn a_new_request_is_built_in_the_form_and_sent() {
    let (host, seen) = serve();
    let d = tempfile::tempdir().unwrap();
    let mut e = start(d.path(), &[]);
    run(&mut e, Cmd::NewHttp);
    assert_eq!(e.app().preview_mode(), Mode::Preview);
    // Adres kutusu odakta açılır.
    e.keys(Modifiers::COMMAND, Key::A);
    e.type_text(&format!("{host}/a?x=1"));
    assert!(
        e.text().contains(&format!("GET {host}/a?x=1\r\n")),
        "{}",
        e.text()
    );
    write(&mut e, "Name 2", "ş");
    write(&mut e, "Value 2", "a b");
    assert!(e.text().contains("/a?x=1&ş=a b\r\n"), "{}", e.text());
    e.app().ws.active_mut().unwrap().0.preview.http.look.page = FormPage::Headers;
    e.h.run_steps(2);
    // Adı yazılmamış satır belgeye geçmez ama formda durur.
    let before = e.text();
    write(&mut e, "Value 2", "1");
    assert_eq!(e.text(), before);
    write(&mut e, "Name 2", "X-A");
    assert!(e.text().contains("\r\nX-A: 1\r\n"), "{}", e.text());
    e.keys(Modifiers::COMMAND, Key::Enter);
    finish(&mut e);
    let got = sent(&seen, 0);
    assert!(got.starts_with("GET /a?x=1&%C5%9F=a%20b HTTP/1.1\r\n"), "{got}");
    assert!(got.contains("X-A: 1\r\n") && got.contains("Accept: application/json\r\n"));
    assert!(e.sees("200 OK"));
    // Formdaki düzenlemeler belgenin geri alma geçmişindedir.
    run(&mut e, Cmd::Edit(rp_editor::Command::Undo));
    assert!(!e.text().contains("X-A: 1"));
    assert_eq!(
        fs::read_dir(d.path().join("http")).unwrap().count(),
        0,
        "geçici dosyalar silinmeli"
    );
}

const CHAIN: &str = "@host = HOST\n\n### Giriş\n# @test status == 200\n# @test body.list.length == 2\n# @set token = body.token\nPOST {{host}}/login\nContent-Type: application/json\n\n{\"ad\": \"ş\\n\"}\n\n### Liste\n# @test body contains tamam\n# @test status == 201\nGET {{host}}/list\nAuthorization: Bearer {{token}}\n\n### Yok\nGET {{host}}/no\n";

#[test]
fn requests_run_in_order_and_share_values() {
    let (_d, mut e, seen) = open(CHAIN);
    run(&mut e, Cmd::HttpRunAll);
    assert_eq!(e.app().preview_mode(), Mode::Both);
    finish(&mut e);
    assert_eq!(seen.lock().unwrap().len(), 3);
    let login = sent(&seen, 0);
    assert!(
        login.starts_with("POST /login ") && login.ends_with("\r\n\r\n{\"ad\": \"ş\\n\"}"),
        "{login}"
    );
    let list = sent(&seen, 1);
    assert!(
        list.contains("Authorization: Bearer t-1\r\n") && list.contains("Cookie: sid=abc"),
        "{list}"
    );
    let c = client(e.app());
    let ok: Vec<_> = c.outcomes.iter().map(|o| o.as_ref().unwrap().is_ok()).collect();
    assert_eq!(ok, [true, false, false]);
    let checks = &c.outcomes[1].as_ref().unwrap().checks;
    assert!(checks[0].ok && checks[1].got.as_deref() == Some("200"));
    // Baştaki istek silinince öteki yanıtlar kendi isteklerinde kalır.
    let to = e.text().find("### Liste").unwrap();
    let edit = rp_text::Edit {
        range: 0..to,
        insert: vec![],
    };
    e.app().apply_edits(&[edit], vec![rp_text::Selection::caret(0)]);
    e.h.run_steps(3);
    let c = client(e.app());
    assert_eq!(c.outcomes.len(), 2);
    assert_eq!(
        c.outcomes[1].as_ref().unwrap().result.as_ref().unwrap().status,
        404
    );
}

#[test]
fn f5_sends_the_request_at_the_caret() {
    let (_d, mut e, seen) = open(CHAIN);
    let at = e.text().find("GET {{host}}/no").unwrap();
    let tab = e.app().ws.active_mut().unwrap().0;
    tab.view.set_selections(vec![rp_text::Selection::caret(at)]);
    e.keys(Modifiers::NONE, Key::F5);
    finish(&mut e);
    assert!(sent(&seen, 0).starts_with("GET /no "));
    assert!(e.sees("404 Not Found"));
    // Tanımsız değişkenle istek gönderilmez.
    let c = &mut e.app().ws.active_mut().unwrap().0.preview.http;
    c.selected = 1;
    e.app().send_http(0, false);
    finish(&mut e);
    let result = &client(e.app()).outcomes[1].as_ref().unwrap().result;
    assert_eq!(*result, Err(Failure::Variable("token".into())));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn bodies_redirects_and_binary_replies() {
    let big = "ğ\"\\ 'x'\n".repeat(20_000);
    let text = format!(
        "### a\nPUT HOST/big\n\n{big}\n### b\nPOST HOST/move\n\na=1\n\n### c\n# @no-redirect\nGET HOST/move\n\n### d\nGET HOST/bin\n\n### e\nPOST HOST/file\n\n< ./veri.bin\n\n### f\nHEAD HOST/x\n\n### g\nDELETE HOST/x\n"
    );
    let (d, mut e, seen) = open(&text);
    fs::write(d.path().join("veri.bin"), b"\0\x1A\r\n\xFF").unwrap();
    run(&mut e, Cmd::HttpRunAll);
    finish(&mut e);
    let c = client(e.app());
    let status: Vec<_> = c
        .outcomes
        .iter()
        .map(|o| o.as_ref().unwrap().result.as_ref().unwrap().status)
        .collect();
    assert_eq!(status, [200, 200, 302, 200, 200, 200, 200]);
    let moved = c.outcomes[1].as_ref().unwrap().result.as_ref().unwrap();
    assert!(moved.moved.as_ref().unwrap().ends_with("/end"));
    assert!(c.outcomes[3].as_ref().unwrap().shown.is_none());
    let all = seen.lock().unwrap();
    assert!(all[0].starts_with(b"PUT /big ") && all[0].ends_with(big.trim_end().as_bytes()));
    assert!(all[1].starts_with(b"POST /move ") && all[2].starts_with(b"GET /end "));
    let head = String::from_utf8_lossy(&all[1]).to_lowercase();
    assert!(!head.contains("content-type:"), "tür uydurulmamalı: {head}");
    assert!(all[5].ends_with(b"\r\n\r\n\0\x1A\r\n\xFF"));
    assert!(all[6].starts_with(b"HEAD ") && all[7].starts_with(b"DELETE "));
}

#[test]
fn a_slow_request_can_be_cancelled() {
    let (_d, mut e, seen) = open("GET HOST/slow\n");
    run(&mut e, Cmd::Preview);
    e.click("Send");
    e.until("istek ulaşsın", |_| !seen.lock().unwrap().is_empty());
    e.click("Cancel");
    finish(&mut e);
    let c = client(e.app());
    assert_eq!(c.outcome().unwrap().result, Err(Failure::Cancelled));
    // Yanıt beklerken kapanan sekme isteği de bırakır.
    e.click("Send");
    run(&mut e, Cmd::CloseTab);
    assert!(
        e.app()
            .ws
            .active_tab()
            .is_none_or(|t| !t.preview.http.is_running())
    );
}

#[test]
fn environments_and_the_reply_view() {
    let (d, mut e, seen) = open("GET {{base}}/login\nX: {{key}}\n");
    let host = serve().0;
    let env = format!("{{\"dev\": {{\"base\": \"{host}\", \"key\": 5}}}}");
    fs::write(d.path().join("http-client.env.json"), env).unwrap();
    run(&mut e, Cmd::Preview);
    e.click("Environment");
    e.until("ortamlar", |a| !client(a).envs.is_empty());
    e.click("dev");
    e.click("Send");
    finish(&mut e);
    assert!(seen.lock().unwrap().is_empty());
    assert!(e.sees("200 OK"));
    // Yanıt odaktayken komutlar belgeye dokunmaz.
    let r = e.h.query_all_by_label("Editor").next().unwrap().rect();
    e.press_at(r.center());
    assert!(client(e.app()).response_focused);
    let before = e.text();
    run(&mut e, Cmd::Op(rp_ops::Op::DeleteLines));
    e.type_text("x");
    assert_eq!(e.text(), before);
    e.app().ws.active_mut().unwrap().0.preview.http.look.reply = ReplyPage::Headers;
    e.h.run_steps(2);
    assert!(e.sees("Set-Cookie"));
    e.click("Open in a new tab");
    assert_eq!(
        e.text(),
        "{\r\n  \"token\": \"t-1\",\r\n  \"list\": [\r\n    1,\r\n    2\r\n  ]\r\n}"
    );
    assert_eq!(e.app().ws.active_doc().unwrap().hl.language().name, "JSON");
}
