# bc250-native-sleep

Нативна підтримка сну ACPI S3, гібернації та пробудження через USB для AMD BC-250 у Linux.

З коробки BC-250 не оголошує ACPI S3, зависає під час виходу зі сну зі стандартними налаштуваннями прошивки та південного моста, а після вимкнення знеструмлює USB-порти. `bc250-native-sleep` поєднує єдиний бінарний файл на Rust без зовнішніх залежностей та два модулі ядра C під DKMS (`bc250_pm` і `gfxcsb`).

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

## Основні можливості

- **Таблиця ACPI S3 (`SSDT-S3`):** Генерує `/boot/bc250-s3.cpio` на чистому Rust і підключає його до initramfs або завантажувача.
- **BIOS `CPU DC BTC` (`P3.*`):** Патчить `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) через `efivarfs`, зберігає резервну копію в `/var/lib/bc250-native-sleep/bios-before.bin` і відновлює її при `uninstall`.
- **Південний міст та watchdog (`bc250_pm`):** Відновлює стан FCH після S3 (`fch=1`), вмикає пробудження USB `0x0b` (`gpe=11`) і вимикає `/dev/watchdog` через Magic Close (`'V'`).
- **Адаптивне керування ядрами:** Зберігає потоки, що не відповідають після S3, у `/var/lib/bc250-native-sleep/s3-dead-cpus` для вимкнення перед наступним сном.
- **Пробудження по USB після вимкнення:** Режим `shutdown wake` через `zram` + S4.

## Підтримувані дистрибутиви

- **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** (`pacman` / DKMS, `mkinitcpio`, `GRUB2`, `systemd-boot`, `Limine`)
- **Fedora, Nobara** (`dnf` / DKMS, `dracut`, `systemd-boot`, `GRUB2`)
- **Ubuntu, Linux Mint, Pop!_OS, Zorin, Debian, Devuan, LMDE** (`apt` / DKMS, `initramfs-tools`, `GRUB2`, `systemd-boot`)
- **Bazzite / Fedora Atomic, SteamOS**

## Збірка та встановлення

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## Примітки щодо обладнання

- Для пробудження використовуйте **сині порти USB 3.x**.
- Затримка **180 секунд** після пробудження запобігає зависанню прошивки UEFI при повторному S3 поспіль.

## Ліцензія

Базується на [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep). Ліцензія **GPL-2.0-only** ([LICENSE](../../LICENSE)).

## Інтеграція з BC250 Control Center

Інструмент інтегровано в **BC250 Control Center → Додаткові налаштування → Сумісність → Система**.

- **Типовий час пробудження (S3):** приблизно **15 секунд** до повернення зображення.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Структура проєкту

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
