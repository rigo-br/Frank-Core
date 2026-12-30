//! Requisito de CPU dos kernels compilados para x86-64-v3 (XanMod x64v3, CachyOS).

/// Flags do `/proc/cpuinfo` exigidas pelo nível x86-64-v3 (inclui as do v2).
/// `abm` é o LZCNT, `pni` o SSE3 e `lahf_lm` o LAHF/SAHF em 64 bits.
const V3_FLAGS: &[&str] = &[
    "cx16", "lahf_lm", "popcnt", "pni", "ssse3", "sse4_1", "sse4_2", "avx", "avx2", "bmi1", "bmi2",
    "f16c", "fma", "abm", "movbe", "xsave",
];

/// `false` quando falta alguma flag ou não há linha `flags` (na dúvida, bloqueia).
pub fn supports_x86_64_v3(cpuinfo: &str) -> bool {
    let flags = cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "flags").then_some(value)
    });
    let Some(flags) = flags else { return false };
    let flags: Vec<&str> = flags.split_whitespace().collect();
    V3_FLAGS.iter().all(|needed| flags.contains(needed))
}

/// Pacotes que só iniciam em x86-64-v3 ou superior. As variantes LTS e server
/// do CachyOS são compiladas para v2 e ficam liberadas.
pub fn package_requires_x86_64_v3(package: &str) -> bool {
    if package.contains("x64v3") || package.contains("x64v4") {
        return true;
    }
    package.starts_with("kernel-cachyos")
        && !package.starts_with("kernel-cachyos-lts")
        && !package.starts_with("kernel-cachyos-server")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpuinfo(flags: &[&str]) -> String {
        format!("processor\t: 0\nflags\t\t: fpu {}\n", flags.join(" "))
    }

    #[test]
    fn cpu_v3_e_aceita() {
        assert!(supports_x86_64_v3(&cpuinfo(V3_FLAGS)));
    }

    #[test]
    fn cpu_sem_avx2_ou_sem_informacao_e_recusada() {
        let old: Vec<&str> = V3_FLAGS.iter().copied().filter(|f| *f != "avx2").collect();
        assert!(!supports_x86_64_v3(&cpuinfo(&old)));
        assert!(!supports_x86_64_v3(""));
    }

    #[test]
    fn so_os_pacotes_v3_sao_bloqueados() {
        assert!(package_requires_x86_64_v3("linux-xanmod-x64v3"));
        assert!(package_requires_x86_64_v3("kernel-cachyos"));
        assert!(package_requires_x86_64_v3("kernel-cachyos-lto"));
        assert!(!package_requires_x86_64_v3("kernel-cachyos-lts"));
        assert!(!package_requires_x86_64_v3("linux-xanmod-lts-x64v2"));
        assert!(!package_requires_x86_64_v3("kernel"));
    }
}
