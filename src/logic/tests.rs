//! Testes de regressão da lógica de kernels.

use super::capabilities::backend_capabilities;
use super::*;
use crate::distro::Backend;
fn entry(version: &str) -> KernelEntry {
    KernelEntry {
        version: version.into(),
        kind: "Fedora".into(),
        package: "kernel-core".into(),
    }
}

fn many(versions: &[&str]) -> Vec<KernelEntry> {
    versions.iter().map(|v| entry(v)).collect()
}

fn strs(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---- ordem dos kernels instalados

fn rpm_order(lines: &[&str]) -> Vec<String> {
    parse_rpm_kernels(&lines.join("\n"))
        .into_iter()
        .map(|k| k.version)
        .collect()
}

fn deb_order(versions: &[&str]) -> Vec<String> {
    let text: Vec<String> = versions
        .iter()
        .map(|v| format!("linux-image-{v}\tinstall ok installed"))
        .collect();
    parse_dpkg_kernels(&text.join("\n"))
        .into_iter()
        .map(|k| k.version)
        .collect()
}

#[test]
fn fedora_patch_de_dois_digitos_vem_antes_do_de_um() {
    let o = rpm_order(&[
        "kernel-core\t6.12.8-200.fc41.x86_64",
        "kernel-core\t6.12.10-300.fc41.x86_64",
        "kernel-core\t6.12.9-300.fc41.x86_64",
    ]);
    assert_eq!(
        o,
        [
            "6.12.10-300.fc41.x86_64",
            "6.12.9-300.fc41.x86_64",
            "6.12.8-200.fc41.x86_64"
        ]
    );
}

#[test]
fn fedora_minor_e_build() {
    assert_eq!(
        rpm_order(&[
            "kernel-core\t6.9.12-200.fc40.x86_64",
            "kernel-core\t6.10.3-200.fc40.x86_64"
        ])[0],
        "6.10.3-200.fc40.x86_64"
    );
    assert_eq!(
        rpm_order(&[
            "kernel-core\t6.12.9-99.fc41.x86_64",
            "kernel-core\t6.12.9-300.fc41.x86_64"
        ])[0],
        "6.12.9-300.fc41.x86_64"
    );
}

#[test]
fn fedora_cachyos_na_frente_de_um_6_x() {
    let kernels = parse_rpm_kernels(
        "kernel-core\t6.18.9-200.fc45.x86_64\nkernel-cachyos-core\t7.3.1-1.cachyos1.fc45.x86_64\n",
    );
    let kinds: Vec<&str> = kernels.iter().map(|k| k.kind.as_str()).collect();
    assert_eq!(kinds, ["CachyOS", "Fedora"]);
}

#[test]
fn debian_abi_compara_como_numero() {
    assert_eq!(
        deb_order(&["6.8.0-9-generic", "6.8.0-100-generic", "6.8.0-45-generic"]),
        ["6.8.0-100-generic", "6.8.0-45-generic", "6.8.0-9-generic"]
    );
    assert_eq!(
        deb_order(&["6.8.0-45-generic", "7.2.6-070206-generic"])[0],
        "7.2.6-070206-generic"
    );
}

#[test]
fn ordem_nao_depende_da_ordem_de_entrada() {
    let a = [
        "kernel-core\t6.12.8-200.fc41.x86_64",
        "kernel-core\t6.12.10-300.fc41.x86_64",
        "kernel-core\t6.12.9-300.fc41.x86_64",
    ];
    let mut b = a;
    b.reverse();
    assert_eq!(rpm_order(&a), rpm_order(&b));
}

#[test]
fn chave_natural_nao_estoura_com_texto_estranho() {
    for v in [
        "",
        "---",
        "ç.ã",
        "6..",
        "x86_64",
        "\0",
        "99999999999999999999999",
    ] {
        let _ = natural_key(v);
    }
}

#[test]
fn rpm_ignora_modulos_duplicatas_e_linhas_sem_tab() {
    let k = parse_rpm_kernels(
        "kernel-core\t6.12.9-1.fc41.x86_64\nkernel-core\t6.12.9-1.fc41.x86_64\nkernel-modules-core\t6.12.9-1.fc41.x86_64\nkernel-devel\t6.12.9-1.fc41.x86_64\nlinha sem tab\n",
    );
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].package, "kernel-core");
}

#[test]
fn rpm_kernel_vanilla_do_fedora_project_e_reconhecido_pela_versao() {
    let k = parse_rpm_kernels(
        "kernel-core\t6.12.9-300.fc41.x86_64\nkernel-core\t7.1.0-0.rc3.260516.6916d570.326.vanilla.fc44.x86_64\nkernel-core\t6.18.9-1.cachyos1.fc44.x86_64\n",
    );
    let kind = |v: &str| {
        k.iter()
            .find(|e| e.version.contains(v))
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(kind("vanilla"), "Vanilla");
    assert_eq!(kind("6.12.9"), "Fedora");
    assert_eq!(kind("cachyos"), "CachyOS");
}

#[test]
fn rpm_tipos() {
    let k = parse_rpm_kernels("kernel-longterm-core\t6.6.1-1.x86_64\nkernel-vanilla-core\t7.0.0-1.x86_64\nkernel-rt-core\t6.1.1-1.x86_64\n");
    let find = |p: &str| k.iter().find(|k| k.package == p).unwrap().kind.clone();
    assert_eq!(find("kernel-longterm-core"), "LongTerm");
    assert_eq!(find("kernel-vanilla-core"), "Vanilla");
    assert_eq!(find("kernel-rt-core"), "Additional kernel");
}

// ---- dpkg

#[test]
fn dpkg_so_aceita_status_installed_e_nao_not_installed() {
    let k = parse_dpkg_kernels(
        "linux-image-6.8.0-31-generic\tinstall ok installed\n\
         linux-image-6.8.0-30-generic\tunknown ok not-installed\n\
         linux-image-6.8.0-29-generic\tdeinstall ok config-files\n\
         linux-image-6.8.0-31-generic-dbgsym\tinstall ok installed\n\
         linux-image-6.8.0-31-generic-dbg\tinstall ok installed\n",
    );
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].version, "6.8.0-31-generic");
}

