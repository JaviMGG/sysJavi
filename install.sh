#!/usr/bin/env bash
# ─────────────────────────────────────────────────────────────────────────────
# SysJavi · instalador
# Uso: ./install.sh            → instala la app en el sistema (usuario)
#      ./install.sh --uninstall → elimina binario y acceso directo
# ─────────────────────────────────────────────────────────────────────────────
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APPS_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/512x512/apps"
APP_NAME="sysjavi"
DESKTOP_FILE="$APPS_DIR/sysjavi.desktop"
ICON_FILE="$ICON_DIR/sysjavi.png"
OLD_ICON_FILE="$HOME/.local/share/icons/hicolor/256x256/apps/sysjavi.svg"  # icono de versiones anteriores

BOLD=$'\033[1m'; DIM=$'\033[2m'; ACCENT=$'\033[36m'; OK=$'\033[32m'; WARN=$'\033[33m'; ERR=$'\033[31m'; RESET=$'\033[0m'
info() { echo "${ACCENT}▸${RESET} $*"; }
ok()   { echo "${OK}✔${RESET} $*"; }
warn() { echo "${WARN}!${RESET} $*"; }
die()  { echo "${ERR}✘${RESET} $*" >&2; exit 1; }
ask()  { local r; read -rp "$1 [s/N] " r || true; [[ "$r" =~ ^[sSyY] ]]; }

echo
echo "${BOLD}  SysJavi${RESET} ${DIM}· monitor del sistema${RESET}"
echo

# ── desinstalación ───────────────────────────────────────────────────────────
if [[ "${1:-}" == "--uninstall" ]]; then
    info "Desinstalando SysJavi…"
    pkill -x "$APP_NAME" 2>/dev/null || true
    rm -f "$BIN_DIR/$APP_NAME" "$DESKTOP_FILE" "$ICON_FILE" "$OLD_ICON_FILE"
    # limpiar icono antiguo png si existiera
    rm -f "$ICON_DIR/sysjavi.png"
    command -v update-desktop-database >/dev/null && update-desktop-database "$APPS_DIR" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
    ok "SysJavi desinstalado."
    exit 0
fi

# ── requisitos ───────────────────────────────────────────────────────────────
command -v cargo >/dev/null || die "Falta Rust/cargo. Instálalo desde https://rustup.rs"

if command -v pkg-config >/dev/null; then
    missing=0
    for lib in fontconfig xkbcommon-x11; do
        pkg-config --exists "$lib" 2>/dev/null || missing=1
    done
    if [[ $missing -ne 0 ]]; then
        warn "Pueden faltar dependencias de compilación (fontconfig, libxkbcommon)."
        cmd=""
        if command -v pacman >/dev/null; then
            cmd="sudo pacman -S --needed fontconfig libxkbcommon pkgconf"
        elif command -v apt-get >/dev/null; then
            cmd="sudo apt-get install -y pkg-config libfontconfig1-dev libxkbcommon-x11-dev"
        elif command -v dnf >/dev/null; then
            cmd="sudo dnf install -y pkgconf-pkg-config fontconfig-devel libxkbcommon-x11-devel"
        fi
        if [[ -n "$cmd" ]] && ask "¿Instalarlas ahora? ($cmd)"; then
            eval "$cmd"
        else
            warn "Continuando de todos modos (si ya compiló antes, puede funcionar)."
        fi
    fi
fi

ok "Rust $(cargo --version | cut -d' ' -f2)"

# ── compilación ──────────────────────────────────────────────────────────────
info "Compilando SysJavi (release, puede tardar un poco la primera vez)…"
(cd "$ROOT" && cargo build --release -p sysjavi)
ok "Compilación completada"

# ── instalación ──────────────────────────────────────────────────────────────
mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICON_DIR"

cp "$ROOT/target/release/sysjavi" "$BIN_DIR/$APP_NAME.new"
mv -f "$BIN_DIR/$APP_NAME.new" "$BIN_DIR/$APP_NAME"
chmod +x "$BIN_DIR/$APP_NAME"
ok "Binario instalado: $BIN_DIR/$APP_NAME"

# logo real (assets/icon); quita el SVG de versiones anteriores
rm -f "$OLD_ICON_FILE"
cp "$ROOT/assets/icon/sysjavi.png" "$ICON_FILE"
ok "Icono instalado: $ICON_FILE"

cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=SysJavi
GenericName=Monitor del sistema
Comment=Monitor de CPU, RAM, GPU, disco y red con interfaz gráfica
Exec=$BIN_DIR/$APP_NAME
Icon=sysjavi
Terminal=false
Categories=System;Monitor;Utility;
Keywords=sistema;monitor;cpu;ram;gpu;disco;red;rendimiento;
StartupNotify=true
EOF
ok "Acceso directo creado: $DESKTOP_FILE"

command -v update-desktop-database >/dev/null && update-desktop-database "$APPS_DIR" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

# ── PATH ─────────────────────────────────────────────────────────────────────
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) warn "$BIN_DIR no está en tu PATH. Añade esto a tu shell:" 
       echo "   ${DIM}export PATH=\"\$HOME/.local/bin:\$PATH\"${RESET}" ;;
esac

echo
ok "SysJavi instalado. Búscalo en tu lanzador como «SysJavi»."
echo "   ${DIM}Binario: $BIN_DIR/$APP_NAME${RESET}"

if ask "¿Abrir SysJavi ahora?"; then
    nohup "$BIN_DIR/$APP_NAME" >/dev/null 2>&1 &
    disown || true
    ok "SysJavi abierto"
fi
