//! Lógica pura do Frank Core: sem GTK, sem subprocessos, sem root.
//!
//! Tudo aqui é determinístico e testável com `cargo test`. As regras de
//! segurança (quando um kernel pode ser removido, como reconhecer o kernel em
//! execução, o que conta como pacote de kernel) vivem neste módulo de lógica;
//! a interface e o código que roda comandos só chamam estas funções, para que
//! não existam duas cópias da regra. A comparação de versões e os testes ficam
//! em submódulos próprios, assim como capacidades e inventários de pacotes.
//!
//! É o porte do gerenciador de kernels da base original do ecossistema.

use crate::i18n::{tr, trf};
use regex::Regex;
use std::collections::{BTreeSet, HashSet};
use std::sync::OnceLock;

/// Acesso mínimo ao sistema de arquivos, injetado para testar a leitura das
/// configurações de repositórios sem depender da máquina hospedeira.
pub trait Fs {
    fn read(&self, path: &str) -> Option<String>;
    fn is_file(&self, path: &str) -> bool;
    fn is_dir(&self, path: &str) -> bool;
    /// Nomes (não caminhos) dos arquivos do diretório, ordenados.
    fn list(&self, dir: &str) -> Vec<String>;
}

/// Quantos kernels precisam sobrar depois de uma remoção: um é o novo, o outro
/// é a única forma de voltar se o novo não inicializar (driver de vídeo novo,
/// initramfs que não monta o root encriptado...). Um só kernel não é fallback.
pub const MIN_KERNELS_AFTER_REMOVAL: usize = 2;

/// Códigos que significam "a sessão privilegiada não existe mais" (senha
/// cancelada, pkexec ausente), e não "o comando falhou".
pub const AUTH_DEAD_STATUSES: [i32; 2] = [126, 127];

/// Palavras que, como TOKEN INTEIRO no nome do pacote, indicam que ele não é
/// um kernel instalável. Por token, nunca por substring: `kernel-rt` e
/// `linux-lts` são kernels válidos, e `linux-rapid` não cai por conter `api`.
pub const BLOCKED_WORDS: [&str; 13] = [
    "rescue", "debug", "devel", "modules", "headers", "tools", "doc", "docs", "firmware", "dbg",
    "dbgsym", "perf", "api",
];

/// Pacotes de kernel que as consultas do dnf pedem. UMA lista para a consulta
/// principal e para a de reserva: com listas diferentes, `kernel-longterm` e
/// `kernel-vanilla*` sumiam da aba toda vez que o cache do dnf estava vazio.
pub const FEDORA_KERNEL_NAMES: [&str; 5] = [
    "kernel",
    "kernel-core",
    "kernel-cachyos*",
    "kernel-longterm",
    "kernel-vanilla*",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelEntry {
    /// Versão como o gerenciador informa (o formato varia por distro).
    pub version: String,
    /// Rótulo em inglês (msgid): "Fedora", "LongTerm", "LTS"... Use `kind_label`.
    pub kind: String,
    /// Nome exato do pacote.
    pub package: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandResult {
    pub status: i32,
    pub output: String,
}

impl CommandResult {
    pub fn new(status: i32, output: impl Into<String>) -> Self {
        Self {
            status,
            output: output.into(),
        }
    }

    pub fn success(&self) -> bool {
        self.status == 0
    }
}

/// Resultado de ler o kernel padrão do bootloader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultRead {
    /// `None` = o bootloader não informou um padrão reconhecível.
    Known(Option<String>),
    /// A sessão privilegiada morreu antes de ler. NÃO é "sem padrão": quem
    /// decide uma remoção precisa FALHAR FECHADO nesse caso.
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovalVerdict {
    pub allowed: bool,
    pub reason: String,
}

impl RemovalVerdict {
    fn yes() -> Self {
        Self {
            allowed: true,
            reason: String::new(),
        }
    }

    fn no(reason: impl Into<String>) -> Self {
        Self {
            allowed: false,
            reason: reason.into(),
        }
    }
}

mod capabilities;
pub use capabilities::{capabilities, kind_label, Capabilities, ExtraId, ExtraKernel};

// ------------------------------------------------------------ versões

mod version;
pub use version::{kernel_matches_running, natural_key};

mod packages;
pub use packages::*;

mod cpu;
pub use cpu::{package_requires_x86_64_v3, supports_x86_64_v3};

// ------------------------------------------------------------ kernel padrão

/// Fedora: versão na saída de `grubby --default-kernel`, procurando entre
/// TODAS as linhas a que contém o caminho (avisos antes dele não atrapalham).
pub fn parse_default_fedora(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix("/boot/vmlinuz-"))
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn re_deb_default() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+\.\d+\.\d+(?:[-+]\S+)?)").expect("regex"))
}

