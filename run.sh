#!/bin/bash
# Frank Core — confere as dependências, compila (se precisar) e abre o app.
#
#   bash ./run.sh              compila e abre
#   bash ./run.sh --test       roda os testes (cargo test) em vez de abrir
#   bash ./run.sh --no-run     só compila
#   bash ./run.sh --appimage   gera o AppImage (baixa as ferramentas sozinho)
#   bash ./run.sh --yes        instala as dependências que faltarem sem perguntar
set -Eeuo pipefail
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

# O script usa o terminal atual. Registra se ele foi iniciado com TTY antes
# de enviar a saída ao tee (que, por si só, não cria outra janela de terminal).
if [[ -t 0 && -t 1 ]]; then FRANK_KEEP_TERMINAL_OPEN=1; fi
source "$SCRIPT_DIR/packaging/shell-common.sh"
LOG_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/frank-core"
if mkdir -p "$LOG_DIR" 2>/dev/null; then
    FRANK_BUILD_LOG="$LOG_DIR/build-$(date '+%Y%m%d-%H%M%S').log"
    if command -v tee >/dev/null 2>&1; then
        exec > >(tee -a "$FRANK_BUILD_LOG") 2>&1
    fi
fi
frank_enable_error_handling "Frank Core (run.sh)"

MODE=run
ASSUME_YES=0
for arg in "$@"; do
    case "$arg" in
        --test) MODE=test ;;
        --no-run) MODE=build ;;
        --appimage) MODE=appimage ;;
        --yes|-y) ASSUME_YES=1 ;;
        -h|--help) sed -n 2,8p "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "Opção desconhecida: $arg (use --help)"; exit 2 ;;
    esac
done

have() { command -v "$1" >/dev/null 2>&1; }
DNF_CMD="$(frank_detect_dnf)"
[[ -n "$DNF_CMD" ]] || DNF_CMD=dnf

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

# Só aceita o candidato do apt se ele atender ao MSRV declarado no Cargo.toml.
apt_rustc_ok() {
    have apt-cache || return 1
    local cand
    cand=$(LC_ALL=C apt-cache policy rustc 2>/dev/null | awk '/Candidate:/ {print $2}')
    case "$cand" in ""|"(none)") return 1 ;; esac
    version_ge "$cand" "$MIN_RUST"
}

# ---------------------------------------------------------------- família da distro
ID=""
[ -r /etc/os-release ] && . /etc/os-release
FAMILY=""
case "$ID" in
    fedora) FAMILY=fedora ;;
    debian|ubuntu|linuxmint) FAMILY=debian ;;
esac

# ---------------------------------------------------------------- o que falta
missing=()
have cargo && have rustc || missing+=("rust/cargo")
have pkg-config || missing+=("pkg-config")
have cc || have gcc || missing+=("compilador C (gcc)")
if have pkg-config; then
    pkg-config --exists gtk4 2>/dev/null || missing+=("GTK 4 (desenvolvimento)")
    pkg-config --exists libadwaita-1 2>/dev/null || missing+=("libadwaita (desenvolvimento)")
fi
if [ "$FAMILY" = debian ]; then
    have pkexec || missing+=("pkexec")
    have curl || have wget || missing+=("curl")
    have gpg || missing+=("gnupg")
fi

need_rust_via_rustup=0
if [ ${#missing[@]} -gt 0 ]; then
    echo "Faltam dependências: ${missing[*]}"
    case "$FAMILY" in
        fedora) CMD="sudo ${DNF_CMD} install -y gtk4-devel libadwaita-devel gcc pkgconf-pkg-config rust cargo" ;;
        debian)
            DEBIAN_PKGS="libgtk-4-dev libadwaita-1-dev build-essential pkg-config curl gnupg pkexec"
            if ! (have cargo && have rustc); then
                if apt_rustc_ok; then
                    DEBIAN_PKGS="$DEBIAN_PKGS rustc cargo"
                else
                    need_rust_via_rustup=1
                fi
            fi
            CMD="sudo apt install -y $DEBIAN_PKGS"
            ;;
        *)      CMD="" ;;
    esac
    if [ -z "$CMD" ]; then
        echo "Não reconheci a sua distro. Instale: Rust (cargo), pkg-config, gcc e os pacotes de"
        echo "desenvolvimento do GTK 4 e da libadwaita (1.5 ou mais nova)."
        exit 1
    fi
    echo "Comando: $CMD"
    if [ "$need_rust_via_rustup" = 1 ]; then
        echo "Obs.: o pacote rustc do apt não atende ao Rust $MIN_RUST exigido pelo projeto."
        echo "Não vou instalar um Rust antigo; depois das dependências do sistema, instale via rustup."
    fi
    if [ "$ASSUME_YES" = 1 ]; then
        answer=s
    else
        read -r -p "Instalar agora? [S/n] " answer || answer=n
    fi
    case "${answer:-s}" in
        [sSyY]*|"") $CMD ;;
        *) echo "Cancelado. Instale as dependências e rode de novo."; exit 1 ;;
    esac
fi

if [ "$need_rust_via_rustup" = 1 ]; then
    echo ""
    echo "Agora instale o Rust $MIN_RUST+ com o rustup:"
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y"
    echo "Depois rode bash ./run.sh novamente."
    exit 1
fi

# ---------------------------------------------------------------- versões mínimas
if ! pkg-config --atleast-version=1.5 libadwaita-1 2>/dev/null; then
    echo "A libadwaita instalada é antiga ($(pkg-config --modversion libadwaita-1 2>/dev/null || echo '?')); o Frank Core precisa da 1.5 ou mais nova."
    echo "(Debian 12, LMDE 6 e Ubuntu 22.04 não servem; Debian 13, Ubuntu 24.04, Mint 22, LMDE 7 e Fedora servem.)"
    exit 1
fi
rustc_version="$(rustc --version | awk '{print $2}')"
cargo_version="$(cargo --version | awk '{print $2}')"
if ! version_ge "$rustc_version" "$MIN_RUST" || ! version_ge "$cargo_version" "$MIN_RUST"; then
    echo "O projeto exige Rust/Cargo $MIN_RUST ou mais recente." >&2
    echo "Instalado: rustc $rustc_version; cargo $cargo_version." >&2
    echo "Atualize com rustup: https://rustup.rs/" >&2
    exit 1
fi

if [ "$MODE" = appimage ]; then
    [ "$ASSUME_YES" = 1 ] && export FRANK_YES=1
    # O processo filho não pausa: o run.sh mostra uma única mensagem final.
    FRANK_NO_PAUSE=1 bash "$SCRIPT_DIR/frank-appimage.sh" .
    exit 0
fi

# ---------------------------------------------------------------- compilar e rodar
# Pasta de compilação FIXA e compartilhada com os outros módulos Frank: os crates Rust
# gtk-rs/libadwaita e suas dependências são compilados uma vez e reaproveitados. Não mude
# HOME/RUSTFLAGS entre compilações: o Cargo trata isso como mudança e recompila dependências.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/frank/target}"
if [ "$MODE" = test ]; then
    cargo test --release --locked
    echo "Testes concluídos com sucesso."
    exit 0
fi
echo "Compilando (a primeira vez baixa as dependências e leva alguns minutos)..."
cargo build --release --locked
if [ "$MODE" = build ]; then
    echo "Pronto: $CARGO_TARGET_DIR/release/frank-core"
    exit 0
fi
echo "Abrindo o Frank Core."
"$CARGO_TARGET_DIR/release/frank-core"
