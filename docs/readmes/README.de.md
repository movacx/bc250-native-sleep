# bc250-native-sleep

Nativer ACPI-S3-Standby, Ruhezustand und USB-Aufwecken für das AMD BC-250 unter Linux.

Standardmäßig meldet das BC-250 kein ACPI S3, hängt beim Aufwachen durch Firmware- und Southbridge-Standardwerte und schaltet USB-Ports beim Herunterfahren ab. `bc250-native-sleep` kombiniert eine einzelne Rust-Binary ohne externe Crates mit zwei DKMS-Kernelmodulen (`bc250_pm` und `gfxcsb`).

<p align="center">
  <a href="../../README.md"><img src="https://img.shields.io/badge/English-238636?style=for-the-badge" alt="Read in English"></a>
  <a href="README.es.md"><img src="https://img.shields.io/badge/Espa%C3%B1ol-1f6feb?style=for-the-badge" alt="Leer en español"></a>
  <a href="README.pt-BR.md"><img src="https://img.shields.io/badge/Portugu%C3%AAs-8250df?style=for-the-badge" alt="Ler em português"></a>
  <a href="README.ru.md"><img src="https://img.shields.io/badge/%D0%A0%D1%83%D1%81%D1%81%D0%BA%D0%B8%D0%B9-bb2f7b?style=for-the-badge" alt="Читать на русском"></a>
  <a href="README.uk.md"><img src="https://img.shields.io/badge/%D0%A3%D0%BA%D1%80%D0%B0%D1%97%D0%BD%D1%81%D1%8C%D0%BA%D0%B0-0969da?style=for-the-badge" alt="Читати українською"></a>
  <a href="README.de.md"><img src="https://img.shields.io/badge/Deutsch-57606a?style=for-the-badge" alt="Auf Deutsch lesen"></a>
  <a href="README.fr.md"><img src="https://img.shields.io/badge/Fran%C3%A7ais-c9510c?style=for-the-badge" alt="Lire en français"></a>
  <a href="README.pl.md"><img src="https://img.shields.io/badge/Polski-0a7d6c?style=for-the-badge" alt="Czytaj po polsku"></a>
  <a href="README.zh-CN.md"><img src="https://img.shields.io/badge/%E4%B8%AD%E6%96%87-9a6700?style=for-the-badge" alt="阅读中文说明"></a>
  <a href="README.ja.md"><img src="https://img.shields.io/badge/%E6%97%A5%E6%9C%AC%E8%AA%9E-0550ae?style=for-the-badge" alt="日本語で読む"></a>
</p>

<p align="center">
  <a href="https://ko-fi.com/movacx"><img src="https://img.shields.io/badge/Ko--fi-Donate-ff5e5b?style=for-the-badge&logo=kofi&logoColor=white" alt="Donate on Ko-fi"></a>
</p>

## Funktionen

- **ACPI-S3-Tabelle (`SSDT-S3`):** Erstellt `/boot/bc250-s3.cpio` direkt in Rust und bindet es in Initramfs oder Bootloader ein.
- **BIOS `CPU DC BTC` (`P3.*`):** Patcht `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) über `efivarfs`, sichert die Originalbytes in `/var/lib/bc250-native-sleep/bios-before.bin` und stellt sie bei `uninstall` wieder her.
- **Southbridge & Watchdog (`bc250_pm`):** Sichert FCH-Register über S3 (`fch=1`), aktiviert USB-Wake `0x0b` (`gpe=11`) und stoppt `/dev/watchdog` per Magic Close (`'V'`).
- **Adaptive Kernverwaltung:** Speichert nach S3 nicht antwortende Threads in `/var/lib/bc250-native-sleep/s3-dead-cpus`, um 10-Sekunden-Timeouts bei künftigen Schlafzyklen zu vermeiden.
- **USB-Wake beim Herunterfahren:** Optionaler Modus `shutdown wake` über `zram` + S4.

## Unterstützte Distributionen

- **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** (`pacman` / DKMS, `mkinitcpio`, `GRUB2`, `systemd-boot`, `Limine`)
- **Fedora, Nobara** (`dnf` / DKMS, `dracut`, `systemd-boot`, `GRUB2`)
- **Ubuntu, Linux Mint, Pop!_OS, Zorin, Debian, Devuan, LMDE** (`apt` / DKMS, `initramfs-tools`, `GRUB2`, `systemd-boot`)
- **Bazzite / Fedora Atomic, SteamOS**

## Build und Installation

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## Hardware-Hinweise

- Verwende die **blauen USB-3.x-Ports** für Tastatur, Maus oder Funk-Dongle zum Aufwecken.
- Eine **180-Sekunden-Abkühlzeit** nach dem Aufwachen verhindert UEFI-Firmware-Hänger bei direkt aufeinanderfolgendem S3.

## Lizenz

Basiert auf [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep). Lizenziert unter **GPL-2.0-only** ([LICENSE](../../LICENSE)).

## Integration in BC250 Control Center

Dieses Werkzeug ist in **BC250 Control Center → Erweiterte Einstellungen → Kompatibilität → System** integriert.

- **Typische Aufwachzeit (S3):** etwa **15 Sekunden**, bis die Anzeige wieder erscheint.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Projektstruktur

```text
bc250-native-sleep/
├── acpi/                 # ACPI SSDT-S3 table (.dsl / .aml)
├── docs/readmes/         # Multilingual documentation
├── kernel/
│   ├── bc250_pm/         # Southbridge FCH, GPE wake & watchdog DKMS module
│   └── gfxcsb/           # Clear-state DKMS helper for older amdgpu kernels
├── src/
│   ├── controller/       # CLI command dispatcher
│   ├── model/            # Domain models, modes & status DTOs
│   ├── repository/       # ACPI CPIO, efivars, CPU topology, kmod & platform detection
│   ├── service/          # Boot preflight, S3/hibernate, USB power-off & installer
│   ├── view/             # Human-readable & JSON status formatting
│   └── main.rs
└── systemd/              # Boot service & suspend/poweroff drop-ins
```
