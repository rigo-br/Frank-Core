#!/usr/bin/env bash
# Frank — helper interno para gerar o AppImage de UM módulo. Prefira bash ./run.sh --appimage.
#
#   bash ./frank-appimage.sh [PASTA_DO_MÓDULO] [--thin | --bundle] (padrão: a pasta atual)
#
# Dois modos (o padrão tenta o completo e, se falhar, faz o fino sozinho):
#   completo (--bundle)  leva o GTK 4 e a libadwaita dentro (~35 MB); roda em distro sem eles.
#   fino     (--thin)    só o programa, usando o GTK do sistema (~5 MB); não depende do linuxdeploy,
#                        então funciona mesmo quando o empacotamento completo quebra. Serve para quem
#                        gera e usa na mesma distro (o próprio build já exige GTK 4 e libadwaita).
#
# O que ele resolve sozinho:
#   - baixa linuxdeploy, o plugin GTK e o appimagetool (nada para instalar à mão);
#   - não precisa de FUSE (o Fedora e o Ubuntu novos não trazem);
#   - desliga o `strip` do linuxdeploy, que quebra com bibliotecas novas (Fedora e Debian);
#   - usa uma pasta de compilação FIXA, compartilhada entre os módulos: os crates Rust
#     gtk-rs/libadwaita e suas dependências compilam uma vez e são reaproveitados;
#   - confere as dependências e mostra o comando de instalação da sua distro.
#
# Variáveis: FRANK_YES=1 (instala dependências sem perguntar), OUTPUT=/caminho/arquivo.AppImage,
#            FRANK_CACHE=pasta (padrão ~/.cache/frank), CARGO_TARGET_DIR=pasta.
set -Eeuo pipefail
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
if [[ -t 0 && -t 1 ]]; then FRANK_KEEP_TERMINAL_OPEN=1; fi
source "$SCRIPT_DIR/packaging/shell-common.sh"
frank_enable_error_handling "Frank Core AppImage build"

die() { printf '\nERRO: %s\n' "$*" >&2; exit 1; }
say() { printf '==> %s\n' "$*"; }

MODE="${FRANK_MODE:-auto}"; ARG_MODULE=""
for arg in "$@"; do
  case "$arg" in
    --thin) MODE=thin ;;
    --bundle) MODE=bundle ;;
    -*) die "opção desconhecida: $arg (use --thin ou --bundle)" ;;
    *) ARG_MODULE="$arg" ;;
  esac
done
MODULE="$(cd -- "${ARG_MODULE:-.}" 2>/dev/null && pwd)" || die "pasta não encontrada: ${ARG_MODULE:-.}"
cd "$MODULE"
[[ -f Cargo.toml ]] || die "não achei Cargo.toml em $MODULE (passe a pasta do módulo)."
[[ "$(uname -m)" == "x86_64" ]] || die "este script gera AppImage x86_64; esta máquina é $(uname -m)."

CACHE="${FRANK_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/frank}"
TOOLS="$CACHE/tools"
mkdir -p "$TOOLS"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$CACHE/target}"
export APPIMAGE_EXTRACT_AND_RUN=1   # AppImages das ferramentas rodam sem FUSE
export NO_STRIP=1                   # o strip embutido não entende bibliotecas novas (RELR)
export DEPLOY_GTK_VERSION=4         # os módulos são GTK 4
export ARCH=x86_64

# ----------------------------------------------------------------- dados do módulo
NAME="$(awk -F'"' '/^name *=/ {print $2; exit}' Cargo.toml)"
VERSION="$(awk -F'"' '/^version *=/ {print $2; exit}' Cargo.toml)"
RUST_VERSION="$(awk -F'"' '/^rust-version *=/ {print $2; exit}' Cargo.toml)"
LICENSE_ID="$(awk -F'"' '/^license *=/ {print $2; exit}' Cargo.toml)"
[[ -n "$NAME" && -n "$VERSION" && -n "$RUST_VERSION" ]] || die "Cargo.toml precisa declarar name, version e rust-version."

