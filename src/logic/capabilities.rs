//! Capacidades disponíveis por backend de distribuição.

use crate::distro::Backend;
use crate::i18n::tr;

/// Kernels modificados que o app instala com um clique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraId {
    CachyOs,
    XanMod,
    Liquorix,
    /// Kernels upstream sem alteração, do COPR oficial `@kernel-vanilla/stable` do Fedora Project.
    VanillaStable,
    /// Kernel mais novo do próprio Debian, pelo repositório oficial `<codinome>-backports`.
    DebianBackports,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtraKernel {
    pub id: ExtraId,
    /// Texto do botão (já traduzido).
    pub label: String,
}

fn extra(id: ExtraId, label: String) -> ExtraKernel {
    ExtraKernel { id, label }
}

/// O que este backend consegue fazer. A interface usa isto para decidir o que
/// mostrar e habilitar — nunca tenta uma ação fora do que está aqui.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub installed_list: bool,
    pub default_kernel: bool,
    pub set_default: bool,
    pub remove: bool,
    pub check_updates: bool,
    pub download_updates: bool,
    /// Kernels modificados que dá para instalar com um clique nesta distro.
    pub extra_kernels: Vec<ExtraKernel>,
    pub unsupported_reason: String,
    /// Por que as ações privilegiadas estão desligadas (sem pkexec). Vazio no
    /// caso normal. Separado de `unsupported_reason` porque o motivo é outro: o
    /// backend é suportado, só falta poder pedir senha.
    pub privileged_reason: String,
}

/// O que cada backend consegue, ignorando se há elevação disponível.
pub fn backend_capabilities(backend: Backend) -> Capabilities {
    match backend {
        Backend::Fedora => Capabilities {
            installed_list: true,
            default_kernel: true,
            set_default: true,
            remove: true,
            check_updates: true,
            download_updates: true,
            extra_kernels: vec![
                extra(ExtraId::CachyOs, tr("Install the CachyOS kernel")),
                extra(
                    ExtraId::VanillaStable,
                    tr("Install the upstream kernel (Fedora Project)"),
                ),
            ],
            ..Default::default()
        },
        Backend::Debian => Capabilities {
            installed_list: true,
            default_kernel: true,
            set_default: true,
            remove: true,
            check_updates: true,
            download_updates: true,
            extra_kernels: vec![
                extra(
                    ExtraId::DebianBackports,
                    tr("Install the newest Debian kernel (backports)"),
                ),
                extra(ExtraId::XanMod, tr("Install the XanMod kernel")),
                extra(ExtraId::Liquorix, tr("Install the Liquorix kernel")),
            ],
            ..Default::default()
        },
        Backend::Atomic => Capabilities {
            installed_list: false,
            unsupported_reason: tr(
                "This is an immutable system based on rpm-ostree (Silverblue, Bazzite, Kinoite...). The kernel is managed per deployment, not by dnf/grubby — use `rpm-ostree status` and `rpm-ostree kernel-args` in a terminal.",
            ),
            ..Default::default()
        },
        Backend::Unknown => Capabilities {
            installed_list: false,
            unsupported_reason: tr("No compatible package manager (dnf or apt) was found."),
            ..Default::default()
        },
    }
}

/// O que dá para fazer aqui — e o que NÃO dá porque falta o `pkexec`.
pub fn capabilities(backend: Backend, has_pkexec: bool) -> Capabilities {
    let mut caps = backend_capabilities(backend);
    if !caps.installed_list || has_pkexec {
        return caps;
    }
    caps.set_default = false;
    caps.remove = false;
    caps.check_updates = false;
    caps.download_updates = false;
    caps.extra_kernels.clear();
    // Fedora e Debian leem o padrão com `grubby`/`grub-editenv`, que é root.
    caps.default_kernel = false;
    caps.privileged_reason = tr(
        "This system has no pkexec (polkit), so Frank Core cannot ask for your password. Actions that change the system — installing, removing or choosing a kernel — are unavailable. Reading the installed kernels and the kernel sources still works.",
    );
    caps
}

/// Texto do rótulo de um tipo de kernel (o `kind` é o msgid em inglês).
pub fn kind_label(kind: &str) -> String {
    match kind {
        "Fedora" => tr("Fedora"),
        "LongTerm" => tr("Long Term"),
        "Vanilla" => tr("Vanilla"),
        "CachyOS" => tr("CachyOS"),
        "Debian" => tr("Debian"),
        "XanMod" => tr("XanMod"),
        "Liquorix" => tr("Liquorix"),
        "Generic" => tr("Generic"),
        "Cloud" => tr("Cloud"),
        "Low Latency" => tr("Low Latency"),
        "Kernel" => tr("Kernel"),
        "Additional kernel" => tr("Additional kernel"),
        "LTS" => tr("LTS"),
        "Realtime" => tr("Realtime"),
        "Realtime LTS" => tr("Realtime LTS"),
        other => other.to_owned(),
    }
}
