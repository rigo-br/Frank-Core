#!/usr/bin/env bash
# Frank Core — gera o RPM (e o SRPM) a partir da árvore do projeto.
#
#   bash ./packaging/build-rpm.sh           # RPM binário + SRPM
#   bash ./packaging/build-rpm.sh --srpm    # só SRPM
#   bash ./packaging/build-rpm.sh --yes      # instala dependências ausentes sem perguntar
#
# Cada compilação usa uma árvore temporária isolada em packaging/.rpmbuild.*;
# a pasta packaging/dist preserva os pacotes anteriores quando o build falha.
#
# Requer: rpm-build, cargo, rust, gcc, pkgconf-pkg-config,
#         gtk4-devel, libadwaita-devel e desktop-file-utils.
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -t 0 && -t 1 ]]; then FRANK_KEEP_TERMINAL_OPEN=1; fi
source "$ROOT/packaging/shell-common.sh"
frank_enable_error_handling "Frank Core RPM build"

MODE=binary
ASSUME_YES=0
for arg in "$@"; do
    case "$arg" in
        --srpm) MODE=srpm ;;
        --yes|-y) ASSUME_YES=1 ;;
        -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Opção desconhecida: $arg (use --help)" >&2; exit 2 ;;
    esac
done

have() { command -v "$1" >/dev/null 2>&1; }
[[ -r /etc/os-release ]] && . /etc/os-release

# Compara major.minor sem pressupor que Rust sempre será 1.x.
version_ge() {
    local have_version="${1%%[-+]*}" required_version="${2%%[-+]*}"
    local have_major have_minor need_major need_minor
    have_version="${have_version#*:}"
    IFS=. read -r have_major have_minor _ <<< "$have_version"
    IFS=. read -r need_major need_minor _ <<< "$required_version"
    [[ "$have_major" =~ ^[0-9]+$ && "$have_minor" =~ ^[0-9]+$ &&
       "$need_major" =~ ^[0-9]+$ && "$need_minor" =~ ^[0-9]+$ ]] || return 1
    (( have_major > need_major || (have_major == need_major && have_minor >= need_minor) ))
}

# Fedora 41+ usa DNF5; versões mais antigas mantêm o comando `dnf`.
DNF="$(frank_detect_dnf)"

# O build RPM precisa de TODA a cadeia nativa, não apenas de rpmbuild.
# Instalar em uma única transação evita corrigir uma dependência por execução.
FEDORA_BUILD_PACKAGES=(
    rpm-build cargo rust gcc pkgconf-pkg-config
    gtk4-devel libadwaita-devel desktop-file-utils
)
missing=()
have rpmbuild || missing+=(rpm-build)
have cargo || missing+=(cargo)
have rustc || missing+=(rust)
have gcc || missing+=(gcc)
have pkg-config || missing+=(pkgconf-pkg-config)
if have pkg-config; then
    pkg-config --exists gtk4 || missing+=(gtk4-devel)
    pkg-config --atleast-version=1.5 libadwaita-1 || missing+=(libadwaita-devel)
else
    # Sem pkg-config ainda não é possível consultar os módulos; instale também
    # os dois pacotes -devel para evitar uma segunda execução só para descobri-los.
    missing+=(gtk4-devel libadwaita-devel)
fi
have desktop-file-validate || missing+=(desktop-file-utils)

