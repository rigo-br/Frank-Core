//! Parsers e inventários de pacotes de kernel por família de distribuição.

use super::*;
use crate::distro::Backend;

/// Fedora: `rpm -qa --qf '%{NAME}\t%{VERSION}-%{RELEASE}.%{ARCH}\n'`.
pub fn parse_rpm_kernels(text: &str) -> Vec<KernelEntry> {
    let mut seen = HashSet::new();
    let mut kernels = Vec::new();
    for line in text.lines() {
        let Some((name, version)) = line.split_once('\t') else {
            continue;
        };
        let is_kernel_core = name == "kernel-core"
            || (name.starts_with("kernel-")
                && name.ends_with("-core")
                && !name.contains("modules"));
        if !is_kernel_core || !seen.insert(version.to_owned()) {
            continue;
        }
        // Os kernels do COPR @kernel-vanilla do Fedora Project se chamam `kernel-core`: só a
        // RELEASE (`7.1.0-0.rc3...vanilla.fc44`) os distingue. Olhar só o nome nunca
        // achava "Vanilla" num Fedora real.
        let kind = if name.contains("cachyos") || version.contains("cachyos") {
            "CachyOS"
        } else if name.contains("longterm") || name.contains("-lt") {
            "LongTerm"
        } else if name.contains("vanilla") || version.contains(".vanilla.") {
            "Vanilla"
        } else if name == "kernel-core" {
            "Fedora"
        } else {
            "Additional kernel"
        };
        kernels.push(KernelEntry {
            version: version.to_owned(),
            kind: kind.to_owned(),
            package: name.to_owned(),
        });
    }
    kernels.sort_by(|l, r| {
        (natural_key(&r.version), &r.package).cmp(&(natural_key(&l.version), &l.package))
    });
    kernels
}

fn re_deb_image() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // `unsigned-` opcional: os kernels mainline do Ubuntu se chamam
    // `linux-image-unsigned-7.2.6-070206-generic`. Exigir o número logo depois
    // de `linux-image-` deixava de fora justamente o kernel em uso.
    RE.get_or_init(|| Regex::new(r"^linux-image-(?:unsigned-)?(\d\S*)$").expect("regex"))
}

/// Debian/Ubuntu: linhas `pacote\tstatus` de `dpkg-query -W -f='${Package}\t${Status}\n'`.
pub fn parse_dpkg_kernels(text: &str) -> Vec<KernelEntry> {
    let mut kernels = Vec::new();
    for line in text.lines() {
        let Some((name, status)) = line.split_once('\t') else {
            continue;
        };
        // O 3º campo do status é `installed`, `not-installed`, `config-files`...
        // Filtrar por substring pegava `not-installed`, que CONTÉM "installed".
        if status.split_whitespace().nth(2) != Some("installed") {
            continue;
        }
        let name = name.trim();
        // Pacotes de símbolos de depuração não fornecem um kernel inicializável.
        // Incluí-los no inventário pode inflar a contagem usada pelas proteções de remoção.
        let package_name = name.split(':').next().unwrap_or(name);
        if package_name.ends_with("-dbgsym") || package_name.ends_with("-dbg") {
            continue;
        }
        let Some(m) = re_deb_image().captures(name) else {
            continue;
        }; // metapacotes não têm versão
        kernels.push(KernelEntry {
            version: m[1].to_owned(),
            kind: deb_kind(name).to_owned(),
            package: name.to_owned(),
        });
    }
    kernels.sort_by(|l, r| {
        (natural_key(&r.version), &r.package).cmp(&(natural_key(&l.version), &l.package))
    });
    kernels
}

// ------------------------------------------------------------ metapacotes (Debian/Ubuntu)

/// Metapacote que ACOMPANHA um kernel (`linux-image-amd64` no Debian, `linux-image-generic` no
/// Ubuntu): depende da versão mais nova, e é ele que traz os kernels novos nas atualizações.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub name: String,
    /// Pacotes de imagem versionados dos quais ele depende hoje.
    pub targets: Vec<String>,
}

/// Interpreta `dpkg-query -W -f='${Package}\t${Status}\t${Depends}\n'`.
pub fn parse_dpkg_metapackages(text: &str) -> Vec<Meta> {
    let mut metas = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(name), Some(status), Some(depends)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let name = name.trim();
        if status.split_whitespace().nth(2) != Some("installed")
            || !name.starts_with("linux-image-")
            || re_deb_image().is_match(name)
        {
            continue; // só os NÃO versionados
        }
        let targets: Vec<String> = depends
            .split([',', '|'])
            .map(|d| d.split('(').next().unwrap_or("").trim())
            .filter(|d| re_deb_image().is_match(d))
            .map(str::to_owned)
            .collect();
        if !targets.is_empty() {
            metas.push(Meta {
                name: name.to_owned(),
                targets,
            });
        }
    }
    metas
}

