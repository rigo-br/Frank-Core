//! Página de busca e instalação de kernels.

use super::super::{
    badge, clear_list, confirm, output_view, reload, run_in_background, scaffold, Ctx,
};
use crate::distro::Backend;
use crate::i18n::{tr, trf};
use crate::logic::{self, CommandResult, ExtraId, ExtraKernel};
use crate::system::System;
use crate::ui::diagnostics::{diagnostic_text, failure_text, output_text, CopyDetails, Fail};
use adw::prelude::*;
use adw::ActionRow;
use gtk::glib;
use gtk::{Align, Box, Button, Label, ListBox, Orientation, ScrolledWindow, SelectionMode};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Uma linha legível por pacote: a VERSÃO em destaque, o nome do pacote e a arquitetura embaixo,
/// e o tipo (Vanilla, CachyOS...) como selo. Antes era a string inteira do rpm, igual para todos.
fn package_row(backend: Backend, package: &str) -> ActionRow {
    let info = logic::describe_package(backend, package);
    let (title, subtitle) = if info.version.is_empty() {
        (info.name.clone(), String::new())
    } else if info.arch.is_empty() {
        (info.version.clone(), info.name.clone())
    } else {
        (
            info.version.clone(),
            format!("{} · {}", info.name, info.arch),
        )
    };
    let row = ActionRow::builder()
        .title(glib::markup_escape_text(&title))
        .build();
    if !subtitle.is_empty() {
        row.set_subtitle(&glib::markup_escape_text(&subtitle));
    }
    // Kernel do próprio repositório da distro fica discreto; modificados (Vanilla, CachyOS) chamam atenção.
    let plain = matches!(
        info.kind.as_str(),
        "Fedora" | "Generic" | "Kernel" | "Additional kernel"
    );
    row.add_suffix(&badge(
        &logic::kind_label(&info.kind),
        if plain { "dim-label" } else { "accent" },
    ));
    row
}

