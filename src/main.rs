//! Frank Core — gerenciamento de kernels (módulo do ecossistema Frank).

mod desktop;
mod distro;
mod i18n;
mod i18n_pt;
mod logic;
mod scripts;
mod sources;
mod system;
mod ui;

use adw::prelude::*;
use adw::{
    ActionRow, AlertDialog, Application, ApplicationWindow, HeaderBar, PreferencesGroup,
    ResponseAppearance, StatusPage, ViewStack,
};
use gtk::glib;
use gtk::{
    Align, Box, Button, Label, ListBox, Orientation, ScrolledWindow, SelectionMode, TextView,
    WrapMode,
};
use i18n::{tr, trf};
use logic::{Capabilities, CommandResult, DefaultRead, KernelEntry};
use std::cell::{Cell, RefCell};
use std::panic::AssertUnwindSafe;
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use system::System;
use ui::diagnostics::{diagnostic_text, failure_text, CopyDetails, Fail};

const APP_ID: &str = "io.github.rigobr.FrankCore";

// ------------------------------------------------------------------ estado

#[derive(Default)]
struct AppState {
    /// Metapacotes que acompanham um kernel (Debian/Ubuntu): protegem o kernel mais novo da remoção.
    metas: Vec<logic::Meta>,
    kernels: Vec<KernelEntry>,
    /// Mensagem quando a consulta dos kernels instalados FALHOU (diferente de "não há kernels").
    load_error: Option<system::QueryError>,
    /// Versão em execução; "" quando não deu para identificar.
    running: String,
    /// `None` = ainda não lido; `Some(None)` = lido, sem padrão reconhecido.
    /// No Fedora/Debian ler o padrão pede senha, por isso só acontece quando a pessoa pede.
    default: Option<Option<String>>,
}

impl AppState {
    fn default_version(&self) -> Option<&str> {
        self.default.as_ref().and_then(|d| d.as_deref())
    }

    /// A MESMA regra pinta o selo "Padrão" e habilita o botão "Definir como padrão".
    ///
    /// Compara a versão protegida identificada com a entrada exibida.
    fn is_default(&self, entry: &KernelEntry) -> bool {
        match self.default_version() {
            Some(default) => {
                entry.version == default || logic::kernel_matches_running(&entry.version, default)
            }
            None => false,
        }
    }
}

struct KernelsView {
    list: ListBox,
    set_default: Button,
    remove: Button,
    hint: Label,
    feedback: Label,
    copy: CopyDetails,
    selected: RefCell<Option<KernelEntry>>,
}

#[derive(Clone)]
struct Ctx {
    window: ApplicationWindow,
    sys: System,
    caps: Rc<Capabilities>,
    state: Rc<RefCell<AppState>>,
    overview: Box,
    kview: Rc<KernelsView>,
    /// Geração do último refresh; callbacks antigos não podem sobrescrever o estado novo.
    reload_generation: Rc<Cell<u64>>,
}

