# bc250-native-sleep

AMD BC-250 向け Linux ネイティブ ACPI S3 スリープ・休止状態・USB ウェイク対応ツール。

BC-250 は初期状態では ACPI S3 を通知せず、ファームウェアやサウスブリッジの初期値のままでは復帰時にハングし、シャットダウン時には USB ポートの電源が切れます。`bc250-native-sleep` は外部依存のない単一 Rust バイナリと 2 つの DKMS C カーネルモジュール（`bc250_pm`・`gfxcsb`）を組み合わせ、主要な Linux ディストリビューションで通常のスリープを実現します。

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

## 主な機能

- **ACPI S3 テーブル（`SSDT-S3`）：** 純粋な Rust で非圧縮 `newc` CPIO `/boot/bc250-s3.cpio` を生成し、initramfs またはブートローダーへ組み込みます。
- **BIOS `CPU DC BTC`（`P3.*`）：** `efivarfs` 経由で `AmdSetup`（`0x6f6..0x6f8`、`690 mV`）をパッチし、バックアップを保存して `uninstall` 時に復元します。
- **サウスブリッジ & ウォッチドッグ（`bc250_pm`）：** S3 前後で FCH レジスタを復元し（`fch=1`）、USB ウェイク `0x0b`（`gpe=11`）を有効化、復帰直後に Magic Close（`'V'`）で `/dev/watchdog` を解除します。
- **適応型コア管理：** S3 復帰時に応答しなかったスレッドを `/var/lib/bc250-native-sleep/s3-dead-cpus` に記録し、次回以降事前にオフライン化して 10 秒タイムアウトを防ぎます。
- **シャットダウン時の USB 起動：** `zram` + S4 経路によるオプションの `shutdown wake` モードを搭載。

## 対応ディストリビューション

- **Arch, CachyOS, Manjaro, EndeavourOS, Garuda**（`pacman` / DKMS、`mkinitcpio`、`GRUB2`、`systemd-boot`、`Limine`）
- **Fedora, Nobara**（`dnf` / DKMS、`dracut`、`systemd-boot`、`GRUB2`）
- **Ubuntu, Linux Mint, Pop!_OS, Zorin, Debian, Devuan, LMDE**（`apt` / DKMS、`initramfs-tools`、`GRUB2`、`systemd-boot`）
- **Bazzite / Fedora Atomic, SteamOS**

## ビルドとインストール

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## ハードウェアに関する注意

- ウェイク用キーボード・マウス・ドングルは**青色の USB 3.x ポート**に接続してください。
- 復帰後 **180 秒のクールダウン**により、連続 S3 突入時の UEFI ファームウェアハングを防止します。

## ライセンス

[superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep) に基づきます。ライセンスは **GPL-2.0-only**（[LICENSE](../../LICENSE)）です。

## BC250 Control Center との統合

本ツールは **BC250 Control Center → 追加設定 → 互換性 → システム** に統合されています。

- **S3 からの標準的な復帰時間：** 約 **15 秒** で画面表示が復帰します。

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## プロジェクト構成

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