pub(crate) fn install_page(ctx: &Ctx) -> ScrolledWindow {
    // O texto fala em COPRs só no Fedora: no Debian/Ubuntu ele descreveria uma
    // coisa que a distro não tem.
    let intro = if ctx.sys.backend == Backend::Fedora {
        tr("Looks for available kernel packages (Fedora and enabled COPRs) that are not installed yet. Installing does not remove or change the current default kernel.")
    } else {
        tr("Looks for available kernel packages in the enabled repositories that are not installed yet. Installing does not remove or change the current default kernel.")
    };
    let (scroll, content) = scaffold(&tr("Install a kernel"), &intro);

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&tr("Filter packages…")));
    content.append(&search);

    let list = ListBox::new();
    list.set_selection_mode(SelectionMode::Single);
    list.add_css_class("boxed-list");
    let list_scroll = ScrolledWindow::new();
    // A lista é a protagonista da aba: ocupa todo o espaço livre (com 24 pacotes, 4 linhas
    // visíveis obrigavam a rolar o tempo todo), e rola por dentro quando passa disso.
    list_scroll.set_min_content_height(240);
    list_scroll.set_vexpand(true);
    list_scroll.set_child(Some(&list));
    content.set_vexpand(true);
    content.append(&list_scroll);

    // `all` é o resultado da busca; `shown` é o que está NA TELA agora. A seleção por
    // índice tem que olhar `shown`: com o filtro ligado, o índice da linha não é o
    // índice na lista completa, e instalaria outro pacote.
    let all: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let shown: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let selected: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let controls = Box::new(Orientation::Horizontal, 12);
    let search_button = Button::with_label(&tr("Search available packages"));
    let install = Button::with_label(&tr("Install selected"));
    install.add_css_class("suggested-action");
    install.set_sensitive(false);
    controls.append(&search_button);
    controls.append(&install);
    // Um botão por kernel modificado que esta distro oferece (Debian: XanMod e Liquorix).
    let extras: Vec<(ExtraKernel, Button)> = ctx
        .caps
        .extra_kernels
        .iter()
        .map(|e| (e.clone(), Button::with_label(&e.label)))
        .collect();
    // XanMod x64v3 e CachyOS não iniciam em CPUs abaixo de x86-64-v3.
    let v3_block = System::x86_64_v3_block_reason();
    let blocked: Vec<Button> = extras
        .iter()
        .filter(|(e, _)| v3_block.is_some() && matches!(e.id, ExtraId::CachyOs | ExtraId::XanMod))
        .map(|(_, button)| button.clone())
        .collect();
    for button in &blocked {
        button.set_sensitive(false);
        button.set_tooltip_text(v3_block.as_deref());
    }
    let extras_box = Box::new(Orientation::Horizontal, 12);
    for (_, button) in &extras {
        extras_box.append(button);
    }
    content.append(&controls);
    if !extras.is_empty() {
        content.append(&extras_box);
    }

    // Uma única operação de instalação por vez: os controles relacionados são
    // bloqueados juntos, evitando transações privilegiadas concorrentes na UI.
    let can_install = ctx.caps.privileged_reason.is_empty();
    let install_buttons: Vec<Button> = std::iter::once(install.clone())
        .chain(extras.iter().map(|(_, button)| button.clone()))
        .collect();
    let selected_for_busy = selected.clone();
    let install_busy = Rc::new(Cell::new(false));
    let install_busy_state = install_busy.clone();
    let set_install_busy = {
        let list = list.clone();
        let search_button = search_button.clone();
        Rc::new(move |busy: bool| {
            install_busy_state.set(busy);
            list.set_sensitive(!busy);
            search_button.set_sensitive(!busy);
            for (index, button) in install_buttons.iter().enumerate() {
                let available =
                    !busy && can_install && (index != 0 || selected_for_busy.borrow().is_some());
                button.set_sensitive(available && !blocked.contains(button));
            }
        })
    };

    let feedback = Label::new(Some(&if ctx.caps.privileged_reason.is_empty() {
        tr("Click \"Search available packages\" to start.")
    } else {
        ctx.caps.privileged_reason.clone()
    }));
    feedback.set_halign(Align::Start);
    feedback.set_wrap(true);
    content.append(&feedback);

    let copy = CopyDetails::new();
    content.append(copy.widget());

    // A saída do comando só ocupa espaço quando há o que mostrar (antes era uma caixa vazia
    // enorme embaixo da lista).
    let (output, output_scroll) = output_view(140);
    output_scroll.set_vexpand(false);
    let revealer = gtk::Revealer::builder()
        .child(&output_scroll)
        .reveal_child(false)
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .build();
    content.append(&revealer);

    let backend = ctx.sys.backend;
    let rebuild = {
        let (list, all, shown, selected, install) = (
            list.clone(),
            all.clone(),
            shown.clone(),
            selected.clone(),
            install.clone(),
        );
        Rc::new(move |query: &str| {
            clear_list(&list);
            *selected.borrow_mut() = None;
            install.set_sensitive(false);
            let query = query.to_lowercase();
            let mut visible = Vec::new();
            for package in all.borrow().iter() {
                if !query.is_empty() && !package.to_lowercase().contains(&query) {
                    continue;
                }
                list.append(&package_row(backend, package));
                visible.push(package.clone());
            }
            *shown.borrow_mut() = visible;
        })
    };

    search_button.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        #[strong]
        feedback,
        #[strong]
        all,
        #[strong]
        search,
        #[strong]
        rebuild,
        #[strong]
        copy,
        move |button| {
            feedback.set_label(&tr("Querying available packages…"));
            button.set_sensitive(false);
            copy.hide();
            let sys = ctx.sys.clone();
            let (ctx, feedback, all, search, rebuild, button, copy) = (ctx.clone(), feedback.clone(), all.clone(), search.clone(), rebuild.clone(), button.clone(), copy.clone());
            run_in_background(move || sys.available_kernel_packages(), move |result| {
                button.set_sensitive(true);
                match result {
                    Ok(Ok(packages)) => {
                        let count = packages.len();
                        *all.borrow_mut() = packages;
                        rebuild(&search.text());
                        feedback.set_label(&if count == 0 {
                            tr("No available kernel package found (beyond the ones already installed).")
                        } else {
                            trf("Packages found: %d. Select one in the list.", &[&count])
                        });
                    }
                    Ok(Err(error)) => {
                        let message = trf("Search error: %s", &[&error]);
                        feedback.set_label(&message);
                        let detail: Result<CommandResult, String> = Ok(CommandResult::new(error.status, error.output.clone()));
                        copy.show(diagnostic_text(&ctx, "search available packages", Some(&detail), &message));
                    }
                    Err(panic) => {
                        let message = trf("Search error: %s", &[&panic]);
                        feedback.set_label(&message);
                        copy.show(diagnostic_text(&ctx, "search available packages", Some(&Err(panic)), &message));
                    }
                }
            });
        }
    ));

    search.connect_search_changed(glib::clone!(
        #[strong]
        rebuild,
        move |entry| rebuild(&entry.text())
    ));

    list.connect_row_selected(glib::clone!(
        #[strong]
        shown,
        #[strong]
        selected,
        #[strong]
        install,
        move |_, row| {
            let choice = row
                .and_then(|row| usize::try_from(row.index()).ok())
                .and_then(|i| shown.borrow().get(i).cloned());
            install.set_sensitive(choice.is_some() && can_install);
            *selected.borrow_mut() = choice;
        }
    ));

    install.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        #[strong]
        feedback,
        #[strong]
        output,
        #[strong]
        revealer,
        #[strong]
        copy,
        #[strong]
        selected,
        #[strong]
        set_install_busy,
        #[strong]
        install_busy,
        move |_| {
            let Some(package) = selected.borrow().clone() else { return };
            let body = tr("This installs a kernel package straight from your distribution's package manager (the same trusted source as any other package on the system) and may require a reboot to use it.");
            let (ctx, feedback, output, revealer, copy, set_install_busy, install_busy) = (ctx.clone(), feedback.clone(), output.clone(), revealer.clone(), copy.clone(), set_install_busy.clone(), install_busy.clone());
            let parent = ctx.clone();
            confirm(&parent, &trf("Install %s?", &[&package]), &body, &tr("Install"), false, move || {
                if install_busy.replace(true) { return; }
                set_install_busy(true);
                feedback.set_label(&trf("Installing %s…", &[&package]));
                copy.hide();
                let (sys, target) = (ctx.sys.clone(), package.clone());
                run_in_background(move || sys.install_kernel_package(&target), move |result| {
                        set_install_busy(false);
                        output.buffer().set_text(&output_text(&result));
                        revealer.set_reveal_child(true);
                    if matches!(&result, Ok(r) if r.success()) {
                        feedback.set_label(&trf("%s installed successfully. Refreshing \"Installed kernels\"…", &[&package]));
                        reload(&ctx);
                    } else {
                        let message = format!("{} {}", failure_text(Fail::InstallPackage, &result), tr("See the details below."));
                        feedback.set_label(&message);
                        copy.show(diagnostic_text(&ctx, "install kernel package", Some(&result), &message));
                    }
                });
            });
        }
    ));

    for (extra, button) in extras {
        let (id, label) = (extra.id, extra.label);
        button.connect_clicked(glib::clone!(
            #[strong]
            ctx,
            #[strong]
            feedback,
            #[strong]
            output,
            #[strong]
            revealer,
            #[strong]
            copy,
            #[strong]
            set_install_busy,
            #[strong]
            install_busy,
            move |_| {
                let (ctx, feedback, output, revealer, copy, label, set_install_busy, install_busy) = (
                    ctx.clone(),
                    feedback.clone(),
                    output.clone(),
                    revealer.clone(),
                    copy.clone(),
                    label.clone(),
                    set_install_busy.clone(),
                    install_busy.clone(),
                );
                let heading = trf("%s?", &[&label]);
                let description = ctx.sys.install_extra_kernel_description(id);
                let action = label.clone();
                let sys = ctx.sys.clone();
                let parent = ctx.clone();
                confirm(&parent, &heading, &description, &action, false, move || {
                    if install_busy.replace(true) { return; }
                    set_install_busy(true);
                    feedback.set_label(&trf("Installing %s…", &[&label]));
                    copy.hide();
                    run_in_background(
                        move || sys.install_extra_kernel(id),
                        move |result| {
                            set_install_busy(false);
                            output.buffer().set_text(&output_text(&result));
                            revealer.set_reveal_child(true);
                            if matches!(&result, Ok(r) if r.success()) {
                                feedback.set_label(&tr(
                                    "Installed successfully. Refreshing \"Installed kernels\"…",
                                ));
                                reload(&ctx);
                            } else {
                                let message = format!(
                                    "{} {}",
                                    failure_text(Fail::InstallExtra, &result),
                                    tr("See the details below.")
                                );
                                feedback.set_label(&message);
                                copy.show(diagnostic_text(
                                    &ctx,
                                    "install extra kernel",
                                    Some(&result),
                                    &message,
                                ));
                            }
                        },
                    );
                });
            }
        ));
    }
    scroll
}
