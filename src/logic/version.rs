//! Comparação e ordenação de versões de kernels.

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VersionPart {
    Number(u64),
    Text(String),
}

/// Quebra em trechos de dígitos e trechos de letras; o resto são separadores.
fn tokens(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_is_digit = false;
    for ch in value.chars() {
        let class = if ch.is_ascii_digit() {
            Some(true)
        } else if ch.is_ascii_alphabetic() {
            Some(false)
        } else {
            None
        };
        match class {
            Some(is_digit) => {
                if !current.is_empty() && is_digit != current_is_digit {
                    out.push(std::mem::take(&mut current));
                }
                current_is_digit = is_digit;
                current.push(ch.to_ascii_lowercase());
            }
            None => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Chave de ordenação "natural" (Fedora e Debian): cada trecho numérico
/// compara como número. Ordenar como TEXTO punha `6.12.10` antes de `6.12.9`
/// e `-100` antes de `-45`: o kernel mais novo saía listado como o mais velho.
pub fn natural_key(version: &str) -> Vec<VersionPart> {
    tokens(version)
        .into_iter()
        .map(|part| {
            if part.chars().all(|c| c.is_ascii_digit()) {
                VersionPart::Number(part.parse().unwrap_or(u64::MAX))
            } else {
                VersionPart::Text(part)
            }
        })
        .collect()
}

/// Compara a versão de uma entrada com o `uname -r` (ou com o padrão do
/// bootloader), por componentes. A tolerância a sufixos de arquitetura/release
/// evita tratar a mesma versão como diferente, sem confundir `-1` com `-10`.
pub fn kernel_matches_running(entry_version: &str, running: &str) -> bool {
    if entry_version == running {
        return true;
    }
    let a = tokens(entry_version);
    let b = tokens(running);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a.len() == b.len() {
        return a == b;
    }
    let (menor, maior) = if a.len() < b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if maior[..menor.len()] != menor[..] {
        return false;
    }
    // "-1" é prefixo de texto de "-10", mas são kernels diferentes.
    let cauda = &menor[menor.len() - 1];
    if cauda.chars().all(|c| c.is_ascii_digit()) && maior[menor.len()].starts_with(cauda.as_str()) {
        return false;
    }
    true
}
