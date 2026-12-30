//! Detecção da distribuição (família de pacotes) a partir do `os-release`.
//! Porte de `Distro` / `read_os_release` da base original do ecossistema.

use std::fs;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Distro {
    pub id: String,
    pub like: Vec<String>,
    pub pretty: String,
    /// Sistema imutável (rpm-ostree): dnf/grubby não mexem no sistema.
    pub atomic: bool,
    /// Codinome da base APT (para XanMod/Liquorix): prefere `UBUNTU_CODENAME` e
    /// `DEBIAN_CODENAME` antes de `VERSION_CODENAME`, porque derivadas como Linux Mint
    /// e LMDE usam codinomes próprios em `VERSION_CODENAME` (ex.: `xia` / `faye`) que
    /// não existem nos repositórios externos.
    pub codename: String,
    /// Versão numérica declarada pelo os-release; testing também pode ter número.
    pub version_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Fedora,
    Debian,
    Atomic,
    Unknown,
}

/// IDs explicitamente suportados → backend de pacotes. Não usa ID_LIKE nem
/// presença de binários como atalho para declarar uma distro derivada compatível.
fn family_of(id: &str) -> Option<&'static str> {
    Some(match id.trim().to_ascii_lowercase().as_str() {
        "fedora" => "fedora",
        "debian" | "ubuntu" | "linuxmint" => "debian",
        _ => return None,
    })
}

/// Lê o conteúdo de um os-release. Aspas só saem quando formam o par
/// delimitador, `#` dentro de aspas é preservado, escapes `\"`/`\'`/`\\` dentro
/// de aspas duplas são desfeitos e comentário inline fora de aspas é descartado
/// (`ID=fedora # x`).
pub fn parse_os_release(raw: &str) -> std::collections::HashMap<String, String> {
    let mut data = std::collections::HashMap::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let value = parse_os_release_value(raw_value.trim());
        data.insert(key.trim().to_owned(), value);
    }
    data
}

fn parse_os_release_value(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some('"') => {
            let mut out = String::new();
            let mut escaped = false;
            for ch in chars {
                if escaped {
                    match ch {
                        '"' | '\'' | '\\' | '$' | '`' => out.push(ch),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    }
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    return out;
                } else {
                    out.push(ch);
                }
            }
            // Aspas não fechadas: preserva o texto original.
            raw.to_owned()
        }
        Some('\'') => {
            let mut out = String::new();
            for ch in chars {
                if ch == '\'' {
                    return out;
                }
                out.push(ch);
            }
            raw.to_owned()
        }
        _ => raw.split('#').next().unwrap_or("").trim().to_owned(),
    }
}

impl Distro {
    pub fn from_os_release(raw: &str, atomic: bool) -> Self {
        let info = parse_os_release(raw);
        let get = |k: &str| info.get(k).map(|v| v.trim().to_owned()).unwrap_or_default();
        let pretty = [get("PRETTY_NAME"), get("NAME")]
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "Linux".into());
        let id = if get("ID").is_empty() {
            "linux".to_owned()
        } else {
            get("ID")
        };
        let codename = [
            get("UBUNTU_CODENAME"),
            get("DEBIAN_CODENAME"),
            get("VERSION_CODENAME"),
        ]
        .into_iter()
        .find(|v| !v.is_empty())
        .unwrap_or_default();
        Self {
            id,
            like: get("ID_LIKE")
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            pretty,
            atomic,
            codename,
            version_id: get("VERSION_ID"),
        }
    }

    /// Identifica apenas releases estáveis do Debian explicitamente suportadas.
    ///
    /// `VERSION_ID` sozinho não distingue stable de testing: o Debian Forky 14
    /// já declara uma versão numérica enquanto continua em testing. A allowlist
    /// por codinome falha fechado; quando uma nova versão virar stable, seu par
    /// (codinome, versão) deve ser adicionado aqui.
    pub fn is_debian_stable(&self) -> bool {
        const SUPPORTED_STABLE_RELEASES: [(&str, u32); 1] = [("trixie", 13)];

        if !self.id.eq_ignore_ascii_case("debian") {
            return false;
        }
        let Some(major) = self
            .version_id
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
        else {
            return false;
        };
        SUPPORTED_STABLE_RELEASES.iter().any(|(codename, version)| {
            self.codename.eq_ignore_ascii_case(codename) && major == *version
        })
    }

    pub fn detect() -> Self {
        // `FRANK_CORE_OS_RELEASE`: gancho de teste para simular outra distro.
        let path =
            std::env::var("FRANK_CORE_OS_RELEASE").unwrap_or_else(|_| "/etc/os-release".to_owned());
        let raw = fs::read(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        Self::from_os_release(&raw, std::path::Path::new("/run/ostree-booted").exists())
    }

    /// Família suportada pelo Frank Core. A identificação é deliberadamente
    /// restrita a Fedora, Debian, Ubuntu e Linux Mint.
    pub fn family(&self) -> &'static str {
        family_of(&self.id).unwrap_or("unknown")
    }

    pub fn backend(&self) -> Backend {
        if self.atomic {
            return Backend::Atomic;
        }
        match self.family() {
            "fedora" => Backend::Fedora,
            "debian" => Backend::Debian,
            _ => Backend::Unknown,
        }
    }
}

