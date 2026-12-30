#!/usr/bin/env bash
# Frank Core — compila e gera um pacote DEB nativo.
# Uso: bash ./packaging/build-deb.sh [--no-build]
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
if [[ -t 0 && -t 1 ]]; then FRANK_KEEP_TERMINAL_OPEN=1; fi
source "$ROOT/packaging/shell-common.sh"
frank_enable_error_handling "Frank Core DEB build"

NO_BUILD=0
for arg in "$@"; do
    case "$arg" in
        --no-build) NO_BUILD=1 ;;
        -h|--help)
            sed -n '2,5p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) echo "Opção desconhecida: $arg (use --help)" >&2; exit 2 ;;
    esac
done

have() { command -v "$1" >/dev/null 2>&1; }
for cmd in dpkg-deb dpkg-architecture; do
    have "$cmd" || { echo "Falta $cmd. Instale: sudo apt install dpkg-dev" >&2; exit 1; }
done
# Compara major.minor sem assumir que Rust sempre será 1.x.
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

MIN_RUST="$(sed -n 's/^rust-version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)"
[[ -n "$MIN_RUST" ]] || { echo "Cargo.toml não declara rust-version." >&2; exit 1; }

if (( ! NO_BUILD )); then
    for cmd in cargo rustc pkg-config; do
        have "$cmd" || { echo "Falta $cmd. Instale as dependências de compilação." >&2; exit 1; }
    done
    have cc || have gcc || { echo "Falta um compilador C (build-essential)." >&2; exit 1; }
    pkg-config --exists gtk4 || { echo "Falta GTK 4 de desenvolvimento (libgtk-4-dev)." >&2; exit 1; }
    pkg-config --atleast-version=1.5 libadwaita-1 || { echo "Falta libadwaita 1.5+ (libadwaita-1-dev)." >&2; exit 1; }
    RUSTC_VERSION="$(rustc --version | awk '{print $2}')"
    CARGO_VERSION="$(cargo --version | awk '{print $2}')"
    if ! version_ge "$RUSTC_VERSION" "$MIN_RUST" || ! version_ge "$CARGO_VERSION" "$MIN_RUST"; then
        echo "O projeto exige Rust/Cargo $MIN_RUST ou mais recente." >&2
        echo "Instalado: rustc $RUSTC_VERSION; cargo $CARGO_VERSION." >&2
        exit 1
    fi
fi

NAME="$(sed -n 's/^name *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)"
VERSION="$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)"
APP_ID="io.github.rigobr.FrankCore"
[[ "$NAME" == frank-core && -n "$VERSION" ]] || { echo "Nome/versão inesperados em Cargo.toml." >&2; exit 1; }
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

DESKTOP="$ROOT/data/$APP_ID.desktop"
ICON="$ROOT/data/$APP_ID.png"
METAINFO="$ROOT/data/$APP_ID.metainfo.xml"
for f in "$DESKTOP" "$ICON" "$METAINFO" "$ROOT/LICENSE"; do
    [[ -s "$f" ]] || { echo "Arquivo obrigatório ausente ou vazio: $f" >&2; exit 1; }
done
if ! grep -Fq "<release version=\"$VERSION\"" "$METAINFO"; then
    echo "O AppStream não contém o release $VERSION; atualize os metadados antes do build." >&2
    exit 1
fi

ARCH="$(dpkg-architecture -qDEB_HOST_ARCH)"
TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/frank/target}"
export CARGO_TARGET_DIR="$TARGET_DIR"
BIN="$TARGET_DIR/release/$NAME"
if (( ! NO_BUILD )); then
    echo "==> Compilando $NAME $VERSION (release, --locked)..."
    cargo build --release --locked
fi
[[ -x "$BIN" ]] || { echo "Binário não encontrado: $BIN (compile ou remova --no-build)." >&2; exit 1; }
BIN_VERSION="$("$BIN" --version 2>/dev/null || true)"
EXPECTED_BIN_VERSION="Frank Core $VERSION"
if [[ "$BIN_VERSION" != "$EXPECTED_BIN_VERSION" ]]; then
    echo "Versão do binário incompatível: esperado '$EXPECTED_BIN_VERSION', encontrado '${BIN_VERSION:-sem resposta}'." >&2
    echo "Remova o binário antigo ou compile novamente sem --no-build." >&2
    exit 1
fi

