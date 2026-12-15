# SysJavi

Monitor de sistema de escritorio para Linux, escrito en Rust con [eframe/egui](https://github.com/emilk/egui).

Muestra en tiempo real el estado de CPU, RAM, disco y red, con una interfaz gráfica ligera inspirada en paneles tácticos.

![SysJavi](https://img.shields.io/badge/plataforma-Linux-informational) ![Rust](https://img.shields.io/badge/Rust-2021_edition-orange) ![Licencia](https://img.shields.io/badge/licencia-no_comercial-lightgrey)

## Características

- **CPU**: uso global, historial y carga por núcleo/proceso.
- **RAM**: uso actual, historial y procesos que más memoria consumen.
- **Disco**: espacio usado/disponible y desglose por carpetas del directorio personal (tamaño real en disco).
- **Red**: velocidad de descarga/subida en tiempo real e historial.
- **GPU**: panel visual con indicador estimado (no lee sensores de la GPU).
- Interfaz con tema claro/oscuro, gráficos históricos y navegación por teclado/ratón.
- Actualización en segundo plano y escaneo reactivo de carpetas (con `notify`).

## Requisitos

- Linux
- [Rust](https://rustup.rs/) (cargo)
- Dependencias de compilación para `eframe` (X11/fontconfig), por ejemplo:

```bash
# Arch
sudo pacman -S --needed fontconfig libxkbcommon pkgconf

# Debian/Ubuntu
sudo apt-get install -y pkg-config libfontconfig1-dev libxkbcommon-x11-dev

# Fedora
sudo dnf install -y pkgconf-pkg-config fontconfig-devel libxkbcommon-x11-devel
```

## Instalación

```bash
git clone https://github.com/JaviMGG/sysJavi.git
cd sysJavi
./install.sh
```

El instalador compila en modo release e instala:

- Binario: `~/.local/bin/sysjavi`
- Acceso directo: `~/.local/share/applications/sysjavi.desktop`
- Icono: `~/.local/share/icons/hicolor/256x256/apps/sysjavi.svg`

Si `~/.local/bin` no está en tu `PATH`, añádelo:

```bash
export PATH="$HOME/.local/bin:$PATH"
```

## Uso

Lanza la aplicación desde el menú como **SysJavi** o ejecuta:

```bash
sysjavi
```

## Desinstalación

```bash
./install.sh --uninstall
```

## Compilación manual

```bash
cargo build --release
./target/release/sysjavi
```

## Tecnologías

- [eframe / egui](https://github.com/emilk/egui) — interfaz gráfica
- [sysinfo](https://crates.io/crates/sysinfo) — métricas del sistema
- [notify](https://crates.io/crates/notify) — vigilancia de cambios en disco
- [chrono](https://crates.io/crates/chrono) — fecha y hora

## Licencia

Uso no comercial: puedes usar y compartir este software gratuitamente, pero no venderlo ni usarlo con fines comerciales. Consulta [LICENSE](LICENSE) para los términos completos.
