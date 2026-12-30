//! Renderização e consulta da aba de fontes de kernel.

use super::super::{badge, clear, dim_label, run_in_background, scaffold, Ctx};
use crate::distro::Backend;
use crate::i18n::{tr, trf};
use crate::sources as source_data;
use crate::system;
use adw::prelude::*;
use adw::{ActionRow, PreferencesGroup, StatusPage};
use gtk::glib;
use gtk::{Box, Button, Label, Orientation, ScrolledWindow};
use std::rc::Rc;

fn sources_subtitle(backend: Backend) -> String {
    match backend {
        Backend::Fedora => tr("The normal search uses the repositories configured on the system. The kernels from the alternative sources below do not come from the regular Fedora repositories."),
        Backend::Debian => tr("The normal search uses the APT sources configured on the system. External repositories (XanMod, Liquorix) are only added after you confirm, in the Install a kernel tab."),
        _ => String::new(),
    }
}

fn state_badge(state: source_data::State) -> Label {
    match state {
        source_data::State::Active => badge(&tr("Active"), "success"),
        source_data::State::Disabled => badge(&tr("Disabled"), "dim-label"),
        source_data::State::NotDetected => badge(&tr("Not detected"), "dim-label"),
        source_data::State::NotVerified => badge(&tr("Not verified"), "warning"),
    }
}

fn trust_badge(trust: source_data::Trust) -> Label {
    match trust {
        source_data::Trust::Official => badge(&tr("Official"), "success"),
        source_data::Trust::Other => badge(&tr("Other source"), "dim-label"),
        source_data::Trust::External => badge(&tr("External"), "warning"),
    }
}

/// Título e subtítulo de cada fonte alternativa conhecida.
fn alt_texts(alt: &source_data::Alt) -> (String, String) {
    use source_data::AltId;
    match alt.id {
        AltId::CachyOsCopr => (tr("CachyOS kernel (COPR)"), tr("COPR bieszczaders/kernel-cachyos · external source, not maintained by Fedora")),
        AltId::VanillaCopr => (tr("Upstream kernel (Fedora Project COPR)"), tr("COPR @kernel-vanilla/stable · outside the regular repositories, not signed for Secure Boot")),
        AltId::XanMod => (tr("XanMod kernel"), tr("deb.xanmod.org · external repository, added only after your confirmation")),
        AltId::Liquorix => (tr("Liquorix kernel"), tr("liquorix.net · external repository, added only after your confirmation")),
        AltId::Backports => (
            tr("Debian backports"),
            tr("Official Debian repository (deb.debian.org) with newer kernels, signed by Debian. Enabled only after you confirm in the Install a kernel tab."),
        ),
    }
}

fn fill_sources(body: &Box, report: &source_data::Report) {
    clear(body);

    if !report.alts.is_empty() {
        let group = PreferencesGroup::builder()
            .title(tr("Alternative kernels"))
            .build();
        for alt in &report.alts {
            let (title, subtitle) = alt_texts(alt);
            let row = ActionRow::builder()
                .title(glib::markup_escape_text(&title))
                .subtitle(glib::markup_escape_text(&subtitle))
                .build();
            row.set_subtitle_lines(0);
            row.add_suffix(&state_badge(alt.state));
            group.add(&row);
        }
        body.append(&group);
    }

    match &report.repos {
        None => body.append(&dim_label(&tr(
            "The repository configuration could not be read on this system.",
        ))),
        Some(repos) => {
            let enabled: Vec<&source_data::Repo> = repos.iter().filter(|r| r.enabled).collect();
            let group = PreferencesGroup::builder()
                .title(tr("Configured repositories"))
                .description(trf("%d enabled.", &[&enabled.len()]))
                .build();
            for repo in &enabled {
                let row = ActionRow::builder()
                    .title(glib::markup_escape_text(&repo.name))
                    .build();
                if !repo.location.is_empty() {
                    row.set_subtitle(&glib::markup_escape_text(&repo.location));
                }
                row.add_suffix(&trust_badge(repo.trust));
                group.add(&row);
            }
            body.append(&group);
            if enabled.is_empty() {
                body.append(&dim_label(&tr("No enabled repositories found.")));
            }
            if !report.complete {
                body.append(&dim_label(&tr("Some configuration files could not be read, so the sources not found above are shown as Not verified.")));
            }
        }
    }
}

pub(crate) fn sources_page(ctx: &Ctx) -> ScrolledWindow {
    let backend = ctx.sys.backend;
    let debian_proper = ctx.sys.distro.is_debian_stable();
    if matches!(backend, Backend::Atomic | Backend::Unknown) {
        // Sem o que listar: a aba diz por quê, em vez de ficar vazia ou inventar fontes.
        let scroll = ScrolledWindow::new();
        let status = StatusPage::builder()
            .icon_name("network-server-symbolic")
            .title(tr("Unsupported distribution"))
            .description(format!(
                "{}\n\n{}",
                ctx.caps.unsupported_reason,
                tr("This tab cannot list the kernel sources on this system.")
            ))
            .build();
        scroll.set_child(Some(&status));
        return scroll;
    }

    let (scroll, content) = scaffold(&tr("Sources"), &sources_subtitle(backend));
    let controls = Box::new(Orientation::Horizontal, 12);
    let check = Button::with_label(&tr("Check sources"));
    let feedback = Label::new(None);
    feedback.add_css_class("dim-label");
    controls.append(&check);
    controls.append(&feedback);
    content.append(&controls);
    let body = Box::new(Orientation::Vertical, 24);
    content.append(&body);

    // Só lê arquivos de configuração (sem root, sem rede), numa thread: nunca trava a janela.
    let check_now = {
        let (check, feedback, body) = (check.clone(), feedback.clone(), body.clone());
        Rc::new(move || {
            check.set_sensitive(false);
            feedback.set_label(&tr("Checking sources…"));
            let (check, feedback, body) = (check.clone(), feedback.clone(), body.clone());
            run_in_background(
                move || system::scan_sources(backend, debian_proper),
                move |result| {
                    check.set_sensitive(true);
                    match result {
                        Ok(report) => {
                            fill_sources(&body, &report);
                            feedback.set_label(&tr("Sources checked."));
                        }
                        Err(error) => {
                            feedback.set_label(&trf("Error while updating: %s", &[&error]))
                        }
                    }
                },
            );
        })
    };
    check.connect_clicked(glib::clone!(
        #[strong]
        check_now,
        move |_| check_now()
    ));
    check_now();
    scroll
}
