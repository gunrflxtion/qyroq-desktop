# Local development environment

Baseline recorded on December 12, 2026 in the `Qyroq desktop` project directory.

| Component | Observation |
| --- | --- |
| System | Linux Mint 22.3 Zena, Ubuntu Noble base, x86_64 |
| Rust | rustc 1.99.1 and cargo 1.99.1 at the initial inspection |
| Native compiler | cc, ar, and make available |
| Early runtime | System GTK4, Libadwaita, and SQLite available |
| Initial headers | gtk4.pc, libadwaita-1.pc, and sqlite3.pc missing |
| Local SDK | GTK 4.14.5, Libadwaita 1.5.0, and SQLite 3.45.1 from configured apt repositories |
| Desktop | X11, DISPLAY=:0.0 |
| Packaging | dpkg-deb and desktop-file-validate available |
| GUI testing | Xvfb and xdotool extracted to the SDK. Python and Pillow available. |
| Clean installation | Docker with Ubuntu 24.04 as the package test target |
| Permissions | The development process had no-new-privileges. Host installation used PackageKit. |

The SDK is in `.cache/sdk`, downloaded archives are in `.cache/debs`, and
pkg-config uses aliases under `~/.cache/qyroq-sdk/`. SDK preparation extracted
packages locally without changing host packages. Credentials were kept outside
source, scripts, documentation, and packages.

Automated GUI tests use a separate X server and minimal D-Bus session. The
initial test bus activated host portals that waited for a reply and distorted
startup measurements. The real desktop is validated separately.

## Native migration on December 13, 2026

The v0.3 interface uses Iced/wgpu, Taffy, and cosmic-text. The local SDK still
provides SQLite development files. The tested GPU was an NVIDIA GTX 750 Ti
with driver 580.196.07 and Vulkan. Driver size is outside the package size.
Clean-install dependencies were cached without modifying host packages. Host
installation used PackageKit and retained the existing data directory.
