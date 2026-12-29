# BC250 Native Sleep

Native ACPI S3 sleep, S4 hibernation, Quick Pause and USB wake support for the AMD BC-250 on Linux.

Out of the box the BC-250 does not advertise ACPI S3, hangs on resume if the firmware and southbridge are left at their defaults, and leaves USB ports unpowered on shutdown. `bc250-native-sleep` pairs a single zero-dependency Rust binary with two DKMS C kernel modules (`bc250_pm` and `gfxcsb`) so suspending from your desktop, Steam or `systemctl suspend` works reliably across standard and immutable Linux distributions.

<p align="center">
  <a href="README.md"><img src="https://img.shields.io/badge/English-238636?style=for-the-badge" alt="Read in English"></a>
  <a href="docs/readmes/README.es.md"><img src="https://img.shields.io/badge/Espa%C3%B1ol-1f6feb?style=for-the-badge" alt="Leer en español"></a>
  <a href="docs/readmes/README.pt-BR.md"><img src="https://img.shields.io/badge/Portugu%C3%AAs-8250df?style=for-the-badge" alt="Ler em português"></a>
  <a href="docs/readmes/README.ru.md"><img src="https://img.shields.io/badge/%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9-bb2f7b?style=for-the-badge" alt="Читать на русском"></a>
  <a href="docs/readmes/README.uk.md"><img src="https://img.shields.io/badge/%D0%A3%D0%BA%D1%80%D0%B0%D1%97%D0%BD%D1%81%D1%8C%D0%BA%D0%B0-0969da?style=for-the-badge" alt="Читати українською"></a>
  <a href="docs/readmes/README.de.md"><img src="https://img.shields.io/badge/Deutsch-57606a?style=for-the-badge" alt="Auf Deutsch lesen"></a>
  <a href="docs/readmes/README.fr.md"><img src="https://img.shields.io/badge/Fran%C3%A7ais-c9510c?style=for-the-badge" alt="Lire en français"></a>
  <a href="docs/readmes/README.pl.md"><img src="https://img.shields.io/badge/Polski-0a7d6c?style=for-the-badge" alt="Czytaj po polsku"></a>
  <a href="docs/readmes/README.zh-CN.md"><img src="https://img.shields.io/badge/%E4%B8%AD%E6%96%87-9a6700?style=for-the-badge" alt="阅读中文说明"></a>
  <a href="docs/readmes/README.ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-0550ae?style=for-the-badge" alt="日本語で読む"></a>
</p>

<p align="center">
  <a href="https://ko-fi.com/movacx"><img src="https://img.shields.io/badge/Ko--fi-Donate-ff5e5b?style=for-the-badge&logo=kofi&logoColor=white" alt="Donate on Ko-fi"></a>
</p>

## Sleep modes

| Mode | What it does | Wake-up time | 8 unlocked cores |
| --- | --- | --- | --- |
| **ACPI S3 (`s3`)** | True deep sleep with southbridge/FCH restore and USB wake on blue ports | ~15 s | Firmware brings back 6 stock cores |
| **Hibernation (`hibernate`)** | S4 suspend-to-disk wired into `systemd-hibernate.service` (`platform` or `shutdown` disk mode) | Boot time | Keeps all 8 cores |
| **Quick Pause (`pause`)** | Fast low-power pause without tearing down the kernel or display session | Instant | Keeps all 8 cores |

## What it does

- **ACPI S3 table (`SSDT-S3`):** Generates an uncompressed `newc` CPIO early-initrd image (`/boot/bc250-s3.cpio`) in pure Rust and wires it into your initramfs or bootloader so the kernel exposes `deep` (`S3`).
- **BIOS `CPU DC BTC` (`P3.*`):** Reads and patches `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) via `efivarfs`, keeps an atomic backup in `/var/lib/bc250-native-sleep/bios-before.bin`, and restores the original bytes on `uninstall`.
- **Southbridge & hardware watchdog (`bc250_pm`):** Saves and restores FCH interrupt routing and power-management registers across S3 (`fch=1`), arms USB wake event `0x0b` (`gpe=11`), disarms `/dev/watchdog` via Magic Close (`'V'`) as soon as the kernel returns, and configures module auto-loading at boot.
- **GPU & desktop session:** Probes `amdgpu` (`gfx_v10_0_cp_gfx_start`) directly in Rust. Modern kernels that submit clear-state on every start keep your desktop session alive across S3; older Valve/SteamOS kernels load `gfxcsb` at the detected struct offset, with an optional `force-unbind` fallback.
- **Hibernation & Quick Pause:** Wires `systemd-hibernate.service` alongside `systemd-suspend.service` with configurable `hibernate-mode` (`platform` or `shutdown`), and provides `pause` / `wake` for instant low-power pausing.
- **Per-board CPU handling:** Detects unlocked spare cores via `topology/core_id` and records any threads that fail to wake in `/var/lib/bc250-native-sleep/s3-dead-cpus` so subsequent S3 cycles pre-offline them instead of hitting 10-second kernel timeouts per thread.
- **USB wake on power-off:** Optional `shutdown wake` mode routes `systemd-poweroff` through a transient `zram` S4 path so a keyboard, mouse or controller on a blue USB port can power the board back on.
- **Status API & Decky support:** `bc250-native-sleep status --json` exposes board, BIOS, platform, S3/hibernation readiness and module state for BC250 Control Center. A standalone Decky plugin is also included under `decky-plugin/`.

## Supported distributions

| Family | Package manager | Initramfs | Bootloader |
| --- | --- | --- | --- |
| **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** | `pacman` (DKMS) | `mkinitcpio` | `GRUB2`, `systemd-boot`, `Limine` |
| **Fedora, Nobara** | `dnf` (DKMS) | `dracut` | `systemd-boot`, `GRUB2` |
| **Ubuntu, Linux Mint, Pop!_OS, Zorin** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Debian, Devuan, LMDE** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Bazzite / Fedora Atomic, SteamOS** | Image / `rpm-ostree` | `rpm-ostree` / `dracut` | `GRUB2` |

`rustc` and `cargo` are required to build from source. There are no external crates, so the build works completely offline.

## Building and installation

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
```