#[test]
fn dpkg_ignora_dbg_com_e_sem_arquitetura_explicita() {
    let k = parse_dpkg_kernels(
        "linux-image-6.12.0-1-amd64\tinstall ok installed\n\
         linux-image-6.12.0-1-amd64-dbg\tinstall ok installed\n\
         linux-image-6.12.0-1-amd64-dbg:amd64\tinstall ok installed\n",
    );
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].package, "linux-image-6.12.0-1-amd64");
}

#[test]
fn dpkg_ignora_metapacotes_e_aceita_mainline_unsigned() {
    let k = parse_dpkg_kernels(
        "linux-image-generic\tinstall ok installed\n\
         linux-image-unsigned-generic\tinstall ok installed\n\
         linux-image-unsigned-7.2.6-070206-generic\tinstall ok installed\n",
    );
    assert_eq!(k.len(), 1);
    assert_eq!(k[0].version, "7.2.6-070206-generic");
    assert_eq!(k[0].package, "linux-image-unsigned-7.2.6-070206-generic");
}

#[test]
fn dpkg_reconhece_os_kernels_modificados_pelo_nome() {
    let k = parse_dpkg_kernels(
        "linux-image-6.12.1-x64v3-xanmod1\tinstall ok installed\nlinux-image-6.17.5-1-liquorix-amd64\tinstall ok installed\n",
    );
    let kind = |p: &str| {
        k.iter()
            .find(|e| e.package.contains(p))
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(kind("xanmod"), "XanMod");
    assert_eq!(kind("liquorix"), "Liquorix");
}

#[test]
fn dpkg_kernel_do_proprio_debian_e_rt() {
    let k = parse_dpkg_kernels(
        "linux-image-6.12.57+deb13-amd64\tinstall ok installed\nlinux-image-6.12.57+deb13-rt-amd64\tinstall ok installed\nlinux-image-6.12.57+deb13-cloud-amd64\tinstall ok installed\n",
    );
    let kind = |p: &str| {
        k.iter()
            .find(|e| e.package.ends_with(p))
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(kind("deb13-amd64"), "Debian");
    assert_eq!(kind("rt-amd64"), "Realtime");
    assert_eq!(kind("cloud-amd64"), "Cloud");
}

#[test]
fn dpkg_tipos() {
    let k = parse_dpkg_kernels(
        "linux-image-6.8.0-31-generic\tinstall ok installed\nlinux-image-6.8.0-31-lowlatency\tinstall ok installed\n\
         linux-image-6.8.0-31-azure\tinstall ok installed\nlinux-image-6.8.0-31-cloud-amd64\tinstall ok installed\n",
    );
    let kind = |v: &str| {
        k.iter()
            .find(|e| e.package.ends_with(v))
            .unwrap()
            .kind
            .clone()
    };
    assert_eq!(kind("generic"), "Generic");
    assert_eq!(kind("lowlatency"), "Low Latency");
    assert_eq!(kind("azure"), "Kernel");
    assert_eq!(kind("cloud-amd64"), "Cloud");
}

#[test]
fn debian_pacotes_da_versao_so_dela() {
    let names = strs(&[
        "linux-image-7.0.0-38-generic",
        "linux-modules-7.0.0-38-generic",
        "linux-headers-7.0.0-38-generic",
        "linux-headers-7.0.0-38",
        "linux-image-7.0.0-38-generic-64k",
        "linux-image-7.0.0-34-generic",
    ]);
    let got = debian_packages_of("7.0.0-38-generic", &names);
    assert!(got.contains(&"linux-image-7.0.0-38-generic".to_string()));
    assert!(
        got.contains(&"linux-headers-7.0.0-38".to_string()),
        "leva o headers comum"
    );
    assert!(
        !got.contains(&"linux-image-7.0.0-38-generic-64k".to_string()),
        "não leva o vizinho"
    );
    assert!(!got.contains(&"linux-image-7.0.0-34-generic".to_string()));
}

#[test]
fn debian_prefixo_de_outra_versao_nao_leva_o_vizinho() {
    let names = strs(&[
        "linux-image-6.12.1-x64v3-xanmod1",
        "linux-image-6.12.1-x64v3-xanmod10",
    ]);
    assert_eq!(
        debian_packages_of("6.12.1-x64v3-xanmod1", &names),
        ["linux-image-6.12.1-x64v3-xanmod1"]
    );
}

#[test]
fn debian_headers_comum_fica_se_outro_sabor_depende() {
    let names = strs(&[
        "linux-image-7.0.0-38-generic",
        "linux-image-7.0.0-38-lowlatency",
        "linux-headers-7.0.0-38",
        "linux-headers-7.0.0-38-lowlatency",
    ]);
    let got = debian_packages_of("7.0.0-38-generic", &names);
    assert!(!got.contains(&"linux-headers-7.0.0-38".to_string()));
}

#[test]
fn debian_sem_pacote_da_versao_devolve_vazio() {
    assert!(debian_packages_of("1.2.3-4-x", &strs(&["bash", "linux-image-9.9.9-1-y"])).is_empty());
}

#[test]
fn debian_busca() {
    let out = "linux-image-6.8.0-31-generic - Signed kernel image generic\nlinux-image-6.8.0-31-generic-dbgsym - x\nlinux-image-unsigned-6.8.0-31-generic - y\n";
    let got = parse_available_debian(out);
    assert!(got.contains(&"linux-image-6.8.0-31-generic".to_string()));
    assert!(!got.iter().any(|n| n.contains("dbgsym")));
}

fn kernel(package: &str, version: &str) -> KernelEntry {
    KernelEntry {
        package: package.to_owned(),
        version: version.to_owned(),
        kind: "Kernel".to_owned(),
    }
}

#[test]
fn instalar_esconde_kernel_ja_instalado_no_fedora() {
    // O dnf5 lista até a versão instalada como "available"; `kernel` e `kernel-core`
    // são o mesmo build e os dois têm que sair.
    let installed = [kernel("kernel-core", "7.3.6-300.fc45.x86_64")];
    let available = vec![
        "kernel-7.3.6-300.fc45.x86_64".to_string(),
        "kernel-core-7.3.6-300.fc45.x86_64".to_string(),
        "kernel-core-7.2.11-300.fc45.x86_64".to_string(),
    ];
    assert_eq!(
        hide_installed(Backend::Fedora, available, &installed),
        ["kernel-core-7.2.11-300.fc45.x86_64"]
    );
}

#[test]
fn instalar_esconde_kernel_ja_instalado_no_debian() {
    let installed = [kernel("linux-image-6.8.0-31-generic", "6.8.0-31-generic")];
    let available = vec![
        "linux-image-6.8.0-31-generic".to_string(),
        "linux-image-unsigned-6.8.0-31-generic".to_string(),
        "linux-image-6.8.0-32-generic".to_string(),
    ];
    assert_eq!(
        hide_installed(Backend::Debian, available, &installed),
        ["linux-image-6.8.0-32-generic"]
    );
}

// ---- kernel em execução

#[test]
fn running_igual_e_diferente() {
    assert!(kernel_matches_running(
        "6.12.9-300.fc41.x86_64",
        "6.12.9-300.fc41.x86_64"
    ));
    assert!(!kernel_matches_running(
        "6.12.9-300.fc41.x86_64",
        "6.12.10-300.fc41.x86_64"
    ));
    assert!(!kernel_matches_running("6.11.5-1", "6.11.5-10"));
    assert!(kernel_matches_running(
        "6.12.9-300.fc41",
        "6.12.9-300.fc41.x86_64"
    ));
    assert!(!kernel_matches_running("6.12.9-300.fc41.x86_64", ""));
}

// ---- regras de remoção

#[test]
fn nao_remove_o_kernel_em_execucao() {
    let all = many(&[
        "6.12.9-1.fc41.x86_64",
        "6.11.1-1.fc41.x86_64",
        "6.10.1-1.fc41.x86_64",
    ]);
    let v = check_kernel_removal(&all[0], "6.12.9-1.fc41.x86_64", None, &all);
    assert!(!v.allowed);
    assert!(v.reason.contains("running right now"));
}

#[test]
fn running_desconhecido_bloqueia_tudo() {
    let all = many(&[
        "6.12.9-1.fc41.x86_64",
        "6.11.1-1.fc41.x86_64",
        "6.10.1-1.fc41.x86_64",
    ]);
    for e in &all {
        assert!(!check_kernel_removal(e, "", None, &all).allowed);
    }
}

#[test]
fn nao_remove_o_padrao_do_bootloader() {
    let all = many(&[
        "6.12.9-1.fc41.x86_64",
        "6.11.1-1.fc41.x86_64",
        "6.10.1-1.fc41.x86_64",
    ]);
    let v = check_kernel_removal(
        &all[1],
        "6.12.9-1.fc41.x86_64",
        Some("6.11.1-1.fc41.x86_64"),
        &all,
    );
    assert!(!v.allowed);
    assert!(v.reason.contains("bootloader"));
    assert!(check_kernel_removal(&all[1], "6.12.9-1.fc41.x86_64", None, &all).allowed);
}

#[test]
fn precisa_sobrar_ao_menos_dois() {
    let two = many(&["6.12.9-1.fc41.x86_64", "6.11.1-1.fc41.x86_64"]);
    assert!(!check_kernel_removal(&two[1], "6.12.9-1.fc41.x86_64", None, &two).allowed);
    let three = many(&[
        "6.12.9-1.fc41.x86_64",
        "6.11.1-1.fc41.x86_64",
        "6.10.1-1.fc41.x86_64",
    ]);
    assert!(check_kernel_removal(&three[2], "6.12.9-1.fc41.x86_64", None, &three).allowed);
}

#[test]
fn entrada_fora_da_varredura_conta_como_sobrevivente() {
    let installed = many(&["6.12.9-1.fc41.x86_64", "6.11.1-1.fc41.x86_64"]);
    assert!(
        check_kernel_removal(
            &entry("6.9.1-1.fc41.x86_64"),
            "6.12.9-1.fc41.x86_64",
            None,
            &installed
        )
        .allowed
    );
}

// ---- conferência pós-remoção

#[test]
fn remocao_confirmada_quando_o_kernel_saiu() {
    let r = confirm_removal(
        &entry("6.10.1-1.fc41.x86_64"),
        &strs(&["kernel-core-6.10.1-1.fc41.x86_64"]),
        Ok(many(&["6.12.9-1.fc41.x86_64"])),
        CommandResult::new(0, "feito"),
    );
    assert!(r.success());
}

#[test]
fn sucesso_falso_do_dnf_e_pego_pela_versao() {
    let r = confirm_removal(
        &entry("6.10.1-1.fc41.x86_64"),
        &[],
        Ok(many(&["6.12.9-1.fc41.x86_64", "6.10.1-1.fc41.x86_64"])),
        CommandResult::new(0, "No packages marked for removal."),
    );
    assert!(!r.success());
    assert!(r.output.contains("is still installed"));
}

#[test]
fn debian_sucesso_falso_e_pego_pelo_nome_do_pacote() {
    let alvo = KernelEntry {
        version: "6.8.0-31-generic".into(),
        kind: "Generic".into(),
        package: "linux-image-6.8.0-31-generic".into(),
    };
    let r = confirm_removal(
        &alvo,
        &strs(&["linux-image-6.8.0-31-generic"]),
        Ok(vec![alvo.clone()]),
        CommandResult::new(0, ""),
    );
    assert!(!r.success());
    assert!(r
        .output
        .contains("still installed: linux-image-6.8.0-31-generic"));
}

#[test]
fn debian_variantes_da_mesma_versao_nao_dao_falso_positivo() {
    let alvo = KernelEntry {
        version: "6.1.0-13".into(),
        kind: "Generic".into(),
        package: "linux-image-6.1.0-13-generic".into(),
    };
    let outra = KernelEntry {
        version: "6.1.0-13".into(),
        kind: "Low Latency".into(),
        package: "linux-image-6.1.0-13-lowlatency".into(),
    };
    let r = confirm_removal(
        &alvo,
        &strs(&["linux-image-6.1.0-13-generic"]),
        Ok(vec![outra]),
        CommandResult::new(0, ""),
    );
    assert!(r.success());
}

#[test]
fn outro_kernel_do_fedora_nao_acusa_falso_positivo() {
    assert!(confirm_removal(
        &entry("6.10.1-1.fc41.x86_64"),
        &[],
        Ok(many(&["6.12.9-1.fc41.x86_64"])),
        CommandResult::new(0, "")
    )
    .success());
}

#[test]
fn releitura_falha_nao_e_apresentada_como_sucesso() {
    let r = confirm_removal(
        &entry("6.10.1-1.fc41.x86_64"),
        &[],
        Err("rpm falhou".into()),
        CommandResult::new(0, "ok"),
    );
    assert!(!r.success());
    assert!(r.output.contains("could not re-read"));
    assert!(r.output.contains("unverified"));
}

#[test]
fn inventario_rpm_recusa_saida_vazia_malformada_ou_truncada() {
    assert!(rpm_inventory_is_valid(
        "kernel-core\t0\t6.12.9\t1.fc41\tx86_64\n"
    ));
    assert!(!rpm_inventory_is_valid(""));
    assert!(!rpm_inventory_is_valid("kernel-core\t0\t6.12.9\t1.fc41\n"));
    assert!(!rpm_inventory_is_valid(
        "kernel-core\t0\t6.12.9\t1.fc41\tx86_64\n[output truncated after 2 MiB]\n"
    ));
}

#[test]
fn rpm_package_specs_preserva_epoch_release_e_arquitetura() {
    let specs = rpm_package_specs(concat!(
        "kernel-core\t2\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-tools\t0\t6.12.9\t1.fc41\taarch64\n",
        "linha inválida\n",
    ));
    assert_eq!(
        specs,
        [
            "kernel-core-2:6.12.9-1.fc41.x86_64",
            "kernel-tools-0:6.12.9-1.fc41.aarch64",
        ]
    );
}

#[test]
fn auditoria_rpm_detecta_alvos_remanescentes_e_remocoes_extras() {
    let before = vec![
        "kernel-core-0:6.12.9-1.fc41.x86_64".to_owned(),
        "kernel-modules-0:6.12.9-1.fc41.x86_64".to_owned(),
        "kernel-tools-0:6.12.9-1.fc41.x86_64".to_owned(),
        "bash-0:5.2-1.fc41.x86_64".to_owned(),
    ];
    let after = vec![
        "kernel-modules-0:6.12.9-1.fc41.x86_64".to_owned(),
        "bash-0:5.2-1.fc41.x86_64".to_owned(),
    ];
    let targets = vec![
        "kernel-core-0:6.12.9-1.fc41.x86_64".to_owned(),
        "kernel-modules-0:6.12.9-1.fc41.x86_64".to_owned(),
    ];
    let audit = audit_rpm_removal(&before, &after, &targets);
    assert_eq!(audit.still_installed, [targets[1].clone()]);
    assert_eq!(audit.unexpected_removed, [before[2].clone()]);
}

#[test]
fn candidatos_fedora_usam_identidade_estruturada_e_allowlist() {
    let rpm = concat!(
        "kernel-core\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-modules\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-modules-core\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-modules-extra\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-tools\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-devel\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-headers\t0\t6.12.9\t1.fc41\tx86_64\n",
        "kernel-core\t0\t6.12.90\t1.fc41\tx86_64\n",
        "kernel-core\t0\t6.12.9\t1.fc41\taarch64\n",
        "bash\t0\t6.12.9\t1.fc41\tx86_64\n",
        "linha sem campos\n",
    );
    assert_eq!(
        removal_candidates(rpm, "kernel-core", "6.12.9-1.fc41.x86_64"),
        [
            "kernel-core-0:6.12.9-1.fc41.x86_64",
            "kernel-modules-0:6.12.9-1.fc41.x86_64",
            "kernel-modules-core-0:6.12.9-1.fc41.x86_64",
            "kernel-modules-extra-0:6.12.9-1.fc41.x86_64",
        ]
    );
}

#[test]
fn candidatos_fedora_exigem_core_ancora_e_mesmo_epoch() {
    let rpm = concat!(
        "kernel-cachyos-core\t2\t6.13.1\t1.fc41\tx86_64\n",
        "kernel-cachyos-modules\t2\t6.13.1\t1.fc41\tx86_64\n",
        "kernel-cachyos-modules-extra\t3\t6.13.1\t1.fc41\tx86_64\n",
    );
    assert_eq!(
        removal_candidates(rpm, "kernel-cachyos-core", "6.13.1-1.fc41.x86_64"),
        [
            "kernel-cachyos-core-2:6.13.1-1.fc41.x86_64",
            "kernel-cachyos-modules-2:6.13.1-1.fc41.x86_64",
        ]
    );
    assert!(removal_candidates(rpm, "kernel-core", "6.13.1-1.fc41.x86_64").is_empty());
}

// ---- filtro

fn blocked(names: &[&str]) -> Vec<String> {
    let owned = strs(names);
    let kept = filter_blocked(&owned);
    names
        .iter()
        .filter(|n| !kept.iter().any(|k| k.as_str() == **n))
        .map(|s| s.to_string())
        .collect()
}

#[test]
fn kernels_validos_passam() {
    let validos = [
        "linux",
        "linux-lts",
        "linux-xanmod",
        "linux-cachyos",
        "kernel",
        "kernel-core",
        "kernel-rt",
        "kernel-uek",
        "kernel-lt",
        "kernel-cachyos",
        "kernel-longterm",
        "linux-image-6.8.0-31-generic",
        "linux-image-6.8.0-31-rt",
        "linux-image-6.8.0-31-oem",
        "linux-image-7.3.0-1003-azure-fde",
        "linux-image-unsigned-6.8.0-31-generic",
    ];
    assert!(blocked(&validos).is_empty());
}

#[test]
fn auxiliares_sao_bloqueados() {
    for name in [
        "kernel-devel",
        "kernel-headers",
        "kernel-tools",
        "kernel-debug",
        "kernel-modules",
        "kernel-modules-extra",
        "kernel-rescue",
        "kernel-doc",
        "kernel-dbg",
        "kernel-firmware",
        "kernel-cross-headers",
        "linux-headers-generic",
        "linux-tools-common",
        "linux-firmware",
        "linux-docs",
        "linux-image-6.8.0-31-generic-dbgsym",
        "linux-perf",
        "linux-api-headers",
        "linux-lts-docs",
    ] {
        assert_eq!(blocked(&[name]), [name], "{name} devia ser bloqueado");
    }
}

#[test]
fn palavra_bloqueada_so_vale_como_token_inteiro() {
    assert!(blocked(&[
        "linux-rapid",
        "linux-docker",
        "linux-docview",
        "kernel-apix"
    ])
    .is_empty());
    assert!(blocked(&["kernel-core-6.12.10-300.fc41.x86_64"]).is_empty());
    assert_eq!(blocked(&["kernel-devel-6.12.10-300.fc41.x86_64"]).len(), 1);
}

#[test]
fn filtro_remove_duplicatas_e_ordena() {
    assert_eq!(
        filter_blocked(&strs(&["kernel-b", "kernel-a", "kernel-b"])),
        ["kernel-a", "kernel-b"]
    );
    assert!(filter_blocked(&[]).is_empty());
}

#[test]
fn fedora_busca_descarta_progresso_do_dnf_e_src() {
    let saida = "Atualizando e carregando repositórios...\nkernel-core-6.12.9-1.fc41.x86_64\nkernel-6.12.9-1.fc41.src\nkernel-devel-6.12.9-1.fc41.x86_64\nkernel-core-6.12.9-1.fc41.x86_64\n";
    assert_eq!(
        parse_available_fedora(saida),
        ["kernel-core-6.12.9-1.fc41.x86_64"]
    );
    assert!(
        FEDORA_KERNEL_NAMES.contains(&"kernel-longterm")
            && FEDORA_KERNEL_NAMES.contains(&"kernel-vanilla*")
    );
}

// ---- kernel padrão: Fedora e Debian

#[test]
fn fedora_default_ignora_avisos() {
    assert_eq!(
        parse_default_fedora("aviso\n/boot/vmlinuz-6.12.9-300.fc41.x86_64\n").as_deref(),
        Some("6.12.9-300.fc41.x86_64")
    );
    assert_eq!(parse_default_fedora("nada"), None);
    assert_eq!(parse_default_fedora("/boot/vmlinuz-"), None);
}

#[test]
fn debian_default_do_grubenv() {
    assert_eq!(
        parse_default_debian(
            "saved_entry=Advanced options for Ubuntu>Ubuntu, with Linux 6.8.0-31-generic\n"
        )
        .as_deref(),
        Some("6.8.0-31-generic")
    );
    assert_eq!(
        parse_default_debian("saved_entry=gnulinux-6.12.57+deb13-amd64-advanced-abc123\n")
            .as_deref(),
        Some("6.12.57+deb13-amd64")
    );
    assert_eq!(parse_default_debian("saved_entry=Ubuntu\n"), None);
    assert_eq!(parse_default_debian("saved_entry=Advanced options\n"), None);
    assert_eq!(
        parse_default_debian(
            "saved_entry=Debian GNU/Linux>Debian GNU/Linux, with Linux 6.12.57+deb13-amd64\n"
        )
        .as_deref(),
        Some("6.12.57+deb13-amd64")
    );
    assert_eq!(parse_default_debian("outra=coisa\n"), None);
    assert_eq!(parse_default_debian("saved_entry=\n"), None);
}

#[test]
fn grub_x_systemd_boot_no_fedora() {
    let so_grub = |p: &str| p == "/boot/grub2";
    let so_sd = |p: &str| p == "/boot/loader/entries";
    let efi = |p: &str| p == "/boot/efi/EFI/fedora" || p == "/boot/loader/entries";
    assert!(fedora_uses_grub(so_grub));
    assert!(!fedora_uses_grub(so_sd));
    assert!(!fedora_uses_grub(|_| false));
    assert!(
        fedora_uses_grub(efi),
        "BLS do Fedora tem entries E GRUB: continua sendo GRUB"
    );
}

// ---- capacidades

#[test]
fn capacidades_por_backend() {
    assert!(backend_capabilities(Backend::Fedora).set_default);
    assert!(backend_capabilities(Backend::Debian).set_default);
    assert!(!backend_capabilities(Backend::Atomic).installed_list);
    assert!(!backend_capabilities(Backend::Unknown)
        .unsupported_reason
        .is_empty());
}

#[test]
fn sem_pkexec_desliga_so_o_privilegiado() {
    let fedora = capabilities(Backend::Fedora, false);
    assert!(fedora.installed_list);
    assert!(
        !fedora.set_default && !fedora.remove && !fedora.check_updates && !fedora.download_updates
    );
    assert!(!fedora.default_kernel && fedora.extra_kernels.is_empty());
    assert!(!fedora.privileged_reason.is_empty());
    // Com pkexec nada muda.
    assert_eq!(
        capabilities(Backend::Debian, true),
        backend_capabilities(Backend::Debian)
    );
    // Sem backend suportado, a falta de pkexec não vira o motivo.
    assert!(capabilities(Backend::Atomic, false)
        .privileged_reason
        .is_empty());
}

// ---- apt: lock

#[test]
fn apt_ganha_espera_pelo_lock_so_quando_escreve() {
    assert_eq!(
        with_apt_lock_wait("apt-get install -y x"),
        "apt-get -o DPkg::Lock::Timeout=45 install -y x"
    );
    assert_eq!(
        with_apt_lock_wait("apt-get -y purge a b"),
        "apt-get -o DPkg::Lock::Timeout=45 -y purge a b"
    );
    assert_eq!(with_apt_lock_wait("apt-get update"), "apt-get update");
    assert_eq!(
        with_apt_lock_wait("apt-get -s install x"),
        "apt-get -s install x"
    );
    assert_eq!(
        with_apt_lock_wait("apt-get -o DPkg::Lock::Timeout=5 install x"),
        "apt-get -o DPkg::Lock::Timeout=5 install x"
    );
    assert_eq!(with_apt_lock_wait("dnf install -y x"), "dnf install -y x");
}

// ---- robustez: nenhuma função que lê texto pode entrar em pânico

/// Gerador pseudoaleatório simples (determinístico): o teste é reproduzível.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn text(&mut self, max: usize) -> String {
        const PIECES: [&str; 28] = [
            "6",
            ".",
            "12",
            "-",
            "300",
            "fc41",
            "x86_64",
            "kernel-core",
            "linux-image-",
            "\t",
            "\n",
            " ",
            "installed",
            "saved_entry=",
            "default",
            "=",
            ":",
            "/boot/vmlinuz-",
            "ç",
            "ã",
            "\u{0}",
            "'",
            "\"",
            "%s",
            "%",
            "apt-get install",
            "pub",
            "fpr",
        ];
        let len = (self.next() as usize) % max;
        (0..len)
            .map(|_| PIECES[(self.next() as usize) % PIECES.len()])
            .collect()
    }
}