/// Debian: `saved_entry=` na saída do `grub-editenv list`. Sem `saved_entry`
/// o padrão é "o mais novo", decidido pelo GRUB em tempo de boot.
pub fn parse_default_debian(output: &str) -> Option<String> {
    for line in output.lines() {
        if let Some(entry) = line.strip_prefix("saved_entry=") {
            let entry = entry.trim();
            // O GRUB acrescenta `-advanced-<id>` ao título da entrada; esse
            // sufixo identifica a categoria do menu, não faz parte da versão.
            let entry = entry
                .split_once("-advanced")
                .map_or(entry, |(version, _)| version);
            // Um título sem versão de kernel não é uma identificação segura.
            // Retornar o texto bruto (ex.: "Ubuntu") fazia a proteção de remoção
            // acreditar que havia um kernel padrão conhecido.
            return re_deb_default().captures(entry).map(|c| c[1].to_owned());
        }
    }
    None
}

/// `grubby` só faz sentido com GRUB2. Instalações com systemd-boot puro não
/// têm os arquivos do GRUB, e rodar grubby ali não tem efeito previsível.
pub fn fedora_uses_grub(is_dir: impl Fn(&str) -> bool) -> bool {
    let has_grub = is_dir("/boot/grub2") || is_dir("/boot/efi/EFI/fedora");
    let looks_like_systemd_boot_only = is_dir("/boot/loader/entries") && !has_grub;
    has_grub && !looks_like_systemd_boot_only
}

// ------------------------------------------------------------ remoção

/// Diz se `entry` pode ser removido sem deixar a máquina sem boot.
///
/// Fonte única da regra: a interface usa para desabilitar o botão e o comando
/// destrutivo usa DE NOVO no instante da remoção, porque entre a tela e o
/// clique o estado muda.
///
/// `default`: `None` = não consultado ou desconhecido (a regra 3 não se
/// aplica); `Some(v)` = o kernel que o bootloader aponta.
///
/// Regras, na ordem:
/// 1. O kernel em execução não é removível.
/// 2. Se nem ele foi identificado, NADA é removível (falha fechado: sem isso a
///    regra 1 vira decorativa).
/// 3. O kernel que o bootloader aponta não é removível.
/// 4. Precisam sobrar ao menos `MIN_KERNELS_AFTER_REMOVAL` kernels.
pub fn check_kernel_removal(
    entry: &KernelEntry,
    running: &str,
    default: Option<&str>,
    installed: &[KernelEntry],
) -> RemovalVerdict {
    if running.is_empty() {
        return RemovalVerdict::no(tr(
            "Could not identify the running kernel; refusing to remove anything, because there is no way to tell what is needed for the next boot.",
        ));
    }
    if kernel_matches_running(&entry.version, running) {
        return RemovalVerdict::no(trf(
            "This is the kernel that is running right now (%s).",
            &[&running],
        ));
    }
    if let Some(default) = default {
        if !default.is_empty() && kernel_matches_running(&entry.version, default) {
            return RemovalVerdict::no(tr(
                "This is the kernel the bootloader is set to boot. Changing that first, or leaving it installed, keeps the machine bootable.",
            ));
        }
    }
    // Compara por VERSÃO, não por nome: no Fedora todos são `kernel-core`. E se
    // a entrada não está na varredura, conta como sobrevivente (lado que preserva).
    let present = installed.iter().any(|k| k.version == entry.version);
    let mut remaining = installed
        .iter()
        .filter(|k| k.version != entry.version)
        .count();
    if !present {
        remaining += 1;
    }
    if remaining < MIN_KERNELS_AFTER_REMOVAL {
        return RemovalVerdict::no(trf(
            "Removing this would leave the machine with only %d kernel, and there is no second one to fall back to if the newest fails to boot. Keep at least %d.",
            &[&remaining, &MIN_KERNELS_AFTER_REMOVAL],
        ));
    }
    RemovalVerdict::yes()
}