/// Se `entry` é o kernel que um metapacote acompanha, remover o pacote derruba o metapacote junto
/// (o apt remove o que depende dele) e o sistema deixa de receber kernels novos.
pub fn metapackage_blocker(entry: &KernelEntry, metas: &[Meta]) -> Option<String> {
    let owners: Vec<&str> = metas
        .iter()
        .filter(|m| m.targets.iter().any(|t| *t == entry.package))
        .map(|m| m.name.as_str())
        .collect();
    if owners.is_empty() {
        return None;
    }
    let names = owners.join(", ");
    Some(trf(
        "This is the kernel that the metapackage %s follows. Removing it would also remove that metapackage, and the system would stop receiving new kernels. To roll back on purpose, remove the metapackage yourself first (apt remove %s in a terminal).",
        &[&names, &names],
    ))
}

/// A regra de remoção COMPLETA: as quatro regras gerais e a dos metapacotes. A interface e o comando
/// destrutivo chamam esta.
pub fn check_kernel_removal_full(
    entry: &KernelEntry,
    running: &str,
    default: Option<&str>,
    installed: &[KernelEntry],
    metas: &[Meta],
) -> RemovalVerdict {
    let verdict = check_kernel_removal(entry, running, default, installed);
    if !verdict.allowed {
        return verdict;
    }
    match metapackage_blocker(entry, metas) {
        Some(reason) => RemovalVerdict::no(reason),
        None => verdict,
    }
}

// ------------------------------------------------------------ remoção: pacotes alvo

/// Confirma que a saída de `rpm -qa` é um inventário estruturado completo.
/// Uma linha truncada/malformada não pode ser descartada silenciosamente em uma
/// operação destrutiva, pois isso esconderia pacotes removidos como efeito colateral.
pub fn rpm_inventory_is_valid(rpm_list: &str) -> bool {
    let mut saw_package = false;
    for line in rpm_list.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 5 || fields.iter().any(|field| field.trim().is_empty()) {
            return false;
        }
        saw_package = true;
    }
    saw_package
}

/// Converte a saída estruturada de `rpm -qa` em NEVRA exato, incluindo epoch.
/// O chamador destrutivo deve validar o inventário com `rpm_inventory_is_valid`
/// antes de usar o resultado.
pub fn rpm_package_specs(rpm_list: &str) -> Vec<String> {
    let mut specs = Vec::new();
    for line in rpm_list.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 5 {
            continue;
        }
        let name = fields[0].trim();
        let epoch = fields[1].trim();
        let version = fields[2].trim();
        let release = fields[3].trim();
        let arch = fields[4].trim();
        if [name, epoch, version, release, arch]
            .iter()
            .any(|v| v.is_empty())
        {
            continue;
        }
        specs.push(format!("{name}-{epoch}:{version}-{release}.{arch}"));
    }
    specs.sort();
    specs.dedup();
    specs
}

/// Resultado da conferência do inventário RPM depois de uma remoção.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpmRemovalAudit {
    pub still_installed: Vec<String>,
    pub unexpected_removed: Vec<String>,
}

/// Compara inventários completos por NEVRA, separando alvos remanescentes de
/// pacotes fora do plano que desapareceram durante a transação.
pub fn audit_rpm_removal(
    before: &[String],
    after: &[String],
    targets: &[String],
) -> RpmRemovalAudit {
    let before_set: BTreeSet<&str> = before.iter().map(String::as_str).collect();
    let after_set: BTreeSet<&str> = after.iter().map(String::as_str).collect();
    let target_set: BTreeSet<&str> = targets.iter().map(String::as_str).collect();

    let still_installed = target_set
        .intersection(&after_set)
        .map(|spec| (*spec).to_owned())
        .collect();
    let unexpected_removed = before_set
        .difference(&after_set)
        .filter(|spec| !target_set.contains(**spec))
        .map(|spec| (*spec).to_owned())
        .collect();

    RpmRemovalAudit {
        still_installed,
        unexpected_removed,
    }
}