Reboot once after installing so the kernel loads `bc250-s3.cpio`, `nvme.poll_queues=1`, `bc250_pm` and the `CPU DC BTC` setting:

```bash
sudo reboot
```

Check that S3, hibernation and modules are ready after the reboot:

```bash
bc250-native-sleep status
```

## Usage

| Command | Description |
| --- | --- |
| `bc250-native-sleep status [--json]` | Show hardware, platform, S3/hibernation readiness and module state |
| `sudo bc250-native-sleep mode [s3\|hibernate\|pause]` | Show or switch the default sleep mode used by `systemctl suspend` |
| `sudo bc250-native-sleep hibernate-mode [platform\|shutdown]` | Show or switch the ACPI disk mode used for S4 hibernation |
| `sudo bc250-native-sleep shutdown [default\|wake]` | Toggle USB/gamepad power-on from shutdown |
| `sudo bc250-native-sleep pause` / `wake` | Enter or exit Quick Pause directly |
| `sudo bc250-native-sleep hibernate` | Enter S4 hibernation directly (or use `systemctl hibernate`) |
| `systemctl suspend` | Enter the configured sleep mode (or use your desktop's Suspend button) |
| `sudo bc250-native-sleep uninstall` | Remove systemd hooks, DKMS modules, boot entries and restore the BIOS backup |

## Hardware notes

- **Blue USB ports:** Only the blue USB 3.x ports keep wake routing active in S3 and `shutdown wake`. Use a blue port for the keyboard, mouse or wireless dongle you want to wake the board with.
- **3-minute S3 cooldown:** Entering a second S3 sleep within ~2–3 minutes of waking from a previous S3 can hang inside the BC-250 UEFI firmware. `bc250-native-sleep` enforces a 180-second cooldown after each wake-up to prevent that hang.
- **Core count after S3:** The firmware only brings its 6 factory cores back on S3 resume (hibernate and Quick Pause keep all 8). Any thread that fails to wake on your specific board is saved in `/var/lib/bc250-native-sleep/s3-dead-cpus` and pre-offlined on future sleeps.
- **Firmware hang recovery:** If the firmware ever hangs with no video and no fans, unplug AC power for 15–30 seconds to drain standby power. `bc250-native-sleep-boot.service` restores the BIOS `CPU DC BTC` setting on the next boot.

## Credits and license

Based on the hardware reverse engineering, ACPI `SSDT-S3` table and GPL-2.0 kernel modules (`bc250_pm.c`, `gfxcsb.c`) from [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep).

Licensed under the **GNU General Public License v2.0 only** (`GPL-2.0-only`). See [LICENSE](LICENSE) and [LICENSES/GPL-2.0](LICENSES/GPL-2.0).

## BC250 Control Center integration

This tool is integrated into **BC250 Control Center → Additional settings → Compatibility → System** and exposed in the **Decky Quick Access** plugin under **Sleep**.

- **Typical S3 wake-up time:** approximately **15 seconds** from pressing a key on a blue USB port until your display session returns.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Project structure

```text
bc250-native-sleep/
├── acpi/                 # ACPI SSDT-S3 table (.dsl / .aml)
├── decky-plugin/         # Standalone Decky Loader plugin for Game Mode
├── docs/readmes/         # Multilingual documentation
├── kernel/
│   ├── bc250_pm/         # Southbridge FCH, GPE wake & watchdog DKMS module
│   └── gfxcsb/           # Clear-state DKMS helper for older amdgpu kernels
├── src/
│   ├── controller/       # CLI command dispatcher
│   ├── model/            # Domain models, modes & status DTOs
│   ├── repository/       # ACPI CPIO, efivars, CPU topology, kmod & platform detection
│   ├── service/          # Boot preflight, S3/hibernate, Quick Pause, USB power-off & installer
│   ├── view/             # Human-readable & JSON status formatting
│   └── main.rs
└── systemd/              # Boot service & suspend/hibernate/poweroff drop-ins
```