/// Confere que o que foi VISADO saiu, em vez de acreditar no status.
///
/// `dnf remove`/`apt-get purge` de um pacote já removido responde com status 0
/// ("No packages marked for removal."). Sem esta conferência a tela escreveria
/// "removido com sucesso" para uma remoção que não removeu nada. A conferência
/// é pelos NOMES visados (duas variantes do mesmo kernel têm a MESMA versão).
pub fn confirm_removal(
    entry: &KernelEntry,
    targeted: &[String],
    remaining: Result<Vec<KernelEntry>, String>,
    result: CommandResult,
) -> CommandResult {
    let remaining = match remaining {
        Ok(list) => list,
        Err(_) => {
            let warning = tr("The command succeeded, but I could not re-read the installed kernels to confirm the removal.");
            return CommandResult::new(
                1,
                format!("{}\n{warning} The package operation may have completed, but its result is unverified; inspect the package manager before retrying.", result.output).trim(),
            );
        }
    };
    let packages: HashSet<&str> = remaining.iter().map(|k| k.package.as_str()).collect();
    let still_there: BTreeSet<&str> = targeted
        .iter()
        .filter(|p| !p.is_empty() && packages.contains(p.as_str()))
        .map(String::as_str)
        .collect();
    if !still_there.is_empty() {
        let names = still_there.into_iter().collect::<Vec<_>>().join(", ");
        return CommandResult::new(
            1,
            format!(
                "{}\n{}",
                trf("The package manager reported success, but these packages are still installed: %s. Nothing was removed.", &[&names]),
                result.output
            ),
        );
    }
    // No Fedora o nome não discrimina; a VERSÃO é o único resto de informação.
    if !entry.package.is_empty()
        && remaining
            .iter()
            .any(|k| k.package == entry.package && k.version == entry.version)
    {
        return CommandResult::new(
            1,
            format!(
                "{}\n{}",
                trf("The package manager reported success, but %s is still installed. Nothing was removed.", &[&entry.version]),
                result.output
            ),
        );
    }
    result
}

// ------------------------------------------------------------ apt: espera pelo lock

/// Quanto o apt espera, em segundos, por um lock que outro processo segura.
/// Num sistema recém-instalado o atualizador costuma segurar o lock do dpkg nos
/// primeiros minutos. O valor é curto de propósito: a espera consome o prazo do
/// comando, e estourá-lo no meio do dpkg deixa pacote pela metade.
pub const APT_LOCK_WAIT: u32 = 45;

const APT_ONLY_SIMULATES: [&str; 6] = [
    "-s",
    "--simulate",
    "--just-print",
    "--dry-run",
    "--recon",
    "--no-act",
];

/// Acrescenta `-o DPkg::Lock::Timeout=N` aos `apt-get` que escrevem. Não vale
/// para `apt-get update` (ele trava no lock de `/var/lib/apt/lists` e ignora a
/// opção) nem para simulações.
pub fn with_apt_lock_wait(command: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"\bapt-get((?:\s+-\S+)*)\s+(install|remove|purge|upgrade|dist-upgrade|autoremove)\b",
        )
        .expect("regex")
    });
    re.replace_all(command, |caps: &regex::Captures| {
        let opts = &caps[1];
        if command.contains("Lock::Timeout")
            || opts
                .split_whitespace()
                .any(|f| APT_ONLY_SIMULATES.contains(&f))
        {
            return caps[0].to_owned();
        }
        format!(
            "apt-get -o DPkg::Lock::Timeout={APT_LOCK_WAIT}{opts} {}",
            &caps[2]
        )
    })
    .into_owned()
}

/// Kernel upstream do Fedora Project: habilita o COPR e atualiza os pacotes de kernel (e os
/// que andam junto) a partir dele, como na página oficial. `allow_vendor_change` é necessário
/// porque os pacotes mudam de "fornecedor" (Fedora → COPR).
pub const VANILLA_STABLE_COMMAND: &str = "dnf -y copr enable @kernel-vanilla/stable && dnf -y --setopt=allow_vendor_change=1 upgrade $(rpm -qa --qf '%{name}\\n' 'kernel*' 'libperf*' perf python3-perf rtla rv | sort -u)";

// ------------------------------------------------------------ Secure Boot

/// Variável EFI que guarda o estado do Secure Boot. Legível por usuário comum.
pub const SECURE_BOOT_VAR: &str =
    "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";