#[test]
fn lixo_aleatorio_nunca_causa_panico() {
    let mut rng = Lcg(42);
    for _ in 0..3000 {
        let (a, b) = (rng.text(12), rng.text(12));
        let _ = natural_key(&a);
        let _ = kernel_matches_running(&a, &b);
        let _ = parse_rpm_kernels(&a);
        let _ = parse_dpkg_kernels(&a);
        let _ = parse_available_fedora(&a);
        let _ = parse_available_debian(&a);
        let _ = parse_default_fedora(&a);
        let _ = parse_default_debian(&a);
        let _ = removal_candidates(&a, &a, &b);
        let _ = with_apt_lock_wait(&a);
        let _ = shell_quote(&a);
        let _ = crate::i18n::fill(&a, &[b.clone()]);
        let _ = crate::distro::parse_os_release(&a);
        let _ = crate::distro::Distro::from_os_release(&a, false);
        let _ = filter_blocked(&[a.clone(), b.clone()]);
        let _ = format_failure("x (code %d)%s", &CommandResult::new(1, a.clone()));
        let bytes: Vec<u8> = a.bytes().collect();
        let _ = parse_secure_boot(&bytes);
        let _ = parse_dpkg_metapackages(&a);
        let _ = metapackage_blocker(
            &KernelEntry {
                version: a.clone(),
                kind: String::new(),
                package: b.clone(),
            },
            &parse_dpkg_metapackages(&b),
        );
        let _ = redact(&a, Some(&b));
        for backend in [Backend::Fedora, Backend::Debian] {
            let _ = describe_package(backend, &a);
            let mut list = vec![a.clone(), b.clone()];
            sort_packages(backend, &mut list);
        }
        let entry = KernelEntry {
            version: a.clone(),
            kind: "Kernel".into(),
            package: b.clone(),
        };
        let installed = vec![
            entry.clone(),
            KernelEntry {
                version: b.clone(),
                kind: "Kernel".into(),
                package: a.clone(),
            },
        ];
        let _ = check_kernel_removal(&entry, &b, Some(&a), &installed);
        let _ = confirm_removal(
            &entry,
            &[a.clone()],
            Ok(installed.clone()),
            CommandResult::new(0, ""),
        );
        let _ = debian_packages_of(&a, &[b.clone(), format!("linux-{a}")]);
    }
}

