#!/bin/bash
# Frank Core — confere as dependências, compila (se precisar) e abre o app.
#
#   ./run.sh              compila e abre
#   ./run.sh --test       roda os testes (cargo test) em vez de abrir
#   ./run.sh --no-run     só compila
#   ./run.sh --appimage   gera o AppImage (baixa as ferramentas sozinho)
#   ./run.sh --yes        instala as dependências que faltarem sem perguntar
set -e
cd "$(dirname "$0")"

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

# Garante que instalações feitas pelo rustup sejam encontradas mesmo sem reabrir o terminal.
[ -d "$HOME/.cargo/bin" ] && case ":$PATH:" in
    *":$HOME/.cargo/bin:"*) ;;
    *) PATH="$HOME/.cargo/bin:$PATH"; export PATH ;;
esac

# Retorna 0 se o candidato `rustc` do apt for 1.78+ (ou não der para saber).
apt_rustc_ok() {
    have apt-cache || return 0
    local cand minor
    cand=$(LC_ALL=C apt-cache policy rustc 2>/dev/null | awk '/Candidate:/ {print $2}')
    case "$cand" in
        ""|"(none)") return 1 ;;
    esac
    minor=$(printf '%s' "$cand" | sed -E 's/^([0-9]+:)?1\.([0-9]+).*/\2/')
    case "$minor" in
        ''|*[!0-9]*) return 0 ;;
    esac
    [ "$minor" -ge 78 ]
}

# ---------------------------------------------------------------- família da distro
ID=""; ID_LIKE=""
[ -r /etc/os-release ] && . /etc/os-release
FAMILY=""
for item in $ID $ID_LIKE; do
    case "$item" in
        fedora|rhel|centos|rocky|almalinux|nobara) FAMILY=fedora; break ;;
        debian|ubuntu|linuxmint|pop|elementary|zorin|kali) FAMILY=debian; break ;;
        arch|archlinux|manjaro|endeavouros|cachyos|steamos|garuda|artix|archarm|blendos|manjaro-arm) FAMILY=arch; break ;;
    esac
done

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
        fedora) CMD="sudo dnf install -y gtk4-devel libadwaita-devel gcc pkgconf-pkg-config rust cargo" ;;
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
        arch)   CMD="sudo pacman -S --needed --noconfirm gtk4 libadwaita base-devel rust" ;;
        *)      CMD="" ;;
    esac
    if [ -z "$CMD" ]; then
        echo "Não reconheci a sua distro. Instale: Rust (cargo), pkg-config, gcc e os pacotes de"
        echo "desenvolvimento do GTK 4 e da libadwaita (1.5 ou mais nova)."
        exit 1
    fi
    echo "Comando: $CMD"
    if [ "$need_rust_via_rustup" = 1 ]; then
        echo "Obs.: o pacote 'rustc' do apt nesta distro (ex.: Linux Mint 22 / Ubuntu 24.04) é anterior ao 1.78."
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
    echo "Agora instale o Rust 1.78+ com o rustup:"
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y"
    echo "Depois rode ./run.sh novamente."
    exit 1
fi

# ---------------------------------------------------------------- versões mínimas
if ! pkg-config --atleast-version=1.5 libadwaita-1 2>/dev/null; then
    echo "A libadwaita instalada é antiga ($(pkg-config --modversion libadwaita-1 2>/dev/null || echo '?')); o Frank Core precisa da 1.5 ou mais nova."
    echo "(Debian 12, LMDE 6 e Ubuntu 22.04 não servem; Debian 13, Ubuntu 24.04, Mint 22, LMDE 7 e Fedora servem.)"
    exit 1
fi
cargo_minor=$(cargo --version | sed -E 's/^cargo 1\.([0-9]+).*/\1/')
if [ "${cargo_minor:-0}" -lt 78 ] 2>/dev/null; then
    echo "O cargo é antigo ($(cargo --version)); o projeto precisa do 1.78 ou mais novo (Cargo.lock v4)."
    echo "Atualize o Rust com o rustup:"
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y"
    exit 1
fi

if [ "$MODE" = appimage ]; then
    [ "$ASSUME_YES" = 1 ] && export FRANK_YES=1
    exec ./frank-appimage.sh .
fi

# ---------------------------------------------------------------- compilar e rodar
# Pasta de compilação FIXA e compartilhada com os outros módulos Frank: o GTK 4 e a libadwaita
# (a parte lenta) compilam uma vez só. Não mude HOME/RUSTFLAGS entre compilações: o cargo trata
# como "mudou tudo" e recompila as dependências inteiras.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/frank/target}"
if [ "$MODE" = test ]; then
    exec cargo test --release
fi
echo "Compilando (a primeira vez baixa as dependências e leva alguns minutos)..."
cargo build --release
if [ "$MODE" = build ]; then
    echo "Pronto: $CARGO_TARGET_DIR/release/frank-core"
    exit 0
fi
echo "Abrindo o Frank Core."
exec "$CARGO_TARGET_DIR/release/frank-core"
