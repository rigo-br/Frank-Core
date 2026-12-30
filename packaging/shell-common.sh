#!/usr/bin/env bash
# Helpers comuns para scripts de build: preservam diagnóstico e não abrem terminais.

# Builds are commonly launched by a file manager or a terminal with an incomplete
# locale environment. Keep subprocess output UTF-8; preserve the user's locale when
# it is already UTF-8, otherwise use the portable C.UTF-8 locale where available.
frank_ensure_utf8_locale() {
    local charmap
    charmap="$(locale charmap 2>/dev/null || true)"
    case "${charmap^^}" in
        UTF-8|UTF8) return 0 ;;
    esac

    if LC_ALL=C.UTF-8 locale charmap >/dev/null 2>&1; then
        export LC_ALL=C.UTF-8
    elif LC_ALL=C.utf8 locale charmap >/dev/null 2>&1; then
        export LC_ALL=C.utf8
    else
        # ASCII-only fallback avoids mojibake in external command output.
        export LC_ALL=C
    fi
}

frank_ensure_utf8_locale

# Rustup installs cargo/rustc in CARGO_HOME/bin (normally ~/.cargo/bin).
# Keep the same lookup behavior in run.sh, AppImage, DEB and RPM builders.
frank_add_rustup_path() {
    local cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
    [[ -d "$cargo_bin" ]] || return 0
    case ":$PATH:" in
        *":$cargo_bin:"*) ;;
        *) PATH="$cargo_bin:$PATH"; export PATH ;;
    esac
}

# Prefer native DNF5 when present (Fedora 41+), retaining dnf as fallback.
frank_detect_dnf() {
    if command -v dnf5 >/dev/null 2>&1; then
        printf '%s\n' dnf5
    elif command -v dnf >/dev/null 2>&1; then
        printf '%s\n' dnf
    fi
}

# Build scripts register temporary paths here so failure traps also clean up
# intermediate work without touching the last successfully generated packages.
FRANK_CLEANUP_PATHS=()
frank_register_cleanup_path() {
    [[ -n "${1:-}" ]] && FRANK_CLEANUP_PATHS+=("$1")
}

frank_add_rustup_path

frank__capture_error() {
    FRANK_LAST_ERROR_STATUS="$1"
    FRANK_LAST_ERROR_LINE="$2"
    FRANK_LAST_ERROR_COMMAND="$3"
    return 0
}

frank__finish_script() {
    local status="$1"
    trap - EXIT ERR

    local cleanup_path
    for cleanup_path in "${FRANK_CLEANUP_PATHS[@]}"; do
        rm -rf -- "$cleanup_path" 2>/dev/null || true
    done

    if (( status != 0 )); then
        printf '\n[Frank Core] %s terminou com erro (código %d).\n' \
            "${FRANK_SCRIPT_LABEL:-Script}" "$status" >&2

        if [[ -n "${FRANK_LAST_ERROR_LINE:-}" ]]; then
            printf 'Linha: %s\n' "$FRANK_LAST_ERROR_LINE" >&2
        fi
        if [[ -n "${FRANK_LAST_ERROR_COMMAND:-}" ]]; then
            printf 'Comando: %s\n' "${FRANK_LAST_ERROR_COMMAND:0:300}" >&2
        fi
        if [[ -n "${FRANK_BUILD_LOG:-}" ]]; then
            printf 'Log completo: %s\n' "$FRANK_BUILD_LOG" >&2
        fi

        # O script continua usando o terminal que o iniciou. Não chama
        # gnome-terminal, Ptyxis ou qualquer outro emulador de terminal.
        if [[ "${FRANK_KEEP_TERMINAL_OPEN:-0}" == 1 && -t 0 && "${FRANK_NO_PAUSE:-0}" != 1 ]]; then
            printf '\nPressione Enter para fechar esta janela...' >&2
            IFS= read -r _ || true
        fi
    fi

    exit "$status"
}

frank_enable_error_handling() {
    FRANK_SCRIPT_LABEL="${1:-Frank Core}"
    trap 'frank__capture_error "$?" "$LINENO" "$BASH_COMMAND"' ERR
    trap 'frank__finish_script "$?"' EXIT
}