// ---- diagnóstico

#[test]
fn redacao_tira_credenciais_e_a_pasta_pessoal() {
    let home = Some("/home/rigo");
    assert_eq!(
        redact("falhou em /home/rigo/.cache/x", home),
        "falhou em ~/.cache/x"
    );
    assert_eq!(
        redact("baixando https://usuario:senha123@repo.exemplo/x", home),
        "baixando https://***@repo.exemplo/x"
    );
    assert!(!redact("password=abc123 e token: xyz789", None).contains("abc123"));
    assert!(!redact("password=abc123 e token: xyz789", None).contains("xyz789"));
    assert!(!redact("Authorization: Bearer abcdefghijklmnop", None).contains("abcdefghij"));
    assert!(!redact("API_KEY=chave-secreta", None).contains("chave-secreta"));
    assert!(!redact("Bearer abcdefghijklmnop", None).contains("abcdefghij"));
    // texto comum não é alterado
    assert_eq!(
        redact("Erro 404: pacote não encontrado", home),
        "Erro 404: pacote não encontrado"
    );
    // home vazio, "/" ou com barra final
    assert_eq!(redact("/usr/bin", Some("/")), "/usr/bin");
    assert_eq!(redact("/usr/bin", Some("///")), "/usr/bin");
    assert_eq!(
        redact("falhou em /home/rigo/.cache/x", Some("/home/rigo/")),
        "falhou em ~/.cache/x"
    );
}

