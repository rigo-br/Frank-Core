//! Página de consulta e download de atualizações de kernel.

use super::super::{output_view, run_in_background, scaffold, Ctx};
use crate::i18n::tr;
use crate::ui::diagnostics::{diagnostic_text, failure_text, output_text, CopyDetails, Fail};
use adw::prelude::*;
use gtk::glib;
use gtk::{Align, Box, Button, Label, Orientation, ScrolledWindow};

pub(crate) fn updates_page(ctx: &Ctx) -> ScrolledWindow {
    // Sem `pkexec`, as duas ações desta aba vão para a sessão root. Elas são desligadas —
    // e o motivo fica escrito, em vez de um botão cinza sem explicação.
    let subtitle = tr(
        "Searching and downloading use only the repositories already configured. Downloading installs no packages and does not change the default kernel.",
    );
    let (scroll, content) = scaffold(&tr("Kernel updates"), &subtitle);

    let controls = Box::new(Orientation::Horizontal, 12);
    let check = Button::with_label(&tr("Look for updates"));
    let download = Button::with_label(&tr("Download updates"));
    download.set_sensitive(false);
    check.set_sensitive(ctx.caps.check_updates);
    controls.append(&check);
    controls.append(&download);
    content.append(&controls);

    let feedback = Label::new(Some(&if ctx.caps.privileged_reason.is_empty() {
        tr("No query has been made yet.")
    } else {
        ctx.caps.privileged_reason.clone()
    }));
    feedback.set_halign(Align::Start);
    feedback.set_wrap(true);
    content.append(&feedback);

    let copy = CopyDetails::new();
    content.append(copy.widget());

    let (output, output_scroll) = output_view(200);
    content.append(&output_scroll);

    check.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        #[strong]
        feedback,
        #[strong]
        output,
        #[strong]
        download,
        #[strong]
        copy,
        move |button| {
            button.set_sensitive(false);
            feedback.set_label(&tr("Querying repositories…"));
            download.set_sensitive(false);
            copy.hide();
            let sys = ctx.sys.clone();
            let (ctx, feedback, output, download, copy, button) = (
                ctx.clone(),
                feedback.clone(),
                output.clone(),
                download.clone(),
                copy.clone(),
                button.clone(),
            );
            run_in_background(
                move || sys.check_kernel_updates(),
                move |result| {
                    button.set_sensitive(true);
                    output.buffer().set_text(&output_text(&result));
                    let failure = match &result {
                        Err(_) => Some(failure_text(Fail::CheckUpdates, &result)),
                        Ok(r) if r.status == 100 => {
                            feedback.set_label(&tr(
                                "Updates available. You can download them to the local cache.",
                            ));
                            download.set_sensitive(true);
                            None
                        }
                        Ok(r) if r.success() => {
                            feedback.set_label(&tr("No kernel update available."));
                            None
                        }
                        Ok(_) => Some(tr("Could not query for updates. See the details below.")),
                    };
                    if let Some(message) = failure {
                        feedback.set_label(&message);
                        copy.show(diagnostic_text(
                            &ctx,
                            "check kernel updates",
                            Some(&result),
                            &message,
                        ));
                    }
                },
            );
        }
    ));

    download.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        #[strong]
        feedback,
        #[strong]
        output,
        #[strong]
        copy,
        #[strong]
        check,
        move |button| {
            // Uma única transação privilegiada por vez: desabilita ambos os
            // controles até o callback concluir o download.
            button.set_sensitive(false);
            check.set_sensitive(false);
            feedback.set_label(&tr("Downloading kernel updates (this installs nothing)…"));
            copy.hide();
            let sys = ctx.sys.clone();
            let (ctx, feedback, output, copy, check, download) = (
                ctx.clone(),
                feedback.clone(),
                output.clone(),
                copy.clone(),
                check.clone(),
                button.clone(),
            );
            run_in_background(
                move || sys.download_kernel_updates(),
                move |result| {
                    check.set_sensitive(true);
                    output.buffer().set_text(&output_text(&result));
                    if matches!(&result, Ok(r) if r.success()) {
                        feedback.set_label(&tr(
                            "Updates downloaded successfully. This app does not do the installation.",
                        ));
                        // Exige uma nova consulta antes de permitir outro download.
                        download.set_sensitive(false);
                    } else {
                        let message =
                            tr("Could not download the updates. See the details below.");
                        feedback.set_label(&message);
                        copy.show(diagnostic_text(
                            &ctx,
                            "download kernel updates",
                            Some(&result),
                            &message,
                        ));
                        // Em caso de falha, permite tentar novamente.
                        download.set_sensitive(true);
                    }
                },
            );
        }
    ));
    scroll
}
