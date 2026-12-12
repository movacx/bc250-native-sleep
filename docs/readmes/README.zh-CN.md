# bc250-native-sleep

适用于 AMD BC-250 Linux 系统的原生 ACPI S3 睡眠、休眠与 USB 唤醒支持。

BC-250 出厂固件默认不提供 ACPI S3，若不修复固件与南桥状态会在唤醒时死机，且关机后 USB 端口断电。`bc250-native-sleep` 将零外部依赖的 Rust 单文件程序与两个 DKMS C 内核模块（`bc250_pm` 与 `gfxcsb`）结合，使桌面环境、Steam 或 `systemctl suspend` 在主流 Linux 发行版中正常工作。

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

## 主要特性

- **ACPI S3 表（`SSDT-S3`）：** 使用纯 Rust 生成未压缩的 `newc` CPIO 文件 `/boot/bc250-s3.cpio` 并集成至 initramfs 或引导程序。
- **BIOS `CPU DC BTC`（`P3.*`）：** 通过 `efivarfs` 修补 `AmdSetup`（`0x6f6..0x6f8`，`690 mV`），保存原子备份并在卸载时恢复原始字节。
- **南桥与看门狗（`bc250_pm`）：** 跨 S3 保存/恢复 FCH 寄存器（`fch=1`），启用 USB 唤醒事件 `0x0b`（`gpe=11`），并在唤醒后通过 Magic Close (`'V'`) 解除 `/dev/watchdog`。
- **自适应核心处理：** 自动将 S3 后未响应的线程记录至 `/var/lib/bc250-native-sleep/s3-dead-cpus`，并在后续睡眠前下线以避免每个线程 10 秒超时。
- **关机 USB 唤醒：** 可选 `shutdown wake` 模式，通过 `zram` + S4 路径实现手柄/键盘开机。

## 支持的发行版

- **Arch、CachyOS、Manjaro、EndeavourOS、Garuda**（`pacman` / DKMS、`mkinitcpio`、`GRUB2`、`systemd-boot`、`Limine`）
- **Fedora、Nobara**（`dnf` / DKMS、`dracut`、`systemd-boot`、`GRUB2`）
- **Ubuntu、Linux Mint、Pop!_OS、Zorin、Debian、Devuan、LMDE**（`apt` / DKMS、`initramfs-tools`、`GRUB2`、`systemd-boot`）
- **Bazzite / Fedora Atomic、SteamOS**

## 编译与安装

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## 硬件说明

- 请将用于唤醒的键盘、鼠标或接收器插入**蓝色 USB 3.x 接口**。
- 每次唤醒后强制 **180 秒冷却保护**，防止连续进入 S3 导致 UEFI 固件卡死。

## 许可证

基于 [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep)。采用 **GPL-2.0-only** 许可证（[LICENSE](../../LICENSE)）。

## 与 BC250 Control Center 集成

本工具已集成在 **BC250 Control Center → 附加设置 → 兼容性 → 系统** 中。

- **S3 典型唤醒时间：** 约 **15 秒**即可恢复桌面显示。

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## 项目结构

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