#[test]
fn diagnostico_traz_os_detalhes_da_operacao() {
    let d = build_diagnostic(&Diagnostic {
        operation: "remove kernel",
        app_version: "1.2.3",
        system: "Fedora Linux 45 [fedora]",
        backend: "Fedora",
        status: Some(1),
        message: "Could not remove the kernel (code 1): x",
        output: "Error: sem rede\ntoken=SEGREDO",
        home: None,
    });
    for trecho in [
        "Frank Core diagnostic",
        "Version: 1.2.3",
        "Fedora Linux 45 [fedora] (backend: Fedora)",
        "Operation: remove kernel",
        "Exit code: 1",
        "Could not remove the kernel",
        "Command output:",
        "Error: sem rede",
    ] {
        assert!(d.contains(trecho), "faltou {trecho:?}\n{d}");
    }
    assert!(!d.contains("SEGREDO"), "o segredo vazou:\n{d}");
}

#[test]
fn diagnostico_sem_codigo_nem_saida_nao_inventa_nada() {
    let d = build_diagnostic(&Diagnostic {
        operation: "read installed kernels",
        app_version: "1",
        system: "X",
        backend: "Debian",
        status: None,
        message: "falhou",
        output: "  ",
        home: None,
    });
    assert!(d.contains("Exit code: not available"));
    assert!(!d.contains("Command output:"));
}

