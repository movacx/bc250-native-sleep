# bc250-native-sleep

Prise en charge native de la veille ACPI S3, de l'hibernation et du réveil USB pour l'AMD BC-250 sous Linux.

Par défaut, la carte BC-250 n'expose pas ACPI S3, se fige à la reprise avec les réglages d'origine du firmware et du southbridge, et coupe l'alimentation USB à l'arrêt. `bc250-native-sleep` associe un binaire Rust autonome sans dépendances externes à deux modules noyau C sous DKMS (`bc250_pm` et `gfxcsb`).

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

## Fonctionnalités

- **Table ACPI S3 (`SSDT-S3`) :** Génère `/boot/bc250-s3.cpio` en Rust pur et l'intègre à votre initramfs ou chargeur d'amorçage.
- **BIOS `CPU DC BTC` (`P3.*`) :** Applique le correctif `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) via `efivarfs`, sauvegarde les octets d'origine et les restaure lors de `uninstall`.
- **Southbridge & watchdog (`bc250_pm`) :** Sauvegarde et restaure l'état FCH (`fch=1`), active le réveil USB `0x0b` (`gpe=11`) et désarme `/dev/watchdog` via Magic Close (`'V'`).
- **Gestion adaptative des cœurs :** Enregistre les threads muets après S3 dans `/var/lib/bc250-native-sleep/s3-dead-cpus` pour éviter les délais de 10 s par thread.
- **Réveil USB à l'arrêt :** Mode optionnel `shutdown wake` via `zram` + S4.

## Distributions prises en charge

- **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** (`pacman` / DKMS, `mkinitcpio`, `GRUB2`, `systemd-boot`, `Limine`)
- **Fedora, Nobara** (`dnf` / DKMS, `dracut`, `systemd-boot`, `GRUB2`)
- **Ubuntu, Linux Mint, Pop!_OS, Zorin, Debian, Devuan, LMDE** (`apt` / DKMS, `initramfs-tools`, `GRUB2`, `systemd-boot`)
- **Bazzite / Fedora Atomic, SteamOS**

## Compilation et installation

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## Notes matérielles

- Utilisez les **ports USB bleus (USB 3.x)** pour le réveil par clavier, souris ou manette.
- Un **délai de refroidissement de 180 secondes** après chaque réveil évite le blocage du firmware UEFI lors de veilles S3 consécutives.

## Licence

Basé sur [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep). Licence **GPL-2.0-only** ([LICENSE](../../LICENSE)).

## Intégration dans BC250 Control Center

Cet outil est intégré dans **BC250 Control Center → Paramètres supplémentaires → Compatibilité → Système**.

- **Temps de réveil typique (S3) :** environ **15 secondes** jusqu'au retour de l'affichage.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Structure du projet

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
