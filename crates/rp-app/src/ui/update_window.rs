//! Güncelleme penceresi: denetim, sürüm notları, indirme ve yeniden başlatma.
use super::overlays::{buttons, dialog};
use super::widgets::primary_button;
use crate::app::App;
use crate::i18n::{T, fill};
use crate::update::{Problem, version_text};
use egui::{Context, Id, Key, ProgressBar, ScrollArea};
use std::sync::atomic::Ordering;
use std::time::Duration;

enum Act {
    Close,
    Check,
    Install,
    Cancel,
    Restart,
    Page(String),
}

impl App {
    pub(super) fn update_window(&mut self, ctx: &Context) {
        if !self.updates.open {
            return;
        }
        let u = &self.updates;
        let t = |k| self.t(k);
        let megabytes = |b: u64| format!("{:.1}", b as f64 / 1e6);
        let act = dialog(ctx, Id::unique("update"), |ui| {
            ui.set_width(440.0);
            ui.heading(t(T::Updates));
            ui.weak(fill(t(T::UpdateInstalled), &[&version_text(u.current)]));
            if let Some(r) = &u.found {
                ui.strong(fill(t(T::UpdateNew), &[&version_text(r.version)]));
                if !r.notes.is_empty() {
                    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(&r.notes);
                    });
                }
            }
            if u.checking {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t(T::UpdateChecking));
                });
            } else if u.latest {
                ui.label(t(T::UpdateLatest));
            }
            if let Some(p) = &u.problem {
                let text = match p {
                    Problem::NoTool => t(T::UpdateNoTool).to_owned(),
                    Problem::Network(e) => fill(t(T::UpdateNetwork), &[e]),
                    Problem::Mismatch => t(T::UpdateMismatch).to_owned(),
                    Problem::Place(e) => fill(t(T::UpdatePlace), &[e]),
                };
                ui.colored_label(crate::theme::of(ui).error, text.trim());
            }
            let asset = u.found.as_ref().and_then(|r| r.asset.as_ref());
            if u.ready {
                ui.label(t(T::UpdateReady));
                return buttons(ui, |ui| {
                    let now = primary_button(ui, t(T::UpdateRestart)).clicked();
                    let later = ui.button(t(T::Later)).clicked();
                    now.then_some(Act::Restart).or(later.then_some(Act::Close))
                });
            }
            if let (Some(p), Some(a)) = (&u.download, asset) {
                let done = p.done.load(Ordering::Relaxed);
                let text = fill(t(T::UpdateProgress), &[&megabytes(done), &megabytes(a.size)]);
                ui.add(ProgressBar::new(done as f32 / a.size as f32).text(text));
                ctx.request_repaint_after(Duration::from_millis(100));
                return buttons(ui, |ui| {
                    let hide = ui.button(t(T::UpdateHide)).clicked();
                    let cancel = ui.button(t(T::Cancel)).clicked();
                    hide.then_some(Act::Close).or(cancel.then_some(Act::Cancel))
                });
            }
            buttons(ui, |ui| {
                let Some(r) = &u.found else {
                    let close = ui.button(t(T::Close)).clicked();
                    let again = !u.checking && ui.button(t(T::UpdateAgain)).clicked();
                    return close.then_some(Act::Close).or(again.then_some(Act::Check));
                };
                let page = |on: bool| on.then(|| Act::Page(r.page.clone()));
                // Kurulum yalnızca Windows'ta yapılır; ötekiler yayın sayfasından indirir.
                let act = if u.exe.is_some() && asset.is_some() {
                    let install = primary_button(ui, t(T::UpdateInstall)).clicked();
                    let open = ui.button(t(T::UpdatePage)).clicked();
                    install.then_some(Act::Install).or_else(|| page(open))
                } else {
                    page(primary_button(ui, t(T::UpdatePage)).clicked())
                };
                let later = ui.button(t(T::Later)).clicked();
                act.or(later.then_some(Act::Close))
            })
        });
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        match act.or(escape.then_some(Act::Close)) {
            Some(Act::Close) => {
                self.updates.open = false;
                self.focus_editor = true;
            }
            Some(Act::Check) => self.check_updates(),
            Some(Act::Install) => self.install_update(),
            Some(Act::Cancel) => {
                if let Some(p) = &self.updates.download {
                    p.cancel.store(true, Ordering::Relaxed);
                }
            }
            Some(Act::Restart) => self.restart_updated(ctx),
            Some(Act::Page(url)) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            None => {}
        }
    }
}
