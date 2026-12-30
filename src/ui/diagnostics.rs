//! Componentes e formatação de diagnósticos de falha da interface.

use super::super::Ctx;
use crate::i18n::{tr, trf};
use crate::logic::{self, CommandResult};
use adw::prelude::*;
use gtk::glib;
use gtk::{Align, Box, Button, Label, Orientation};
use std::cell::RefCell;
use std::rc::Rc;

/// Botão opcional "Copiar detalhes do erro", reutilizado em todas as telas. Fica escondido até
/// haver uma falha com detalhes; ao clicar, copia o diagnóstico para a área de transferência e
/// mostra "Detalhes copiados" por alguns segundos. Nada é gravado em disco.
#[derive(Clone)]
pub(crate) struct CopyDetails {
    root: Box,
    text: Rc<RefCell<String>>,
    note: Label,
}

impl CopyDetails {
    pub(crate) fn new() -> Self {
        let root = Box::new(Orientation::Horizontal, 12);
        root.set_visible(false);
        root.set_halign(Align::Start);
        let button = Button::with_label(&tr("Copy error details"));
        button.set_tooltip_text(Some(&tr(
            "Copies the technical details of this error, to send in a report. Nothing is saved.",
        )));
        let note = Label::new(None);
        note.add_css_class("dim-label");
        note.set_visible(false);
        root.append(&button);
        root.append(&note);
        let text = Rc::new(RefCell::new(String::new()));
        button.connect_clicked(glib::clone!(
            #[strong]
            text,
            #[strong]
            note,
            move |button| {
                button.clipboard().set_text(&text.borrow());
                note.set_label(&tr("Details copied"));
                note.set_visible(true);
                glib::timeout_add_seconds_local_once(
                    3,
                    glib::clone!(
                        #[weak]
                        note,
                        move || note.set_visible(false)
                    ),
                );
            }
        ));
        Self { root, text, note }
    }

    pub(crate) fn widget(&self) -> &Box {
        &self.root
    }

    pub(crate) fn show(&self, diagnostic: String) {
        *self.text.borrow_mut() = diagnostic;
        self.note.set_visible(false);
        self.root.set_visible(true);
    }

    pub(crate) fn hide(&self) {
        self.text.borrow_mut().clear();
        self.note.set_visible(false);
        self.root.set_visible(false);
    }
}

/// Diagnóstico de uma operação que falhou. `result` é o que o comando devolveu (ou o texto do
/// pânico); `message` é o que a tela mostrou. Credenciais e a pasta pessoal são retiradas.
pub(crate) fn diagnostic_text(
    ctx: &Ctx,
    operation: &str,
    result: Option<&Result<CommandResult, String>>,
    message: &str,
) -> String {
    let (status, output) = match result {
        Some(Ok(r)) => (Some(r.status), r.output.as_str()),
        Some(Err(panic)) => (None, panic.as_str()),
        None => (None, ""),
    };
    let home = std::env::var("HOME").ok();
    let system = format!("{} [{}]", ctx.sys.distro.pretty, ctx.sys.distro.id);
    logic::build_diagnostic(&logic::Diagnostic {
        operation,
        app_version: env!("CARGO_PKG_VERSION"),
        system: &system,
        backend: &format!("{:?}", ctx.sys.backend),
        status,
        message,
        output,
        home: home.as_deref(),
    })
}

/// Texto de saída de uma operação: a saída do comando, ou a mensagem do pânico.
pub(crate) fn output_text(result: &Result<CommandResult, String>) -> String {
    match result {
        Ok(r) => r.output.clone(),
        Err(e) => e.clone(),
    }
}

/// Qual ação falhou: cada uma tem DOIS msgids, um para a exceção e outro para
/// código+saída (a ordem das palavras muda de idioma para idioma).
#[derive(Clone, Copy)]
pub(crate) enum Fail {
    SetDefault,
    Remove,
    CheckUpdates,
    InstallPackage,
    InstallExtra,
}

pub(crate) fn failure_text(kind: Fail, result: &Result<CommandResult, String>) -> String {
    match result {
        Err(e) => match kind {
            Fail::SetDefault => trf("Failed to set the default kernel: %s", &[e]),
            Fail::Remove => trf("Failed to remove the kernel: %s", &[e]),
            Fail::CheckUpdates => trf("Failed to query for updates: %s", &[e]),
            Fail::InstallPackage => trf("Failed to install the package: %s", &[e]),
            Fail::InstallExtra => trf("Failed to install the extra kernel: %s", &[e]),
        },
        Ok(r) => {
            let template = match kind {
                Fail::SetDefault => tr("Could not set the default kernel (code %d)%s"),
                Fail::Remove => tr("Could not remove the kernel (code %d)%s"),
                Fail::CheckUpdates => tr("Could not query for updates (code %d)%s"),
                Fail::InstallPackage => tr("Could not install the package (code %d)%s"),
                Fail::InstallExtra => tr("Could not install the extra kernel (code %d)%s"),
            };
            logic::format_failure(&template, r)
        }
    }
}