/// A variável tem 4 bytes de atributos e 1 byte de valor (1 = ligado).
pub fn parse_secure_boot(data: &[u8]) -> Option<bool> {
    if data.len() < 5 {
        return None;
    }
    match data[4] {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Aviso sobre Secure Boot para a confirmação de kernels que NÃO são assinados
/// pela distribuição (XanMod, Liquorix e CachyOS). `None` = não deu para
/// saber (sistema BIOS, sem permissão): o aviso fica genérico, nunca omitido.
pub fn secure_boot_note(state: Option<bool>) -> String {
    match state {
        Some(true) => tr("Secure Boot is ON on this machine and this kernel is not signed for it: the machine will probably refuse to start with it. Turn Secure Boot off in the firmware first, or keep using the signed distribution kernel. The current kernel stays installed as a way back."),
        Some(false) => tr("Secure Boot is off, so this unsigned kernel can start. If you turn Secure Boot on later, this kernel will stop booting; the current kernel stays installed as a way back."),
        None => tr("This kernel is not signed for Secure Boot. If Secure Boot is on, the machine may refuse to start with it; the current kernel stays installed as a way back."),
    }
}

// ------------------------------------------------------------ diagnóstico

/// Tudo o que vale copiar para um relatório de erro. Montado só na hora, na memória; o app
/// não grava isto em disco.
pub struct Diagnostic<'a> {
    /// Nome técnico da operação (`remove kernel`, `check updates`...). Fica em inglês: é para
    /// quem recebe o relatório, não para a interface.
    pub operation: &'a str,
    pub app_version: &'a str,
    /// Distribuição como o os-release informa.
    pub system: &'a str,
    pub backend: &'a str,
    pub status: Option<i32>,
    /// A mensagem que a interface mostrou.
    pub message: &'a str,
    /// A saída do comando, quando existe.
    pub output: &'a str,
    pub home: Option<&'a str>,
}

/// Máximo de caracteres da saída no relatório (fica o FINAL, onde o erro costuma estar).
const DIAGNOSTIC_MAX_OUTPUT: usize = 20_000;

/// Tira do texto o que não deve sair do computador por engano: credenciais em URL, valores de
/// `password=`/`token=`/`secret=`/`api_key=`, cabeçalhos `Authorization`/`Bearer`, e a pasta da
/// pessoa (vira `~`). Não é uma garantia de anonimato, é uma rede de segurança.
pub fn redact(text: &str, home: Option<&str>) -> String {
    static URL_CREDS: OnceLock<Regex> = OnceLock::new();
    static SECRET_KV: OnceLock<Regex> = OnceLock::new();
    static BEARER: OnceLock<Regex> = OnceLock::new();
    let url_creds = URL_CREDS.get_or_init(|| {
        Regex::new(r"(?i)([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^/\s@]+@").expect("regex")
    });
    let secret_kv = SECRET_KV.get_or_init(|| {
        Regex::new(r"(?i)\b(password|passwd|passphrase|pwd|token|secret|api[_-]?key|access[_-]?key|authorization)\b(\s*[=:]\s*)\S+").expect("regex")
    });
    let bearer = BEARER.get_or_init(|| {
        Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}").expect("regex")
    });

    let mut out = text.to_owned();
    if let Some(home) = home
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| !h.is_empty())
    {
        out = out.replace(home, "~");
    }
    out = url_creds.replace_all(&out, "${1}***@").into_owned();
    // `Bearer`/`Basic` primeiro: em `Authorization: Bearer <token>`, a regra de chave=valor
    // levaria só a palavra "Bearer" e deixaria o token passar.
    out = bearer.replace_all(&out, "${1} ***").into_owned();
    out = secret_kv.replace_all(&out, "${1}${2}***").into_owned();
    out
}

pub fn build_diagnostic(d: &Diagnostic) -> String {
    let clean = |t: &str| redact(t, d.home);
    let mut output = clean(d.output.trim());
    if output.chars().count() > DIAGNOSTIC_MAX_OUTPUT {
        let skip = output.chars().count() - DIAGNOSTIC_MAX_OUTPUT;
        output = format!(
            "[...cut...]\n{}",
            output.chars().skip(skip).collect::<String>()
        );
    }
    let status = d
        .status
        .map(|c| c.to_string())
        .unwrap_or_else(|| "not available".to_owned());
    let mut report = format!(
        "Frank Core diagnostic\nVersion: {}\nSystem: {} (backend: {})\nOperation: {}\nExit code: {}\nMessage shown: {}\n",
        d.app_version,
        clean(d.system),
        d.backend,
        d.operation,
        status,
        clean(d.message.trim()),
    );
    if !output.is_empty() {
        report.push_str("\nCommand output:\n");
        report.push_str(&output);
        report.push('\n');
    }
    report
}

// ------------------------------------------------------------ texto

/// Aspas simples seguras para uma linha de shell (equivalente a `shlex.quote`).
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// Mensagem de falha com o que o comando realmente disse, não só o código.
/// `template` já vem TRADUZIDO e tem `(code %d)%s`.
pub fn format_failure(template: &str, result: &CommandResult) -> String {
    let output = result.output.trim();
    let mut shown: String = output.chars().take(200).collect();
    if output.chars().count() > 200 {
        shown.push('…');
    }
    let detail = if shown.is_empty() {
        String::new()
    } else {
        format!(": {shown}")
    };
    crate::i18n::fill(template, &[result.status.to_string(), detail])
}

#[cfg(test)]
#[path = "logic/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "logic/fake_fs.rs"]
pub mod fake_fs;