# Remove duplicatas mantendo a ordem, pois o mesmo pacote pode suprir mais de
# uma verificação em versões diferentes do Fedora.
if ((${#missing[@]})); then
    if [[ "${ID:-}" == fedora && -n "$DNF" ]]; then
        INSTALL_PACKAGES=()
        for package in "${FEDORA_BUILD_PACKAGES[@]}"; do
            for item in "${missing[@]}"; do
                if [[ "$package" == "$item" ]]; then
                    INSTALL_PACKAGES+=("$package")
                    break
                fi
            done
        done
        if [[ "$(id -u)" -eq 0 ]]; then
            INSTALL_CMD=("$DNF" install -y "${INSTALL_PACKAGES[@]}")
        elif have sudo; then
            INSTALL_CMD=(sudo "$DNF" install -y "${INSTALL_PACKAGES[@]}")
        else
            printf 'Dependências ausentes: %s\n' "${missing[*]}" >&2
            echo "Instale como administrador: $DNF install ${INSTALL_PACKAGES[*]}" >&2
            exit 1
        fi
        printf 'Dependências de build ausentes: %s\n' "${missing[*]}" >&2
        printf 'Comando: '
        printf '%q ' "${INSTALL_CMD[@]}"
        printf '\n'
        if [[ "$ASSUME_YES" == 1 ]]; then
            answer=s
        elif [[ -t 0 ]]; then
            read -r -p "Instalar as dependências de compilação agora? [S/n] " answer || answer=n
        else
            answer=n
        fi
        case "${answer:-s}" in
            [sSyY]*|"") "${INSTALL_CMD[@]}" ;;
            *)
                echo "Instalação cancelada. Execute o comando acima e repita o build." >&2
                exit 1
                ;;
        esac
    else
        printf 'Dependências ausentes: %s\n' "${missing[*]}" >&2
        if [[ -z "$DNF" ]]; then
            echo "Não encontrei dnf nem dnf5 no PATH." >&2
        fi
        echo "No Fedora, instale: sudo ${DNF:-dnf} install ${FEDORA_BUILD_PACKAGES[*]}" >&2
        exit 1
    fi
fi

# Verificação pós-instalação: nunca avançar com uma cadeia parcial.
for cmd in rpmbuild cargo rustc gcc pkg-config desktop-file-validate; do
    have "$cmd" || { echo "Dependência ainda ausente após a instalação: $cmd" >&2; exit 1; }
done
pkg-config --exists gtk4 || { echo "GTK 4 de desenvolvimento não está disponível via pkg-config." >&2; exit 1; }
pkg-config --atleast-version=1.5 libadwaita-1 || {
    echo "É necessária libadwaita 1.5 ou mais recente (encontrada: $(pkg-config --modversion libadwaita-1 2>/dev/null || echo ausente))." >&2
    exit 1
}

MIN_RUST="$(sed -n 's/^rust-version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)"
[[ -n "$MIN_RUST" ]] || { echo "Cargo.toml não declara rust-version." >&2; exit 1; }
RUSTC_VERSION="$(rustc --version | awk '{print $2}')"
CARGO_VERSION="$(cargo --version | awk '{print $2}')"
if ! version_ge "$RUSTC_VERSION" "$MIN_RUST" || ! version_ge "$CARGO_VERSION" "$MIN_RUST"; then
    echo "O projeto exige Rust/Cargo $MIN_RUST ou mais recente (instalado: rustc $RUSTC_VERSION; cargo $CARGO_VERSION)." >&2
    exit 1
fi

NAME="$(awk -F'"' '/^name *=/ {print $2; exit}' Cargo.toml)"
VERSION="$(awk -F'"' '/^version *=/ {print $2; exit}' Cargo.toml)"
SPEC="$ROOT/packaging/$NAME.spec"

[[ -n "$NAME" && -n "$VERSION" ]] || { echo "Não consegui ler nome/versão do Cargo.toml" >&2; exit 1; }
LOCK_VERSION="$(awk '
    /^\[\[package\]\]$/ { target=0; next }
    /^name = "frank-core"$/ { target=1; next }
    target && /^version = / { gsub(/"/, "", $3); print $3; exit }
' Cargo.lock)"
[[ "$LOCK_VERSION" == "$VERSION" ]] || {
    echo "Versão divergente: Cargo.toml=$VERSION, Cargo.lock=${LOCK_VERSION:-não encontrado}." >&2
    echo "Sincronize Cargo.lock antes de gerar o pacote." >&2
    exit 1
}
[[ -f "$SPEC" ]] || { echo "Spec não encontrado: $SPEC" >&2; exit 1; }
SPEC_VERSION="$(awk '$1 == "Version:" {print $2; exit}' "$SPEC")"
[[ "$SPEC_VERSION" == "$VERSION" ]] || {
    echo "Versão divergente: Cargo.toml=$VERSION, Version do spec=$SPEC_VERSION." >&2
    echo "Atualize packaging/frank-core.spec antes de gerar RPM/SRPM." >&2
    exit 1
}
METAINFO="$ROOT/data/io.github.rigobr.FrankCore.metainfo.xml"
if ! grep -Fq "<release version=\"$VERSION\"" "$METAINFO"; then
    echo "O AppStream não contém o release $VERSION; atualize os metadados antes do build." >&2
    exit 1
fi

DIST="$ROOT/packaging/dist"
mkdir -p "$DIST"
TOPDIR="$(mktemp -d "$ROOT/packaging/.rpmbuild.XXXXXX")"
frank_register_cleanup_path "$TOPDIR"
SRC_TAR="$TOPDIR/SOURCES/$NAME-$VERSION.tar.gz"

mkdir -p "$TOPDIR"/{SOURCES,SPECS,BUILD,BUILDROOT,RPMS,SRPMS}

# Tarball limpo: sem target/, dist/, .git/ e sem a própria árvore de build.
STAGE="$TOPDIR/stage/$NAME-$VERSION"
mkdir -p "$STAGE"
tar -C "$ROOT" \
    --exclude='./target' --exclude='./dist' --exclude='./.git' \
    --exclude='./packaging/.rpmbuild' --exclude='./packaging/.rpmbuild.*' \
    --exclude='./packaging/.deb-build' --exclude='./packaging/.deb-build.*' \
    --exclude='./packaging/dist' \
    -cf - . | tar -C "$STAGE" -xf -
tar -C "$STAGE/.." -czf "$SRC_TAR" "$NAME-$VERSION"
rm -rf "$TOPDIR/stage"

echo "==> Fonte: $SRC_TAR"

if [[ "$MODE" == srpm ]]; then
    rpmbuild -bs --define "_topdir $TOPDIR" "$SPEC"
else
    rpmbuild -ba --define "_topdir $TOPDIR" "$SPEC"
fi

mapfile -t GENERATED_RPMS < <(
    find "$TOPDIR/RPMS" "$TOPDIR/SRPMS" -type f -name '*.rpm' -print | sort
)
if ((${#GENERATED_RPMS[@]} == 0)); then
    echo "O rpmbuild terminou sem produzir arquivos RPM/SRPM; a saída anterior foi preservada." >&2
    exit 1
fi

# Stage on the destination filesystem, then rename only after every package was
# copied successfully. Never clear packaging/dist before the build succeeds.
DIST_STAGE="$(mktemp -d "$DIST/.rpm-stage.XXXXXX")"
frank_register_cleanup_path "$DIST_STAGE"
for package in "${GENERATED_RPMS[@]}"; do
    cp -p -- "$package" "$DIST_STAGE/"
done
for package in "$DIST_STAGE"/*.rpm; do
    mv -f -- "$package" "$DIST/"
done
if [[ "$MODE" == binary ]]; then
    # Remove older Frank Core RPMs only after the complete new RPM/SRPM set is
    # safely in dist. A failed build never removes the last usable package.
    find "$DIST" -maxdepth 1 -type f -name "$NAME-*.rpm" \
        ! -name "$NAME-$VERSION-*.rpm" -delete
fi

echo
echo "==> Pacotes gerados em $DIST:"
for package in "${GENERATED_RPMS[@]}"; do
    printf '  %s\n' "$DIST/$(basename "$package")"
done
echo
echo "Instalar com: sudo $DNF install $DIST/$NAME-$VERSION-*.rpm"