#[test]
fn diagnostico_corta_saida_enorme_mantendo_o_final() {
    let saida = format!("{}FIM-DO-ERRO", "x".repeat(50_000));
    let d = build_diagnostic(&Diagnostic {
        operation: "o",
        app_version: "1",
        system: "X",
        backend: "Debian",
        status: Some(2),
        message: "m",
        output: &saida,
        home: None,
    });
    assert!(d.contains("FIM-DO-ERRO") && d.contains("[...cut...]"));
    assert!(d.chars().count() < 21_000);
}

// ---- metapacotes

const DEBIAN_METAS: &str = "linux-image-amd64\tinstall ok installed\tlinux-image-6.12.57+deb13-amd64 (= 6.12.57-1)\n\
    linux-image-6.12.57+deb13-amd64\tinstall ok installed\t\n\
    linux-image-6.12.48+deb13-amd64\tinstall ok installed\t\n\
    linux-image-generic\tinstall ok installed\tlinux-image-6.8.0-31-generic | linux-image-unsigned-6.8.0-31-generic, linux-modules-extra-6.8.0-31-generic\n\
    linux-image-rt-amd64\tdeinstall ok config-files\tlinux-image-6.12.57+deb13-rt-amd64\n";

fn deb_entry(version: &str) -> KernelEntry {
    KernelEntry {
        version: version.into(),
        kind: "Debian".into(),
        package: format!("linux-image-{version}"),
    }
}