fn main() {
    // `--version` responde antes de iniciar o GTK (o launcher do ecossistema Frank usa isto para mostrar a versão instalada).
    if std::env::args()
        .skip(1)
        .any(|a| a == "--version" || a == "-V")
    {
        println!("Frank Core {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    i18n::set(i18n::detect());
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    let sys = System::new();
    let caps = sys.capabilities();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Frank Core")
        .default_width(920)
        .default_height(650)
        .build();
    let sys_for_close = sys.clone();
    window.connect_close_request(move |_| {
        sys_for_close.root.shutdown();
        glib::Propagation::Proceed
    });

    // Mesma estrutura das outras abas (título + subtítulo fixos); só o corpo é refeito a cada atualização.
    let (overview_scroll, overview_page) = scaffold(
        &tr("Overview"),
        &tr("Track the running kernel and keep a safe way back if something goes wrong."),
    );
    let overview = Box::new(Orientation::Vertical, 24);
    overview_page.append(&overview);
    let kview = Rc::new(KernelsView {
        list: ListBox::new(),
        set_default: Button::with_label(&tr("Set as default")),
        remove: Button::with_label(&tr("Remove selected")),
        hint: Label::new(None),
        feedback: Label::new(None),
        copy: CopyDetails::new(),
        selected: RefCell::new(None),
    });
    let ctx = Ctx {
        window: window.clone(),
        sys,
        caps: Rc::new(caps),
        state: Rc::new(RefCell::new(AppState::default())),
        overview,
        kview,
        reload_generation: Rc::new(Cell::new(0)),
    };

    // Distro sem suporte (imutável ou desconhecida): sem abas de ação, só Fontes e Sobre, e a
    // aba Fontes explica por que não há o que listar.
    let supported = ctx.caps.installed_list;

    let header = HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new("Frank Core", "")));
    if supported {
        let refresh = Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text(tr("Refresh"))
            .build();
        refresh.connect_clicked(glib::clone!(
            #[strong]
            ctx,
            move |_| reload(&ctx)
        ));
        header.pack_end(&refresh);
    }

    let stack = ViewStack::new();
    stack.set_vexpand(true);
    if supported {
        stack.add_titled_with_icon(
            &overview_scroll,
            Some("overview"),
            &tr("Overview"),
            "view-grid-symbolic",
        );
        stack.add_titled_with_icon(
            &kernels_page(&ctx),
            Some("kernels"),
            &tr("Installed kernels"),
            "drive-harddisk-symbolic",
        );
        stack.add_titled_with_icon(
            &ui::updates::updates_page(&ctx),
            Some("updates"),
            &tr("Updates"),
            "software-update-available-symbolic",
        );
        stack.add_titled_with_icon(
            &ui::install::install_page(&ctx),
            Some("install"),
            &tr("Install a kernel"),
            "list-add-symbolic",
        );
    }
    stack.add_titled_with_icon(
        &ui::sources::sources_page(&ctx),
        Some("sources"),
        &tr("Sources"),
        "network-server-symbolic",
    );
    stack.add_titled_with_icon(
        &about_page(&ctx),
        Some("about"),
        &tr("About"),
        "help-about-symbolic",
    );

    let switcher = adw::ViewSwitcherBar::builder()
        .stack(&stack)
        .reveal(true)
        .build();
    let content = Box::new(Orientation::Vertical, 0);
    content.append(&stack);
    content.append(&switcher);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));
    window.set_content(Some(&toolbar));
    window.present();

    if supported {
        reload(&ctx);
    }
}

// ------------------------------------------------------------------ utilidades de UI

fn page(spacing: i32) -> (ScrolledWindow, Box) {
    let scroll = ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    let content = Box::new(Orientation::Vertical, spacing);
    content.set_margin_top(32);
    content.set_margin_bottom(32);
    content.set_margin_start(72);
    content.set_margin_end(72);
    scroll.set_child(Some(&content));
    (scroll, content)
}

fn scaffold(title: &str, subtitle: &str) -> (ScrolledWindow, Box) {
    let (scroll, content) = page(16);
    let title_label = Label::new(Some(title));
    title_label.add_css_class("title-1");
    title_label.set_halign(Align::Start);
    content.append(&title_label);
    if !subtitle.is_empty() {
        content.append(&dim_label(subtitle));
    }
    (scroll, content)
}

fn dim_label(text: &str) -> Label {
    let label = Label::new(Some(text));
    label.add_css_class("dim-label");
    label.set_wrap(true);
    label.set_halign(Align::Start);
    label
}

/// Selo de estado numa linha. A cor diz o que ele é: `success` = em uso agora, `accent` = o que o
/// bootloader inicia, `dim-label` = só instalado. Antes todos eram azuis e nada se destacava.
fn badge(text: &str, class: &str) -> Label {
    let badge = Label::new(Some(text));
    badge.add_css_class("caption");
    badge.add_css_class(class);
    badge
}

fn status_icon(icon: &str, class: &str) -> gtk::Image {
    let image = gtk::Image::from_icon_name(icon);
    image.add_css_class(class);
    image
}

