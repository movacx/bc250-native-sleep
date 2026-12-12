# bc250-native-sleep

Suporte nativo a suspensão ACPI S3, hibernação e despertar via USB para a AMD BC-250 no Linux.

De fábrica, a BC-250 não anuncia ACPI S3, trava ao retornar caso o firmware e o southbridge permaneçam no padrão e deixa as portas USB sem energia ao desligar. O `bc250-native-sleep` combina um único binário em Rust sem dependências externas com dois módulos de kernel em C via DKMS (`bc250_pm` e `gfxcsb`) para que suspender pelo desktop, Steam ou `systemctl suspend` funcione nas distribuições Linux padrão.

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

## O que faz

- **Tabela ACPI S3 (`SSDT-S3`):** Gera um arquivo `cpio` (`newc`) não comprimido (`/boot/bc250-s3.cpio`) em Rust puro e o integra ao initramfs ou bootloader para que o kernel exponha `deep` (`S3`).
- **BIOS `CPU DC BTC` (`P3.*`):** Lê e aplica patch em `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) via `efivarfs`, mantém backup atômico em `/var/lib/bc250-native-sleep/bios-before.bin` e restaura os bytes originais no `uninstall`.
- **Southbridge e watchdog (`bc250_pm`):** Salva e restaura registradores FCH e roteamento de interrupções no S3 (`fch=1`), ativa o evento USB `0x0b` (`gpe=11`) e desarma `/dev/watchdog` com *Magic Close* (`'V'`) no retorno.
- **GPU e sessão gráfica:** Analisa `amdgpu` (`gfx_v10_0_cp_gfx_start`) diretamente em Rust, mantendo a sessão ativa em kernels modernos ou carregando `gfxcsb` em kernels antigos, com fallback opcional `force-unbind`.
- **Gerenciamento adaptativo de núcleos:** Detecta núcleos extras por `topology/core_id` e salva threads que falham ao acordar em `/var/lib/bc250-native-sleep/s3-dead-cpus` para desativá-las antes dos próximos ciclos S3.
- **Despertar USB ao desligar:** O modo opcional `shutdown wake` usa `zram` + S4 para ligar a placa pelo teclado, mouse ou controle em uma porta USB azul.
- **Status JSON:** `bc250-native-sleep status --json` para integração direta com o BC250 Control Center.

## Distribuições suportadas

| Família | Gerenciador | Initramfs | Bootloader |
| --- | --- | --- | --- |
| **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** | `pacman` (DKMS) | `mkinitcpio` | `GRUB2`, `systemd-boot`, `Limine` |
| **Fedora, Nobara** | `dnf` (DKMS) | `dracut` | `systemd-boot`, `GRUB2` |
| **Ubuntu, Linux Mint, Pop!_OS, Zorin** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Debian, Devuan, LMDE** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Bazzite / Fedora Atomic, SteamOS** | Imagem / `rpm-ostree` | `rpm-ostree` / `dracut` | `GRUB2` |

## Compilação e instalação

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
sudo reboot
bc250-native-sleep status
```

## Uso

| Comando | Descrição |
| --- | --- |
| `bc250-native-sleep status [--json]` | Exibe placa, plataforma, estado S3/hibernação e módulos |
| `sudo bc250-native-sleep mode [s3\|hibernate]` | Mostra ou altera o modo de suspensão |
| `sudo bc250-native-sleep shutdown [default\|wake]` | Alterna o despertar USB ao desligar |
| `systemctl suspend` | Entra no modo configurado |
| `sudo bc250-native-sleep uninstall` | Remove hooks, módulos DKMS e restaura o backup da BIOS |

## Notas de hardware

- Use as **portas USB azuis (USB 3.x)** para despertar por teclado, mouse ou controle.
- **Cooldown de 180 segundos** após cada despertar evita travamentos no firmware UEFI da BC-250 em suspensões consecutivas.
- O firmware reativa apenas os 6 núcleos de fábrica ao sair do S3 (a hibernação mantém todos os 8).

## Créditos e licença

Baseado em [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep). Licenciado sob **GPL-2.0-only** ([LICENSE](../../LICENSE)).

## Integração com o BC250 Control Center

Esta ferramenta está integrada em **BC250 Control Center → Configurações adicionais → Compatibilidade → Sistema**.

- **Tempo típico de despertar (S3):** aproximadamente **15 segundos** até a sessão de vídeo retornar.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Estrutura do projeto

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