#[test]
fn metapacotes_do_debian_e_do_ubuntu_sao_lidos() {
    let metas = parse_dpkg_metapackages(DEBIAN_METAS);
    let names: Vec<&str> = metas.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(
        names,
        ["linux-image-amd64", "linux-image-generic"],
        "versionados e desinstalados ficam de fora"
    );
    assert_eq!(metas[0].targets, ["linux-image-6.12.57+deb13-amd64"]);
    assert_eq!(
        metas[1].targets,
        [
            "linux-image-6.8.0-31-generic",
            "linux-image-unsigned-6.8.0-31-generic"
        ]
    );
}

#[test]
fn so_o_kernel_que_o_metapacote_acompanha_e_protegido() {
    let metas = parse_dpkg_metapackages(DEBIAN_METAS);
    let newest = deb_entry("6.12.57+deb13-amd64");
    let older = deb_entry("6.12.48+deb13-amd64");
    let why = metapackage_blocker(&newest, &metas).expect("o mais novo é acompanhado");
    assert!(why.contains("linux-image-amd64") && why.contains("stop receiving new kernels"));
    assert_eq!(
        metapackage_blocker(&older, &metas),
        None,
        "kernel antigo pode sair"
    );
    assert_eq!(metapackage_blocker(&newest, &[]), None);
}