fn output_view(min_height: i32) -> (TextView, ScrolledWindow) {
    let view = TextView::new();
    view.set_editable(false);
    view.set_monospace(true);
    view.set_wrap_mode(WrapMode::WordChar);
    view.set_vexpand(true);
    for set in [
        TextView::set_left_margin,
        TextView::set_right_margin,
        TextView::set_top_margin,
        TextView::set_bottom_margin,
    ] {
        set(&view, 10);
    }
    let scroll = ScrolledWindow::new();
    // `card`: contorno e cantos arredondados como as listas; sem isso a área branca se perdia no fundo.
    scroll.add_css_class("card");
    scroll.set_min_content_height(min_height);
    scroll.set_child(Some(&view));
    (view, scroll)
}

fn clear(container: &Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn clear_list(list: &ListBox) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
}

fn panic_text(payload: std::boxed::Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "internal error".to_owned())
}

/// Executa `work` numa thread separada (não trava a UI) e entrega o resultado
/// na thread principal do GTK, chamando `callback` exatamente uma vez.
///
/// Um pânico dentro de `work` chega como `Err(texto)`: sem isso o callback nunca
/// rodava, o feedback ficava congelado em "Removendo…" e os botões desabilitados
/// para sempre.
fn run_in_background<T, F, C>(work: F, callback: C)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    C: FnOnce(Result<T, String>) + 'static,
{
    let (sender, receiver) = mpsc::channel::<Result<T, String>>();
    thread::spawn(move || {
        let result = std::panic::catch_unwind(AssertUnwindSafe(work)).map_err(panic_text);
        let _ = sender.send(result);
    });
    let callback = RefCell::new(Some(callback));
    // Polling em idle pode ocupar a main loop enquanto uma operação longa roda.
    // Uma verificação curta e temporizada mantém a UI responsiva sem busy-loop.
    glib::source::timeout_add_local(Duration::from_millis(50), move || {
        match receiver.try_recv() {
            Ok(result) => {
                if let Some(callback) = callback.borrow_mut().take() {
                    callback(result);
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

/// Diálogo de confirmação. A natureza destrutiva vem do chamador, nunca do texto.
fn confirm(
    ctx: &Ctx,
    heading: &str,
    body: &str,
    action: &str,
    destructive: bool,
    on_confirm: impl FnOnce() + 'static,
) {
    let dialog = AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("cancel", &tr("Cancel"));
    dialog.add_response("confirm", action);
    dialog.set_response_appearance(
        "confirm",
        if destructive {
            ResponseAppearance::Destructive
        } else {
            ResponseAppearance::Suggested
        },
    );
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.choose(
        Some(&ctx.window),
        None::<&gtk::gio::Cancellable>,
        move |response| {
            if response == "confirm" {
                on_confirm();
            }
        },
    );
}

fn inform(ctx: &Ctx, heading: &str, body: &str) {
    let dialog = AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("ok", &tr("OK"));
    dialog.choose(Some(&ctx.window), None::<&gtk::gio::Cancellable>, |_| {});
}

// ------------------------------------------------------------------ carregar / renderizar

fn reload(ctx: &Ctx) {
    let generation = ctx.reload_generation.get().wrapping_add(1);
    ctx.reload_generation.set(generation);
    ctx.kview
        .feedback
        .set_label(&tr("Reading the installed kernels…"));
    clear(&ctx.overview);
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .halign(Align::Center)
        .width_request(32)
        .height_request(32)
        .margin_top(48)
        .build();
    let loading = dim_label(&tr("Reading the installed kernels…"));
    loading.set_halign(Align::Center);
    ctx.overview.append(&spinner);
    ctx.overview.append(&loading);

    let sys = ctx.sys.clone();
    let ctx = ctx.clone();
    // Tudo é lido numa thread: `rpm -qa` tem prazo de 45 s e nunca roda na thread da interface.
    run_in_background(
        move || {
            let kernels = sys.installed_kernels();
            let running = system::running_kernel();
            let metas = sys.kernel_metapackages();
            (kernels, running, metas)
        },
        move |result| {
            if ctx.reload_generation.get() != generation {
                return;
            }
            match result {
                Err(error) => {
                    show_refresh_error(&ctx, &error, None);
                    ctx.kview
                        .feedback
                        .set_label(&trf("Error while updating: %s", &[&error]));
                }
                Ok((kernels, running, metas)) => {
                    {
                        let mut state = ctx.state.borrow_mut();
                        match kernels {
                            Ok(list) => {
                                state.kernels = list;
                                state.load_error = None;
                            }
                            Err(error) => {
                                state.kernels.clear();
                                state.load_error = Some(error);
                            }
                        }
                        state.running = running;
                        state.metas = metas;
                    }
                    if ctx.state.borrow().load_error.is_none() {
                        ctx.kview.feedback.set_label("");
                    }
                    render(&ctx);
                }
            }
        },
    );
}

fn show_refresh_error(ctx: &Ctx, message: &str, query: Option<&system::QueryError>) {
    let content = &ctx.overview;
    clear(content);
    let status = StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title(tr("Could not read the kernel state"))
        .description(message)
        .build();
    content.append(&status);
    let retry = Button::with_label(&tr("Try again"));
    retry.add_css_class("pill");
    retry.add_css_class("suggested-action");
    retry.set_halign(Align::Center);
    retry.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        move |_| reload(&ctx)
    ));
    content.append(&retry);
    // Erro de consulta: o mesmo botão opcional de copiar os detalhes.
    let copy = CopyDetails::new();
    copy.widget().set_halign(Align::Center);
    // Com a falha da consulta em mãos, o relatório leva o código de saída e a saída completa.
    let detail = query.map(|q| Ok(CommandResult::new(q.status, q.output.clone())));
    copy.show(diagnostic_text(
        ctx,
        "read installed kernels",
        detail.as_ref(),
        message,
    ));
    content.append(copy.widget());
}

fn render(ctx: &Ctx) {
    if let Some(error) = ctx.state.borrow().load_error.clone() {
        show_refresh_error(ctx, &error.message, Some(&error));
        fill_kernels(ctx);
        return;
    }
    fill_overview(ctx);
    fill_kernels(ctx);
}

/// Lê o kernel padrão do bootloader — a ÚNICA consulta que precisa de root, e por
/// isso só roda quando a pessoa pede (um popup de senha ao abrir o app, sem ninguém
/// ter clicado em nada, é um mau começo).
fn read_default(ctx: &Ctx, button: Button) {
    if !ctx.caps.default_kernel {
        return;
    }
    ctx.kview
        .feedback
        .set_label(&tr("Authenticating to read the default kernel…"));
    let sys = ctx.sys.clone();
    let ctx = ctx.clone();
    run_in_background(
        move || sys.read_default_kernel(),
        move |result| {
            button.set_sensitive(true);
            match result {
                Ok(DefaultRead::Known(version)) => {
                    ctx.kview.feedback.set_label("");
                    ctx.state.borrow_mut().default = Some(version);
                }
                Ok(DefaultRead::Unavailable(why)) => ctx.kview.feedback.set_label(&why),
                Err(error) => ctx
                    .kview
                    .feedback
                    .set_label(&trf("Error while updating: %s", &[&error])),
            }
            render(&ctx);
        },
    );
}

fn fill_overview(ctx: &Ctx) {
    let content = &ctx.overview;
    clear(content);
    let state = ctx.state.borrow();
    let caps = &ctx.caps;

    let running_group = PreferencesGroup::builder().title(tr("Running")).build();
    let active_title = if state.running.is_empty() {
        tr("Could not identify")
    } else {
        state.running.clone()
    };
    let active = ActionRow::builder()
        .title(active_title)
        .subtitle(tr("Kernel in use right now"))
        .build();
    active.add_prefix(&status_icon("emblem-ok-symbolic", "success"));
    active.add_suffix(&badge(&tr("Active"), "success"));
    running_group.add(&active);

    if caps.default_kernel {
        let known = state.default_version().map(str::to_owned);
        let (title, subtitle) = match &known {
            Some(version) => (version.clone(), tr("Kernel chosen for the next boot")),
            None => (
                tr("Could not read the default"),
                tr("Reading the bootloader asks for your password. Do it now, or set a version in the Installed kernels tab."),
            ),
        };
        let default = ActionRow::builder().title(title).subtitle(subtitle).build();
        default.set_subtitle_lines(0);
        default.add_prefix(&status_icon("starred-symbolic", "accent"));
        default.add_suffix(&badge(&tr("Default"), "accent"));
        if known.is_none() {
            // Botão explícito em vez de consulta automática: o app só pede a senha no
            // momento em que a pessoa decide que quer saber.
            let read = Button::with_label(&tr("Read it"));
            read.set_valign(Align::Center);
            read.connect_clicked(glib::clone!(
                #[strong]
                ctx,
                move |button| {
                    button.set_sensitive(false);
                    read_default(&ctx, button.clone());
                }
            ));
            default.add_suffix(&read);
        }
        running_group.add(&default);
    } else {
        // Sem `pkexec`, o padrão não pode ser consultado com segurança: dizer
        // "definido pelo bootloader" afirmaria um fato que ninguém verificou.
        let title = if caps.privileged_reason.is_empty() {
            tr("Default set by the bootloader")
        } else {
            tr("The default kernel cannot be read")
        };
        let subtitle = if !caps.privileged_reason.is_empty() {
            caps.privileged_reason.clone()
        } else if !caps.unsupported_reason.is_empty() {
            caps.unsupported_reason.clone()
        } else {
            tr("This app does not change the default kernel on this distribution.")
        };
        let info = ActionRow::builder().title(title).subtitle(subtitle).build();
        info.set_subtitle_lines(0);
        info.add_prefix(&status_icon("dialog-information-symbolic", "accent"));
        running_group.add(&info);
    }
    content.append(&running_group);

    let safety = PreferencesGroup::builder().title(tr("Protection")).build();
    // O texto não pode afirmar um kernel de reserva que não existe: com um kernel só,
    // a máquina não tem para onde voltar, e a proteção de remoção não cria um.
    let fallback = if state.kernels.len() >= logic::MIN_KERNELS_AFTER_REMOVAL {
        let row = ActionRow::builder().title(tr("Fallback kernel available")).subtitle(tr("Removal is blocked when the running/default kernel or fallback cannot be verified. No override is provided.")).build();
        row.add_prefix(&status_icon("security-high-symbolic", "success"));
        row
    } else {
        let row = ActionRow::builder()
            .title(tr("No fallback kernel"))
            .subtitle(tr("Only one kernel is installed. If it fails to boot there is no other to go back to. Install a second one in the Install a kernel tab."))
            .build();
        row.set_subtitle_lines(0);
        row.add_prefix(&status_icon("dialog-warning-symbolic", "warning"));
        row
    };
    safety.add(&fallback);
    content.append(&safety);

    // O texto diz qual ação está disponível: nas distribuições suportadas o app
    // pode definir explicitamente o kernel padrão quando tem acesso privilegiado.
    let notice = trf(
        "Installed kernels detected: %d. The only action available is to explicitly set the default kernel.",
        &[&state.kernels.len()],
    );
    content.append(&dim_label(&notice));
}

// ------------------------------------------------------------------ aba Kernels instalados

fn kernels_page(ctx: &Ctx) -> ScrolledWindow {
    let (scroll, content) = scaffold(&tr("Installed kernels"), "");
    let view = &ctx.kview;

    view.list.add_css_class("boxed-list");
    view.list.set_selection_mode(SelectionMode::Single);
    content.append(&view.list);

    let actions = Box::new(Orientation::Horizontal, 12);
    view.remove.add_css_class("destructive-action");
    view.set_default.set_sensitive(false);
    view.remove.set_sensitive(false);
    actions.append(&view.set_default);
    actions.append(&view.remove);
    content.append(&actions);

    view.hint.add_css_class("dim-label");
    view.hint.set_wrap(true);
    view.hint.set_halign(Align::Start);
    view.hint.set_visible(false);
    content.append(&view.hint);

    view.feedback.set_halign(Align::Start);
    view.feedback.set_wrap(true);
    if !ctx.caps.privileged_reason.is_empty() {
        view.feedback.set_label(&ctx.caps.privileged_reason);
    }
    content.append(&view.feedback);
    content.append(view.copy.widget());

    view.list.connect_row_selected(glib::clone!(
        #[strong]
        ctx,
        move |_, row| {
            // `row.index()` pode ser -1; indexar com isso pegaria o ÚLTIMO kernel, que a
            // pessoa não escolheu — e o botão de remover age nele.
            let choice = row
                .and_then(|row| usize::try_from(row.index()).ok())
                .and_then(|i| ctx.state.borrow().kernels.get(i).cloned());
            *ctx.kview.selected.borrow_mut() = choice;
            sync_actions(&ctx);
        }
    ));
    view.set_default.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        move |_| on_set_default(&ctx)
    ));
    view.remove.connect_clicked(glib::clone!(
        #[strong]
        ctx,
        move |_| on_remove(&ctx)
    ));
    scroll
}

fn fill_kernels(ctx: &Ctx) {
    let view = &ctx.kview;
    clear_list(&view.list);
    {
        let state = ctx.state.borrow();
        for entry in &state.kernels {
            let (label, class) = if logic::kernel_matches_running(&entry.version, &state.running) {
                (tr("Running"), "success")
            } else if state.is_default(entry) {
                (tr("Default"), "accent")
            } else {
                (tr("Installed"), "dim-label")
            };
            // ActionRow já é uma ListBoxRow: embrulhar numa segunda quebra foco e seleção.
            let row = ActionRow::builder()
                .title(entry.version.as_str())
                .subtitle(logic::kind_label(&entry.kind))
                .build();
            row.add_suffix(&badge(&label, class));
            view.list.append(&row);
        }
        if let Some(error) = &state.load_error {
            view.feedback
                .set_label(&trf("Error while updating: %s", &[error]));
        }
    }
    // As linhas são NOVAS: a seleção antiga não aponta para nada que exista na tela.
    view.list.unselect_all();
    *view.selected.borrow_mut() = None;
    sync_actions(ctx);
}

/// Recalcula os dois botões. A decisão de remover NÃO é refeita aqui com regra
/// própria: é `logic::check_kernel_removal`, a mesma função que o comando destrutivo
/// consulta de novo no instante da remoção.
fn sync_actions(ctx: &Ctx) {
    let view = &ctx.kview;
    let state = ctx.state.borrow();
    let caps = &ctx.caps;
    let entry = view.selected.borrow().clone();

    view.set_default.set_visible(caps.set_default);
    view.remove.set_visible(caps.remove);

    let is_default = entry.as_ref().map(|e| state.is_default(e)).unwrap_or(false);
    view.set_default
        .set_sensitive(caps.set_default && entry.is_some() && !is_default);

    let mut allowed = false;
    let mut reason = String::new();
    if let (Some(entry), true) = (&entry, caps.remove) {
        if state.running.is_empty() {
            reason = tr("Could not identify the running kernel, so there is no way to check whether this one is safe to remove.");
        } else {
            // O padrão em cache pode não ter sido lido ainda (`None`): a regra 3 só se
            // aplica quando se sabe. O comando de remoção relê do bootloader.
            let verdict = logic::check_kernel_removal_full(
                entry,
                &state.running,
                state.default_version(),
                &state.kernels,
                &state.metas,
            );
            allowed = verdict.allowed;
            reason = verdict.reason;
        }
    }
    view.remove.set_sensitive(allowed);
    // Botão cinza sem explicação é um beco sem saída: o motivo fica visível.
    view.hint.set_visible(!reason.is_empty());
    view.hint.set_label(&reason);
}

fn on_set_default(ctx: &Ctx) {
    let Some(entry) = ctx.kview.selected.borrow().clone() else {
        return;
    };
    let body = trf(
        "%s will be used on the next boot. The current kernel will not be removed.",
        &[&entry.version],
    );
    let action_ctx = ctx.clone();
    confirm(
        ctx,
        &tr("Set the default kernel?"),
        &body,
        &tr("Set as default"),
        false,
        move || {
            action_ctx.kview.set_default.set_sensitive(false);
            action_ctx.kview.remove.set_sensitive(false);
            action_ctx
                .kview
                .feedback
                .set_label(&tr("Authenticating and applying the change…"));
            action_ctx.kview.copy.hide();

            let (sys, target) = (action_ctx.sys.clone(), entry.clone());
            run_in_background(
                move || sys.set_default_kernel(&target),
                move |result| {
                    if matches!(&result, Ok(r) if r.success()) {
                        action_ctx
                            .kview
                            .feedback
                            .set_label(&trf("Default kernel changed to %s.", &[&entry.version]));
                        // A consulta autenticada acabou de acontecer: o valor novo já é conhecido.
                        action_ctx.state.borrow_mut().default = Some(Some(entry.version.clone()));
                        reload(&action_ctx);
                    } else {
                        let message = failure_text(Fail::SetDefault, &result);
                        action_ctx.kview.feedback.set_label(&message);
                        action_ctx.kview.copy.show(diagnostic_text(
                            &action_ctx,
                            "set default kernel",
                            Some(&result),
                            &message,
                        ));
                        // As regras de segurança continuam valendo: rederiva os botões, não os religa na mão.
                        sync_actions(&action_ctx);
                    }
                },
            );
        },
    );
}

fn on_remove(ctx: &Ctx) {
    let Some(entry) = ctx.kview.selected.borrow().clone() else {
        return;
    };
    // Botão desabilitado não explica nada: se chegar aqui por teclado, o motivo aparece.
    if ctx.kview.hint.is_visible() {
        inform(
            ctx,
            &tr("This kernel cannot be removed"),
            &ctx.kview.hint.label(),
        );
        return;
    }
    let body = trf("%s will be permanently removed from the system. This cannot be undone. At least one other kernel will stay installed as a fallback.", &[&entry.version]);
    let action_ctx = ctx.clone();
    confirm(
        ctx,
        &tr("Remove this kernel?"),
        &body,
        &tr("Remove"),
        true,
        move || {
            action_ctx.kview.set_default.set_sensitive(false);
            action_ctx.kview.remove.set_sensitive(false);
            action_ctx.kview.feedback.set_label(&tr("Removing kernel…"));
            action_ctx.kview.copy.hide();

            let (sys, target) = (action_ctx.sys.clone(), entry.clone());
            run_in_background(
                move || sys.remove_kernel(&target),
                move |result| {
                    if matches!(&result, Ok(r) if r.success()) {
                        action_ctx
                            .kview
                            .feedback
                            .set_label(&trf("Kernel %s removed successfully.", &[&entry.version]));
                        reload(&action_ctx);
                    } else {
                        let message = failure_text(Fail::Remove, &result);
                        action_ctx.kview.feedback.set_label(&message);
                        action_ctx.kview.copy.show(diagnostic_text(
                            &action_ctx,
                            "remove kernel",
                            Some(&result),
                            &message,
                        ));
                        // Recalcula a política e reabilita somente as ações permitidas;
                        // o erro operacional permanece no feedback e no relatório.
                        sync_actions(&action_ctx);
                    }
                },
            );
        },
    );
}

// ------------------------------------------------------------------ aba Atualizações

// ------------------------------------------------------------------ aba Instalar Kernel

// ------------------------------------------------------------------ aba Sobre

fn about_page(ctx: &Ctx) -> ScrolledWindow {
    let scroll = ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);

    let status = StatusPage::builder()
        .icon_name("drive-harddisk-symbolic")
        .title("Frank Core")
        .description(tr("Kernel management."))
        .build();

    // Informações no mesmo formato de linha das outras abas (valor selecionável, para copiar).
    let group = PreferencesGroup::new();
    for (title, value) in [
        (tr("Version"), env!("CARGO_PKG_VERSION").to_owned()),
        (tr("System"), ctx.sys.distro.pretty.clone()),
        (
            tr("Desktop environment"),
            tr(desktop::Desktop::detect().label()),
        ),
        (tr("License"), "GPL-3.0-or-later".to_owned()),
    ] {
        let row = ActionRow::builder()
            .title(title)
            .subtitle(value)
            .subtitle_selectable(true)
            .build();
        row.add_css_class("property");
        group.add(&row);
    }

    let author = Label::new(Some(&tr("Made by Rigo")));
    author.add_css_class("dim-label");
    author.set_margin_top(18);

    let content = Box::new(Orientation::Vertical, 0);
    content.append(
        &adw::Clamp::builder()
            .maximum_size(460)
            .child(&group)
            .build(),
    );
    content.append(&author);
    status.set_child(Some(&content));
    scroll.set_child(Some(&status));
    scroll
}