pub fn binary_in_path(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(raw: &str) -> Distro {
        Distro::from_os_release(raw, false)
    }
    #[test]
    fn fedora_ubuntu_e_fora_do_escopo() {
        assert_eq!(
            d("ID=fedora\nPRETTY_NAME=\"Fedora Linux 45\"").backend(),
            Backend::Fedora
        );
        assert_eq!(
            d("ID=ubuntu\nID_LIKE=debian\nVERSION_CODENAME=noble").backend(),
            Backend::Debian
        );
        assert_eq!(d("ID=cachyos\nID_LIKE=arch").backend(), Backend::Unknown);
        assert_eq!(d("ID=steamos").backend(), Backend::Unknown);
    }

    #[test]
    fn linux_mint_pelo_id() {
        assert_eq!(
            d("ID=linuxmint\nID_LIKE=\"ubuntu debian\"").backend(),
            Backend::Debian
        );
        assert_eq!(
            d("ID=nobara\nID_LIKE=\"rhel centos fedora\"").backend(),
            Backend::Unknown
        );
    }

    #[test]
    fn maiusculas_e_comentario_inline() {
        assert_eq!(d("ID=\"Fedora\"").backend(), Backend::Fedora);
        assert_eq!(d("ID=fedora # x").backend(), Backend::Fedora);
    }

    #[test]
    fn debian_estavel_numerado_so_com_backports() {
        assert!(d("ID=debian\nVERSION_ID=13\nVERSION_CODENAME=trixie").is_debian_stable());
        assert!(!d("ID=debian\nVERSION_ID=12\nVERSION_CODENAME=bookworm").is_debian_stable());
        assert!(
            !d("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=forky").is_debian_stable(),
            "Forky 14 continua em testing e não pode habilitar backports de stable"
        );
        assert!(!d("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=sid").is_debian_stable());
        assert!(!d("ID=debian\nVERSION_ID=14\nVERSION_CODENAME=trixie").is_debian_stable());
        assert!(
            !d("ID=debian\nVERSION_CODENAME=forky").is_debian_stable(),
            "codinome testing não habilita backports"
        );
        assert!(
            !d("ID=debian\nVERSION_CODENAME=sid").is_debian_stable(),
            "sid não é uma versão estável"
        );
        assert!(!d("ID=ubuntu\nVERSION_ID=24.04\nVERSION_CODENAME=noble").is_debian_stable());
        assert!(
            !d("ID=kali\nID_LIKE=debian\nVERSION_ID=2026.1\nVERSION_CODENAME=trixie")
                .is_debian_stable()
        );
    }

    #[test]
    fn imutavel_ganha_de_tudo() {
        assert_eq!(
            Distro::from_os_release("ID=fedora", true).backend(),
            Backend::Atomic
        );
    }

    #[test]
    fn distro_fora_do_escopo_permanece_unknown() {
        assert_eq!(d("ID=algo").backend(), Backend::Unknown);
        assert_eq!(d("ID=opensuse-tumbleweed").backend(), Backend::Unknown);
    }

    #[test]
    fn codinome_e_nome() {
        let x = d("ID=ubuntu\nUBUNTU_CODENAME=noble\nNAME=Ubuntu");
        assert_eq!(x.codename, "noble");
        assert_eq!(x.pretty, "Ubuntu");
        assert_eq!(d("").pretty, "Linux");
        // Linux Mint (base Ubuntu) e LMDE (base Debian) têm codinome próprio em VERSION_CODENAME.
        assert_eq!(
            d("ID=linuxmint\nVERSION_CODENAME=xia\nUBUNTU_CODENAME=noble").codename,
            "noble"
        );
        assert_eq!(
            d("ID=linuxmint\nVERSION_CODENAME=faye\nDEBIAN_CODENAME=bookworm").codename,
            "bookworm"
        );
        assert_eq!(
            d("ID=debian\nVERSION_ID=13\nVERSION_CODENAME=trixie").codename,
            "trixie"
        );
    }

    #[test]
    fn aspas_literais_nao_somem() {
        let m = parse_os_release("PRETTY_NAME=\"Rocky'\"");
        assert_eq!(m["PRETTY_NAME"], "Rocky'");
    }

    #[test]
    fn hash_e_escapes_dentro_de_aspas_sao_preservados() {
        let raw = "PRETTY_NAME=\"Fedora #45\" # inline\nNAME=\"Bob's \\\"OS\\\"\"\nSINGLE='A #B'\n";
        let m = parse_os_release(raw);
        assert_eq!(m["PRETTY_NAME"], "Fedora #45");
        assert_eq!(m["NAME"], "Bob's \"OS\"");
        assert_eq!(m["SINGLE"], "A #B");
    }

    #[test]
    fn somente_distros_do_escopo_sao_reconhecidas() {
        for (id, expected) in [
            ("fedora", Backend::Fedora),
            ("debian", Backend::Debian),
            ("ubuntu", Backend::Debian),
            ("linuxmint", Backend::Debian),
            ("pop", Backend::Unknown),
            ("arch", Backend::Unknown),
            ("opensuse-tumbleweed", Backend::Unknown),
        ] {
            assert_eq!(d(&format!("ID={id}")).backend(), expected, "{id}");
        }
    }
}