#[test]
fn regra_completa_junta_as_gerais_e_a_dos_metapacotes() {
    let metas = parse_dpkg_metapackages(DEBIAN_METAS);
    let installed = vec![
        deb_entry("6.12.57+deb13-amd64"),
        deb_entry("6.12.48+deb13-amd64"),
        deb_entry("6.1.0-13-amd64"),
    ];
    // O mais novo NÃO está em execução: as regras gerais deixam, mas o metapacote bloqueia.
    let v = check_kernel_removal_full(
        &installed[0],
        "6.12.48+deb13-amd64",
        None,
        &installed,
        &metas,
    );
    assert!(!v.allowed && v.reason.contains("metapackage"));
    // O mais antigo pode.
    assert!(
        check_kernel_removal_full(
            &installed[2],
            "6.12.48+deb13-amd64",
            None,
            &installed,
            &metas
        )
        .allowed
    );
    // A regra geral continua mandando primeiro (kernel em execução).
    let v = check_kernel_removal_full(
        &installed[1],
        "6.12.48+deb13-amd64",
        None,
        &installed,
        &metas,
    );
    assert!(!v.allowed && v.reason.contains("running"), "{}", v.reason);
}

// ---- Secure Boot e catálogo

#[test]
fn secure_boot_le_o_byte_de_valor() {
    assert_eq!(parse_secure_boot(&[7, 0, 0, 0, 1]), Some(true));
    assert_eq!(parse_secure_boot(&[7, 0, 0, 0, 0]), Some(false));
    assert_eq!(parse_secure_boot(&[7, 0, 0, 0, 9]), None);
    assert_eq!(parse_secure_boot(&[1, 2]), None);
    assert_eq!(parse_secure_boot(&[]), None);
}

#[test]
fn aviso_de_secure_boot_nunca_some() {
    for state in [Some(true), Some(false), None] {
        assert!(secure_boot_note(state).contains("Secure Boot"));
    }
    assert!(secure_boot_note(Some(true)).contains("is ON"));
    assert!(secure_boot_note(Some(false)).contains("is off"));
}

#[test]
fn comando_do_kernel_vanilla_e_o_da_pagina_oficial() {
    assert!(VANILLA_STABLE_COMMAND.contains("copr enable @kernel-vanilla/stable"));
    assert!(VANILLA_STABLE_COMMAND.contains("allow_vendor_change=1 upgrade"));
    // O rpm precisa receber `\n` (barra + n), exatamente como na página oficial, e não `\\n`.
    assert!(
        VANILLA_STABLE_COMMAND.contains("--qf '%{name}\\n'"),
        "{VANILLA_STABLE_COMMAND}"
    );
    assert!(!VANILLA_STABLE_COMMAND.contains("\\\\n"));
    let ok = std::process::Command::new("bash")
        .arg("-n")
        .arg("-c")
        .arg(VANILLA_STABLE_COMMAND)
        .output()
        .unwrap();
    assert!(ok.status.success());
    // Nunca remove nada.
    assert!(!VANILLA_STABLE_COMMAND.contains("remove"));
}

#[test]
fn catalogo_por_distro() {
    let ids = |b| {
        backend_capabilities(b)
            .extra_kernels
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(Backend::Debian),
        [ExtraId::DebianBackports, ExtraId::XanMod, ExtraId::Liquorix]
    );
    assert_eq!(
        ids(Backend::Fedora),
        [ExtraId::CachyOs, ExtraId::VanillaStable]
    );
    assert!(ids(Backend::Atomic).is_empty() && ids(Backend::Unknown).is_empty());
}

// ---- texto

#[test]
fn aspas_de_shell_como_shlex() {
    assert_eq!(shell_quote("abc-1.2_3"), "abc-1.2_3");
    assert_eq!(shell_quote("kernel*"), "'kernel*'");
    assert_eq!(shell_quote("a'b"), "'a'\"'\"'b'");
    assert_eq!(shell_quote(""), "''");
}

#[test]
fn falha_corta_a_saida_longa() {
    let r = CommandResult::new(1, "x".repeat(500));
    let msg = format_failure("Could not remove the kernel (code %d)%s", &r);
    assert!(msg.contains("code 1") && msg.ends_with('…') && msg.chars().count() < 260);
    assert_eq!(
        format_failure(
            "Could not remove the kernel (code %d)%s",
            &CommandResult::new(2, "")
        ),
        "Could not remove the kernel (code 2)"
    );
}