DESKTOP="$(ls data/*.desktop 2>/dev/null | head -n1 || true)"
[[ -n "$DESKTOP" ]] || die "faltou o arquivo .desktop em $MODULE/data/."
APP_ID="$(basename "$DESKTOP" .desktop)"
APP_TITLE="$(sed -n 's/^Name=//p' "$DESKTOP" | head -n1)"
APP_SUMMARY="$(sed -n 's/^Comment=//p' "$DESKTOP" | head -n1)"
ICON_KEY="$(sed -n 's/^Icon=//p' "$DESKTOP" | head -n1)"
[[ -n "$ICON_KEY" ]] || die "o .desktop não tem a linha Icon=."

# ----------------------------------------------------------------- dependências
have() { command -v "$1" >/dev/null 2>&1; }
DNF_CMD="$(frank_detect_dnf)"
[[ -n "$DNF_CMD" ]] || DNF_CMD=dnf

# GdkPixbuf não instala necessariamente este utilitário em /usr/bin.
# No Debian 13/14 ele fica em /usr/lib/<multiarch>/gdk-pixbuf-2.0/ e é
# informado pelo gdk-pixbuf-2.0.pc. O plugin linuxdeploy, porém, procura
# o nome do comando no PATH; criamos um alias no cache local de ferramentas.
resolve_gdk_pixbuf_query_loaders() {
  local candidate libdir

  candidate="$(command -v gdk-pixbuf-query-loaders 2>/dev/null || true)"
  if [[ -n "$candidate" && -x "$candidate" ]]; then
    printf '%s\n' "$candidate"
    return 0
  fi

  if have pkg-config; then
    candidate="$(pkg-config --variable=gdk_pixbuf_query_loaders gdk-pixbuf-2.0 2>/dev/null || true)"
    if [[ -n "$candidate" && -x "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi

    libdir="$(pkg-config --variable=libdir gdk-pixbuf-2.0 2>/dev/null || true)"
    candidate="$libdir/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders"
    if [[ -n "$libdir" && -x "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  fi

  # Fallback multiarch para .pc antigos/incompletos (Debian/Ubuntu).
  for candidate in /usr/lib/*/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders \
                   /usr/lib/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders; do
    if [[ -x "$candidate" ]]; then
      printf '%s\n' "$candidate"
      return 0
    fi
  done
  return 1
}

# Remove alias antigo antes de resolver o caminho real, evitando link para si mesmo.
rm -f "$TOOLS/gdk-pixbuf-query-loaders"
GDK_PIXBUF_QUERY_LOADERS_PATH="$(resolve_gdk_pixbuf_query_loaders || true)"
if [[ -n "$GDK_PIXBUF_QUERY_LOADERS_PATH" ]]; then
  ln -sfn "$GDK_PIXBUF_QUERY_LOADERS_PATH" "$TOOLS/gdk-pixbuf-query-loaders"
fi
export PATH="$TOOLS:$PATH"

if have desktop-file-validate; then
  desktop-file-validate "$DESKTOP" || die "arquivo .desktop inválido: $DESKTOP"
fi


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

apt_rustc_ok() {
  have apt-cache || return 1
  local cand
  cand="$(LC_ALL=C apt-cache policy rustc 2>/dev/null | awk '/Candidate:/ {print $2}')"
  case "$cand" in ""|"(none)") return 1 ;; esac
  version_ge "$cand" "$RUST_VERSION"
}

# Lido num subshell: o os-release define NAME e VERSION, que sobrescreveriam os do pacote.
OS_IDS=""
[[ -r /etc/os-release ]] && OS_IDS="$(. /etc/os-release; echo "${ID:-}")"
FAMILY=""
OS_ID="${OS_IDS%% *}"
case "$OS_ID" in
  fedora) FAMILY=fedora ;;
  debian|ubuntu|linuxmint) FAMILY=debian ;;
esac

missing=()
have cargo && have rustc || missing+=("rust/cargo")
have cc || have gcc || missing+=("gcc")
have pkg-config || missing+=("pkg-config")
if have pkg-config; then
  pkg-config --exists gtk4 2>/dev/null || missing+=("GTK 4 (devel)")
  pkg-config --exists libadwaita-1 2>/dev/null || missing+=("libadwaita (devel)")
fi
have file || missing+=("file")
have curl || have wget || missing+=("curl ou wget")

# O modo fino não usa linuxdeploy nem o plugin GTK: não exige suas ferramentas.
if [[ "$MODE" != thin ]]; then
  have patchelf || missing+=("patchelf")
  if have pkg-config; then
    pkg-config --exists librsvg-2.0 2>/dev/null || missing+=("librsvg (devel)")
    pkg-config --exists gobject-introspection-1.0 2>/dev/null || missing+=("GObject Introspection (devel)")
  fi
  have glib-compile-schemas || missing+=("glib-compile-schemas")
  have gdk-pixbuf-query-loaders || missing+=("GDK Pixbuf loader-query helper (runtime GDK Pixbuf)")
  have gtk-update-icon-cache || missing+=("gtk-update-icon-cache")
  have rsvg-convert || missing+=("rsvg-convert")
  have g-ir-compiler || missing+=("g-ir-compiler")
fi

need_rust_via_rustup=0
if ((${#missing[@]})); then
  echo "Faltam dependências: ${missing[*]}"
  case "$FAMILY" in
    fedora)
      if [[ "$MODE" == thin ]]; then
        CMD="sudo ${DNF_CMD} install -y rust cargo gcc pkgconf-pkg-config gtk4-devel libadwaita-devel file curl"
      else
        CMD="sudo ${DNF_CMD} install -y rust cargo gcc pkgconf-pkg-config gtk4 gtk4-devel libadwaita-devel librsvg2-devel librsvg2-tools gdk-pixbuf2 gobject-introspection gobject-introspection-devel glib2-devel patchelf file curl"
      fi
      ;;
    debian)
      if [[ "$MODE" == thin ]]; then
        DEBIAN_PKGS="build-essential pkg-config libgtk-4-dev libadwaita-1-dev file curl desktop-file-utils"
      else
        DEBIAN_PKGS="build-essential pkg-config libgtk-4-dev libgtk-4-bin libadwaita-1-dev librsvg2-dev librsvg2-bin libgirepository1.0-dev gobject-introspection libgdk-pixbuf-2.0-dev libgdk-pixbuf-2.0-0 libgdk-pixbuf2.0-bin libglib2.0-bin patchelf file curl gnupg pkexec desktop-file-utils"
      fi
      if ! (have cargo && have rustc); then
        if apt_rustc_ok; then
          DEBIAN_PKGS="cargo rustc $DEBIAN_PKGS"
        else
          need_rust_via_rustup=1
        fi
      fi
      CMD="sudo apt install -y $DEBIAN_PKGS"
      ;;
    *) CMD="" ;;
  esac
  [[ -n "$CMD" ]] || die "não reconheci a distro; instale: ${missing[*]}"
  echo "Comando: $CMD"
  (( need_rust_via_rustup )) && echo "Obs.: o rustc do apt não atende ao Rust $RUST_VERSION exigido pelo projeto; instale via rustup depois."
  if [[ "${FRANK_YES:-0}" == 1 ]]; then answer=s; else read -r -p "Instalar agora? [S/n] " answer || answer=n; fi
  case "${answer:-s}" in [sSyY]*|"") $CMD ;; *) die "cancelado." ;; esac
fi

if (( need_rust_via_rustup )); then
  die "instale o Rust $RUST_VERSION ou mais recente com: https://rustup.rs/"
fi

# O helper pode ter sido instalado pelo apt/dnf acima. Refaça a resolução
# antes da validação final; a primeira detecção ocorreu antes de instalar pacotes.
if [[ "$MODE" != thin ]] && ! have gdk-pixbuf-query-loaders; then
  GDK_PIXBUF_QUERY_LOADERS_PATH="$(resolve_gdk_pixbuf_query_loaders || true)"
  if [[ -n "$GDK_PIXBUF_QUERY_LOADERS_PATH" && -x "$GDK_PIXBUF_QUERY_LOADERS_PATH" ]]; then
    ln -sfn "$GDK_PIXBUF_QUERY_LOADERS_PATH" "$TOOLS/gdk-pixbuf-query-loaders"
  fi
fi

pkg-config --atleast-version=1.5 libadwaita-1 2>/dev/null \
  || die "libadwaita $(pkg-config --modversion libadwaita-1 2>/dev/null || echo '?') é antiga; precisa da 1.5 ou mais nova."
if [[ "$MODE" != thin ]]; then
  pkg-config --exists librsvg-2.0 || die "falta librsvg de desenvolvimento (librsvg2-dev/librsvg2-devel)."
  pkg-config --exists gobject-introspection-1.0 || die "faltam os arquivos de desenvolvimento do GObject Introspection."
  have glib-compile-schemas || die "falta glib-compile-schemas (pacote libglib2.0-bin/glib2)."
  have gdk-pixbuf-query-loaders || die "falta o helper do GDK Pixbuf. No Debian/Forky ele é fornecido por libgdk-pixbuf-2.0-0 em /usr/lib/<multiarch>/gdk-pixbuf-2.0/; instale também libgdk-pixbuf-2.0-dev para obter o caminho via pkg-config."
  have gtk-update-icon-cache || die "falta gtk-update-icon-cache (pacote libgtk-4-bin/gtk4)."
  have rsvg-convert || die "falta rsvg-convert (pacote librsvg2-bin/librsvg2-tools)."
  have g-ir-compiler || die "falta g-ir-compiler (pacote gobject-introspection)."
fi
rustc_version="$(rustc --version | awk '{print $2}')"
cargo_version="$(cargo --version | awk '{print $2}')"
if ! version_ge "$rustc_version" "$RUST_VERSION" || ! version_ge "$cargo_version" "$RUST_VERSION"; then
  die "o projeto exige Rust/Cargo $RUST_VERSION ou mais recente (instalado: rustc $rustc_version; cargo $cargo_version)."
fi

# ----------------------------------------------------------------- ferramentas do AppImage
fetch() {   # fetch URL DESTINO
  local url="$1" dest="$2"
  rm -f "$dest.part"
  if have curl; then
    curl -fL --retry 3 --connect-timeout 20 --output "$dest.part" "$url" || { rm -f "$dest.part"; return 1; }
  else
    wget -q --tries=3 -O "$dest.part" "$url" || { rm -f "$dest.part"; return 1; }
  fi
  [[ -s "$dest.part" ]] || { rm -f "$dest.part"; return 1; }
  mv "$dest.part" "$dest"
}

validate_appimage_tool() {
  local path="$1" description
  [[ -s "$path" ]] || return 1
  description="$(file -b -- "$path" 2>/dev/null || true)"
  [[ "$description" == ELF\ 64-bit* ]] && [[ "$description" == *x86-64* || "$description" == *x86_64* ]]
}
validate_plugin() {
  local path="$1"
  [[ -s "$path" ]] && head -n1 "$path" | grep -qE '^#!.*bash' && bash -n "$path"
}
get_tool() {  # get_tool ARQUIVO URL TIPO [SHA256]
  local name="$1" url="$2" kind="$3" expected_sha256="${4:-}" path="$TOOLS/$1"
  if [[ "$kind" != plugin ]]; then
    [[ "$expected_sha256" =~ ^[a-f0-9]{64}$ ]] || die "SHA-256 esperado inválido para $name."
    have sha256sum || die "falta sha256sum; não é possível verificar a integridade de $name."
  fi
  # O upstream do plugin GTK não publica checksum/assinatura. Como ele é
  # executável, não reutilize cache persistente sem autenticação criptográfica.
  if [[ "$kind" == plugin ]]; then
    rm -f "$path"
  fi
  if [[ -e "$path" ]]; then
    case "$kind" in
      plugin) validate_plugin "$path" || rm -f "$path" ;;
      appimage|runtime)
        if ! echo "$expected_sha256  $path" | sha256sum -c --status; then
          say "Cache de $name não corresponde ao SHA-256 fixado; baixando novamente."
          rm -f "$path"
        fi
        ;;
      *) die "tipo de ferramenta desconhecido para $name: $kind" ;;
    esac
  fi
  if [[ ! -s "$path" ]]; then
    say "Baixando $name..."
    fetch "$url" "$path" || die "falha ao baixar $name de $url (sem internet? tente novamente)."
  fi
  if [[ "$kind" != plugin ]]; then
    echo "$expected_sha256  $path" | sha256sum -c --status || die "SHA-256 incorreto para $name; arquivo recusado."
  fi
  case "$kind" in
    appimage|runtime) validate_appimage_tool "$path" || die "$name não é um ELF x86_64 válido: $path" ;;
    plugin) validate_plugin "$path" || die "$name não passou na validação bash -n: $path" ;;
  esac
  chmod 0755 "$path"
}

# Versões imutáveis e hashes fixos para evitar executar downloads adulterados
# ou reutilizar caches corrompidos. O plugin GTK permanece preso a um commit
# Git imutável, mas seu upstream não publica um digest SHA-256 verificável.
LINUXDEPLOY_VERSION="1-alpha-20251107-1"
LINUXDEPLOY_SHA256="c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d"
APPIMAGETOOL_VERSION="1.9.1"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
APPIMAGE_RUNTIME_VERSION="20251108"
APPIMAGE_RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
GTK_PLUGIN_COMMIT="7a3fbc31a9e5075073ff8790f26effbac5f84453"
LINUXDEPLOY_FILE="linuxdeploy-$LINUXDEPLOY_VERSION-x86_64.AppImage"
APPIMAGETOOL_FILE="appimagetool-$APPIMAGETOOL_VERSION-x86_64.AppImage"
APPIMAGE_RUNTIME_FILE="runtime-$APPIMAGE_RUNTIME_VERSION-x86_64"
GTK_PLUGIN_FILE="linuxdeploy-plugin-gtk-$GTK_PLUGIN_COMMIT.sh"
get_tool "$APPIMAGETOOL_FILE" "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-x86_64.AppImage" appimage "$APPIMAGETOOL_SHA256"
get_tool "$APPIMAGE_RUNTIME_FILE" "https://github.com/AppImage/type2-runtime/releases/download/$APPIMAGE_RUNTIME_VERSION/runtime-x86_64" runtime "$APPIMAGE_RUNTIME_SHA256"
ln -sf "$TOOLS/$APPIMAGETOOL_FILE" "$TOOLS/appimagetool"
if [[ "$MODE" != thin ]]; then
  get_tool "$LINUXDEPLOY_FILE" "https://github.com/linuxdeploy/linuxdeploy/releases/download/$LINUXDEPLOY_VERSION/linuxdeploy-x86_64.AppImage" appimage "$LINUXDEPLOY_SHA256"
  # Commit imutável por HTTPS; sem digest oficial, valida-se o script mas não se afirma hash.
  get_tool "$GTK_PLUGIN_FILE" "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/$GTK_PLUGIN_COMMIT/linuxdeploy-plugin-gtk.sh" plugin
  ln -sf "$TOOLS/$LINUXDEPLOY_FILE" "$TOOLS/linuxdeploy"
  ln -sf "$TOOLS/$GTK_PLUGIN_FILE" "$TOOLS/linuxdeploy-plugin-gtk.sh"
fi
export PATH="$TOOLS:$PATH"

# ----------------------------------------------------------------- compilar
say "Compilando $NAME $VERSION (pasta fixa: $CARGO_TARGET_DIR)"
echo "    A primeira vez compila as dependências Rust da interface (alguns minutos). Depois fica rápido."
[[ -s Cargo.lock ]] || die "Cargo.lock ausente; este aplicativo exige dependências reproduzíveis."
cargo build --release --locked
BIN="$CARGO_TARGET_DIR/release/$NAME"
[[ -x "$BIN" ]] || die "o binário '$NAME' não foi gerado em $CARGO_TARGET_DIR/release/ (o nome do pacote deve ser igual ao do binário)."

# ----------------------------------------------------------------- AppDir
BUILD="$CACHE/build/$NAME"
APPDIR="$BUILD/AppDir"
rm -rf "$BUILD"; mkdir -p "$BUILD"

ICON_FILE=""
for cand in "data/$ICON_KEY.svg" "data/$ICON_KEY.png" data/*.svg data/*.png; do
  [[ -f "$cand" ]] && { ICON_FILE="$cand"; break; }
done
if [[ -z "$ICON_FILE" ]]; then
  # Sem ícone no projeto: gera um simples com o nome que o .desktop pede, para o AppImage nunca falhar por isso.
  ICON_FILE="$BUILD/$ICON_KEY.svg"
  cat > "$ICON_FILE" <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128"><rect width="128" height="128" rx="28" fill="#3584e4"/><path d="M40 90V38h12l24 34V38h12v52H76L52 56v34z" fill="#fff"/></svg>
SVG
  say "O projeto não tem ícone em data/; usei um provisório ($ICON_KEY.svg)."
fi
# O nome do arquivo do ícone TEM de ser igual ao Icon= do .desktop.
if [[ "$(basename "${ICON_FILE%.*}")" != "$ICON_KEY" ]]; then
  cp "$ICON_FILE" "$BUILD/$ICON_KEY.${ICON_FILE##*.}"
  ICON_FILE="$BUILD/$ICON_KEY.${ICON_FILE##*.}"
fi

LOG="$BUILD/linuxdeploy.log"
LD_CMD="${FRANK_LINUXDEPLOY:-linuxdeploy}"   # (variável de teste: aponte para um comando que falha)

write_metainfo() {   # metainfo correto (o do script antigo usava <n>, que não é AppStream válido)
  mkdir -p "$APPDIR/usr/share/metainfo"
  cat > "$APPDIR/usr/share/metainfo/$APP_ID.metainfo.xml" <<XML
<?xml version="1.0" encoding="UTF-8"?>
<component type="desktop-application">
  <id>$APP_ID</id>
  <name>$APP_TITLE</name>
  <summary>$APP_SUMMARY</summary>
  <metadata_license>CC0-1.0</metadata_license>
  <project_license>${LICENSE_ID:-GPL-3.0-or-later}</project_license>
  <launchable type="desktop-id">$APP_ID.desktop</launchable>
  <releases><release version="$VERSION"/></releases>
</component>
XML
}

build_bundle() {   # leva o GTK 4 junto (linuxdeploy + plugin GTK)
  say "Montando o AppDir completo (linuxdeploy + GTK 4)..."
  rm -rf "$APPDIR"
  "$LD_CMD" --appdir "$APPDIR" --executable "$BIN" --desktop-file "$DESKTOP" --icon-file "$ICON_FILE" --plugin gtk >"$LOG" 2>&1 || return 1
  # O plugin GTK força GTK_THEME=Adwaita:light. Em app libadwaita isso desliga o estilo moderno
  # (visual antigo) e ignora o tema escuro do sistema. Sem essa linha, o app segue o tema do usuário.
  sed -i '/^export GTK_THEME=/d' "$APPDIR"/apprun-hooks/linuxdeploy-plugin-gtk.sh 2>/dev/null || true
  write_metainfo
}

build_thin() {   # só o programa; usa o GTK 4 e a libadwaita do sistema
  say "Montando o AppDir fino (usa o GTK 4 do sistema)..."
  rm -rf "$APPDIR"
  mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications"
  cp "$BIN" "$APPDIR/usr/bin/$NAME"
  cp "$DESKTOP" "$APPDIR/$APP_ID.desktop"
  cp "$DESKTOP" "$APPDIR/usr/share/applications/$APP_ID.desktop"
  cp "$ICON_FILE" "$APPDIR/$(basename "$ICON_FILE")"
  ln -sf "$(basename "$ICON_FILE")" "$APPDIR/.DirIcon"
  case "${ICON_FILE##*.}" in
    svg)
      install -Dpm0644 "$ICON_FILE" "$APPDIR/usr/share/icons/hicolor/scalable/apps/$ICON_KEY.svg"
      ;;
    png)
      install -Dpm0644 "$ICON_FILE" "$APPDIR/usr/share/icons/hicolor/256x256/apps/$ICON_KEY.png"
      ;;
    *) die "formato de ícone não suportado para o AppImage: ${ICON_FILE##*.}" ;;
  esac
  cat > "$APPDIR/AppRun" <<RUN
#!/bin/sh
HERE="\$(dirname "\$(readlink -f "\$0")")"
BIN="\$HERE/usr/bin/$NAME"
# Este AppImage usa o GTK 4 e a libadwaita do sistema: avisa com clareza se faltarem.
if ! command -v ldd >/dev/null 2>&1; then
  echo "$APP_TITLE: não foi possível verificar as bibliotecas (ldd não encontrado)." >&2
  exit 1
fi
MISSING="\$(ldd "\$BIN" 2>/dev/null | grep 'not found' || true)"
if [ -n "\$MISSING" ]; then
  echo "$APP_TITLE: faltam bibliotecas neste sistema:" >&2
  echo "\$MISSING" >&2
  echo "Instale o GTK 4 e a libadwaita (1.5 ou mais nova) e tente de novo." >&2
  exit 1
fi
exec "\$BIN" "\$@"
RUN
  chmod +x "$APPDIR/AppRun"
  write_metainfo
}

case "$MODE" in
  thin) build_thin ;;
  bundle)
    MODE=completo; build_bundle || { tail -n 25 "$LOG" >&2; die "o linuxdeploy falhou (log completo: $LOG). Tente --thin, que não usa o linuxdeploy." ;} ;;
  auto)
    if build_bundle; then MODE=completo; else
      echo >&2; echo "AVISO: o empacotamento completo falhou. Fim do log ($LOG):" >&2
      tail -n 15 "$LOG" >&2
      echo >&2; say "Fazendo o AppImage FINO (usa o GTK 4 do sistema, sem linuxdeploy)..."
      MODE=thin; build_thin
    fi ;;
  *) die "modo desconhecido: $MODE" ;;
esac

# ----------------------------------------------------------------- AppImage
OUT="${OUTPUT:-$MODULE/dist/$NAME-$VERSION-x86_64.AppImage}"
mkdir -p "$(dirname "$OUT")"
say "Gerando o AppImage..."
appimagetool --runtime-file "$TOOLS/$APPIMAGE_RUNTIME_FILE" --no-appstream "$APPDIR" "$OUT" >"$BUILD/appimagetool.log" 2>&1 \
  || { tail -20 "$BUILD/appimagetool.log" >&2; die "o appimagetool falhou (log: $BUILD/appimagetool.log)."; }
chmod +x "$OUT"

echo
echo "Pronto ($MODE): $OUT ($(du -h "$OUT" | cut -f1))"
[[ "$MODE" == thin ]] && echo "AppImage fino: usa o GTK 4 e a libadwaita do sistema (os mesmos que você usou para compilar)."
echo "Se ao abrir aparecer erro de 'libfuse.so.2': instale fuse-libs (Fedora) ou libfuse2 (Ubuntu), ou rode com --appimage-extract-and-run."
if [[ -f install-appimage-helper.sh ]]; then
  echo "Este módulo tem operações administrativas: rode uma vez ./install-appimage-helper.sh"
fi