# Verifica o maior símbolo GLIBC realmente exigido pelo binário, não só a
# versão do host. Assim um binário antigo pré-compilado também pode ser usado
# em um host novo, sem perder a garantia do alvo Debian 13.
have objdump || { echo "Falta objdump (pacote binutils), necessário para validar a ABI glibc do binário." >&2; exit 1; }
MAX_GLIBC="$(objdump -T "$BIN" 2>/dev/null | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sort -Vu | tail -n1 | sed 's/^GLIBC_//' || true)"
[[ -n "$MAX_GLIBC" ]] || { echo "Não foi possível identificar os símbolos GLIBC exigidos por $BIN; recusando empacotar sem validar a ABI." >&2; exit 1; }
if [[ "$MAX_GLIBC" =~ ^[0-9]+\.[0-9]+$ ]] && version_ge "$MAX_GLIBC" "2.42" && [[ "${FRANK_ALLOW_NEWER_GLIBC:-0}" != 1 ]]; then
    echo "O binário exige GLIBC_$MAX_GLIBC, acima da base do Debian 13 (glibc 2.41)." >&2
    echo "Compile em Debian 13 (Trixie) para manter compatibilidade com Debian 13+." >&2
    echo "FRANK_ALLOW_NEWER_GLIBC=1 ignora esta proteção e remove a garantia de compatibilidade com Debian 13." >&2
    exit 1
fi

DIST="$ROOT/packaging/dist"
mkdir -p "$DIST"
STAGE="$(mktemp -d "$ROOT/packaging/.deb-build.XXXXXX")"
frank_register_cleanup_path "$STAGE"
PKG="$STAGE/${NAME}_${VERSION}_${ARCH}"
mkdir -p "$PKG/DEBIAN" \
    "$PKG/usr/bin" \
    "$PKG/usr/share/applications" \
    "$PKG/usr/share/icons/hicolor/256x256/apps" \
    "$PKG/usr/share/metainfo" \
    "$PKG/usr/share/doc/$NAME"

install -m 0755 "$BIN" "$PKG/usr/bin/$NAME"
install -m 0644 "$DESKTOP" "$PKG/usr/share/applications/$APP_ID.desktop"
install -m 0644 "$ICON" "$PKG/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -m 0644 "$METAINFO" "$PKG/usr/share/metainfo/$APP_ID.metainfo.xml"
install -m 0644 "$ROOT/LICENSE" "$PKG/usr/share/doc/$NAME/copyright"

# Diretórios podem herdar setgid do diretório de trabalho (por exemplo,
# /mnt/data compartilhado). O dpkg-deb rejeita DEBIAN com modo 2755.
find "$PKG" -type d -exec chmod g-s {} +

# As bibliotecas GTK/libadwaita são dependências diretas. As dependências
# transitivas são declaradas pelos próprios pacotes compartilhados do Debian.
BASE_DEPS="libc6, libgcc-s1, libgtk-4-1, libadwaita-1-0 (>= 1.5.0), hicolor-icon-theme"
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: $NAME
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Maintainer: Rigo <rigo-br@users.noreply.github.com>
Depends: $BASE_DEPS, pkexec, gpg, ca-certificates, curl | wget
Recommends: grub-common
Description: Gerenciamento gráfico de kernels para FrankOS
 Frank Core lista kernels instalados, mostra o kernel em execução e o padrão
 do bootloader, e permite consultar, instalar e remover kernels usando o
 gerenciador nativo de pacotes da distribuição.
 .
 Compatível com Debian 13 ou mais recente, Ubuntu e distribuições derivadas
 que forneçam GTK 4 e libadwaita 1.5 ou mais recente.
CONTROL

if have desktop-file-validate; then
    desktop-file-validate "$PKG/usr/share/applications/$APP_ID.desktop"
fi
OUT="$DIST/${NAME}_${VERSION}_${ARCH}.deb"
OUT_STAGE="$(mktemp -d "$DIST/.deb-stage.XXXXXX")"
frank_register_cleanup_path "$OUT_STAGE"
OUT_TMP="$OUT_STAGE/$(basename "$OUT")"
echo "==> Gerando pacote DEB..."
dpkg-deb --build --root-owner-group "$PKG" "$OUT_TMP"
# Atomic replacement on the same filesystem; a failed build never destroys
# the previous package with the same version/architecture.
mv -f -- "$OUT_TMP" "$OUT"
# Remove older builds only after the new DEB is complete and installed in dist.
find "$DIST" -maxdepth 1 -type f -name "${NAME}_*.deb" \
    ! -name "$(basename "$OUT")" -delete
echo
echo "==> Pacote gerado: $OUT ($(du -h "$OUT" | cut -f1))"
echo "Instalação: sudo apt install $OUT"