/// Fedora: escolhe somente os componentes bootáveis de uma mesma identidade
/// RPM. A entrada é `NAME\tEPOCHNUM\tVERSION\tRELEASE\tARCH`; nunca
/// procuramos uma versão como substring em NEVRA.
pub fn removal_candidates(rpm_list: &str, core_package: &str, version: &str) -> Vec<String> {
    let Some(family) = core_package
        .strip_prefix("kernel")
        .and_then(|suffix| suffix.strip_suffix("-core"))
    else {
        return Vec::new();
    };
    let family = format!("kernel{family}");
    let allowed_names = [
        format!("{family}-core"),
        format!("{family}-modules"),
        format!("{family}-modules-core"),
        format!("{family}-modules-extra"),
    ];

    let mut parsed = Vec::new();
    for line in rpm_list.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 5 {
            continue;
        }
        let name = fields[0].trim();
        let epoch = fields[1].trim();
        let rpm_version = fields[2].trim();
        let release = fields[3].trim();
        let arch = fields[4].trim();
        if [name, epoch, rpm_version, release, arch]
            .iter()
            .any(|v| v.is_empty())
        {
            continue;
        }
        let rendered_version = format!("{rpm_version}-{release}.{arch}");
        if rendered_version == version {
            parsed.push((name.to_owned(), epoch.to_owned(), rendered_version));
        }
    }

    // A identidade do core é a âncora. Sem exatamente um core correspondente,
    // não há plano confiável; não remova módulos por aproximação.
    let cores: Vec<&(String, String, String)> = parsed
        .iter()
        .filter(|(name, _, rendered)| name.as_str() == core_package && rendered.as_str() == version)
        .collect();
    if cores.len() != 1 {
        return Vec::new();
    }
    let target_epoch = cores[0].1.clone();

    let mut candidates: Vec<String> = parsed
        .into_iter()
        .filter(|(name, epoch, rendered)| {
            epoch == &target_epoch && rendered.as_str() == version && allowed_names.contains(name)
        })
        .map(|(name, epoch, rendered)| format!("{name}-{epoch}:{rendered}"))
        .collect();
    candidates.sort();
    candidates.dedup();
    candidates
}

/// Debian/Ubuntu: pacotes `linux-*` que pertencem a ESTA versão, e só a ela.
///
/// A escolha por `version in nome` levava o kernel vizinho junto: remover
/// `6.12.1-x64v3-xanmod1` apagava também o `...xanmod10`, e `7.0.0-38-generic`
/// pegava o `-generic-64k`. Os pacotes de um kernel terminam com `-<versão>`.
/// Leva também o pacote "comum" de headers, que depois travaria a limpeza de
/// órfãos — mas só quando nenhum outro sabor da mesma base ainda depende dele.
pub fn debian_packages_of(version: &str, names: &[String]) -> Vec<String> {
    let suffix = format!("-{version}");
    let mut dele: Vec<String> = names
        .iter()
        .filter(|n| n.starts_with("linux-") && n.ends_with(&suffix))
        .cloned()
        .collect();
    if !dele.is_empty() {
        if let Some((base, _)) = version.rsplit_once('-') {
            let comuns = [
                format!("linux-headers-{base}"),
                format!("linux-headers-{base}-common"),
            ];
            let prefix = format!("linux-headers-{base}-");
            let outros = names
                .iter()
                .any(|n| n.starts_with(&prefix) && !dele.contains(n) && !comuns.contains(n));
            if !outros {
                for c in comuns {
                    if names.contains(&c) && !dele.contains(&c) {
                        dele.push(c);
                    }
                }
            }
        }
    }
    dele
}

// ------------------------------------------------------------ pacotes disponíveis

/// Remove da lista os pacotes AUXILIARES (headers, tools, firmware, símbolos),
/// por TOKEN inteiro, sem duplicatas e ordenado.
pub fn filter_blocked(names: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for name in names {
        let lowered = name.to_lowercase();
        let blocked = lowered
            .split(['-', '_', '.'])
            .any(|token| BLOCKED_WORDS.contains(&token));
        if blocked {
            continue;
        }
        if seen.insert(name.clone()) {
            out.push(name.clone());
        }
    }
    out.sort();
    out
}

/// Fedora: saída do `dnf repoquery` — só linhas que parecem pacote de kernel
/// (isso também descarta mensagens de progresso do próprio dnf).
pub fn parse_available_fedora(output: &str) -> Vec<String> {
    let lines: Vec<String> = output
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("kernel") && !l.ends_with(".src"))
        .map(str::to_owned)
        .collect();
    filter_blocked(&lines)
}

/// Debian: saída de `apt-cache search --names-only ^linux-image-[0-9]`.
pub fn parse_available_debian(output: &str) -> Vec<String> {
    let names: Vec<String> = output
        .lines()
        .filter_map(|l| l.split_once(" - ").map(|(name, _)| name.trim().to_owned()))
        .collect();
    filter_blocked(&names)
}

// ------------------------------------------------------------ apresentação dos pacotes

/// Remove da lista de disponíveis o que já está instalado.
///
/// O `dnf repoquery --available` do dnf5 e o `apt-cache search` também podem
/// listar versões já instaladas. A comparação é pela versão porque o mesmo build
/// pode aparecer com nomes diferentes (`kernel`/`kernel-core` ou
/// `linux-image-...`/`linux-image-unsigned-...`).
pub fn hide_installed(
    backend: Backend,
    available: Vec<String>,
    installed: &[KernelEntry],
) -> Vec<String> {
    match backend {
        Backend::Fedora | Backend::Debian => {
            let versions: HashSet<&str> = installed
                .iter()
                .map(|k| {
                    if backend == Backend::Fedora {
                        rpm_version_without_arch(&k.version)
                    } else {
                        k.version.as_str()
                    }
                })
                .collect();
            available
                .into_iter()
                .filter(|package| {
                    !versions.contains(describe_package(backend, package).version.as_str())
                })
                .collect()
        }
        Backend::Atomic | Backend::Unknown => available,
    }
}

/// Versão do RPM sem o sufixo de arquitetura: `7.3.6-300.fc45.x86_64` → `7.3.6-300.fc45`.
fn rpm_version_without_arch(version: &str) -> &str {
    match version.rsplit_once('.') {
        Some((rest, arch)) if RPM_ARCHES.contains(&arch) => rest,
        _ => version,
    }
}

/// Um pacote disponível, separado em partes legíveis para a lista da aba Instalar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    /// Nome do pacote (`kernel`, `kernel-cachyos` ou `linux-image`).
    pub name: String,
    /// Versão (com release), sem nome nem arquitetura: `7.3.4-400.vanilla.fc45`.
    pub version: String,
    pub arch: String,
    /// Rótulo em inglês (msgid), como em `KernelEntry::kind`.
    pub kind: String,
}

const RPM_ARCHES: [&str; 8] = [
    "x86_64", "aarch64", "noarch", "i686", "ppc64le", "s390x", "armv7hl", "riscv64",
];

/// Tipo do kernel pelo nome do pacote do Debian/Ubuntu. Os kernels modificados (XanMod, Liquorix,
/// CachyOS) se reconhecem pelo sabor no nome; antes todos apareciam como "Kernel".
pub fn deb_kind(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.contains("xanmod") {
        "XanMod"
    } else if lower.contains("liquorix") {
        "Liquorix"
    } else if lower.contains("cachyos") {
        "CachyOS"
    } else if lower.contains("-rt-") {
        "Realtime"
    } else if lower.contains("cloud") {
        "Cloud"
    } else if lower.contains("+deb") {
        // `6.12.57+deb13-amd64`: o kernel do próprio Debian (os sabores rt e cloud já saíram acima).
        "Debian"
    } else if lower.contains("lowlatency") {
        "Low Latency"
    } else if lower.contains("generic") {
        "Generic"
    } else {
        "Kernel"
    }
}

/// Separa um pacote como o gerenciador o informa. Fedora: `nome-versão-release.arch`; Debian:
/// `linux-image-<versão>`. Nunca falha: o que não der para separar volta inteiro.
pub fn describe_package(backend: Backend, package: &str) -> PackageInfo {
    match backend {
        Backend::Fedora => {
            let (rest, arch) = match package.rsplit_once('.') {
                Some((rest, arch)) if RPM_ARCHES.contains(&arch) => (rest, arch),
                _ => (package, ""),
            };
            let mut parts = rest.rsplitn(3, '-');
            let (release, version, name) = (parts.next(), parts.next(), parts.next());
            let (name, version) = match (name, version, release) {
                (Some(n), Some(v), Some(r)) => (n.to_owned(), format!("{v}-{r}")),
                _ => (rest.to_owned(), String::new()),
            };
            let kind = if package.contains("cachyos") {
                "CachyOS"
            } else if package.contains(".vanilla.") || name.contains("vanilla") {
                "Vanilla"
            } else if name.contains("longterm") || name.contains("-lt") {
                "LongTerm"
            } else {
                "Fedora"
            };
            PackageInfo {
                name,
                version,
                arch: arch.to_owned(),
                kind: kind.to_owned(),
            }
        }
        Backend::Debian => {
            let version = package
                .strip_prefix("linux-image-unsigned-")
                .or_else(|| package.strip_prefix("linux-image-"))
                .unwrap_or("");
            let name = package
                .strip_suffix(version)
                .map(|n| n.trim_end_matches('-'))
                .filter(|_| !version.is_empty())
                .unwrap_or(package);
            PackageInfo {
                name: name.to_owned(),
                version: version.to_owned(),
                arch: String::new(),
                kind: deb_kind(package).to_owned(),
            }
        }
        Backend::Atomic | Backend::Unknown => PackageInfo {
            name: package.to_owned(),
            version: String::new(),
            arch: String::new(),
            kind: "Kernel".to_owned(),
        },
    }
}

/// Mais novo primeiro (comparando a versão como número, não como texto: `7.3.10` vem antes de
/// `7.3.9`).
pub fn sort_packages(backend: Backend, packages: &mut [String]) {
    packages.sort_by(|a, b| {
        let (ia, ib) = (describe_package(backend, a), describe_package(backend, b));
        (natural_key(&ib.version), &ia.name).cmp(&(natural_key(&ia.version), &ib.name))
    });
}
