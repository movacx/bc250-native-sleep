# bc250-native-sleep

Soporte nativo de suspensión ACPI S3, hibernación y despertar por USB para la AMD BC-250 en Linux.

De fábrica la BC-250 no anuncia ACPI S3, se queda colgada al despertar si el firmware y el southbridge quedan con sus valores predeterminados, y deja los puertos USB sin energía al apagar. `bc250-native-sleep` combina un único binario en Rust sin dependencias externas con dos módulos C del kernel bajo DKMS (`bc250_pm` y `gfxcsb`) para que suspender desde el escritorio, Steam o `systemctl suspend` funcione en las distribuciones Linux estándar.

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

## Qué hace

- **Tabla ACPI S3 (`SSDT-S3`):** Genera un archivo `cpio` (`newc`) sin comprimir (`/boot/bc250-s3.cpio`) en Rust puro y lo integra en tu initramfs o gestor de arranque para que el kernel exponga `deep` (`S3`).
- **Ajuste BIOS `CPU DC BTC` (`P3.*`):** Lee y parchea `AmdSetup` (`0x6f6..0x6f8`, `690 mV`) vía `efivarfs`, guarda respaldo atómico en `/var/lib/bc250-native-sleep/bios-before.bin` y lo restaura al ejecutar `uninstall`.
- **Southbridge y watchdog (`bc250_pm`):** Guarda y restaura el enrutamiento de interrupciones y registros FCH alrededor de S3 (`fch=1`), habilita el evento USB `0x0b` (`gpe=11`) y desarma `/dev/watchdog` con *Magic Close* (`'V'`) al volver del kernel.
- **GPU y sesión gráfica:** Analiza `amdgpu` (`gfx_v10_0_cp_gfx_start`) directamente en Rust. Los kernels modernos mantienen tu sesión abierta durante S3; los kernels antiguos tipo Valve/SteamOS cargan `gfxcsb`, con respaldo opcional `force-unbind`.
- **Manejo adaptativo de núcleos:** Detecta núcleos extra mediante `topology/core_id` y guarda los hilos que no responden tras S3 en `/var/lib/bc250-native-sleep/s3-dead-cpus` para desactivarlos antes de futuros ciclos S3 y evitar timeouts de 10 s por hilo.
- **Despertar por USB al apagar:** El modo opcional `shutdown wake` usa una ruta temporal S4 en `zram` para encender la placa desde un teclado, ratón o mando en un puerto USB azul.
- **Estado JSON para BC250 Control Center:** `bc250-native-sleep status --json` expone placa, BIOS, plataforma, estado S3/hibernación y módulos.

## Distribuciones soportadas

| Familia | Gestor de paquetes | Initramfs | Gestor de arranque |
| --- | --- | --- | --- |
| **Arch, CachyOS, Manjaro, EndeavourOS, Garuda** | `pacman` (DKMS) | `mkinitcpio` | `GRUB2`, `systemd-boot`, `Limine` |
| **Fedora, Nobara** | `dnf` (DKMS) | `dracut` | `systemd-boot`, `GRUB2` |
| **Ubuntu, Linux Mint, Pop!_OS, Zorin** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Debian, Devuan, LMDE** | `apt` (DKMS) | `initramfs-tools` | `GRUB2`, `systemd-boot` |
| **Bazzite / Fedora Atomic, SteamOS** | Imagen / `rpm-ostree` | `rpm-ostree` / `dracut` | `GRUB2` |

Se requiere `rustc` y `cargo` para compilar desde el código fuente (no usa crates externos; compila sin conexión).

## Compilación e instalación

```bash
cargo test
cargo build --release
sudo ./target/release/bc250-native-sleep install .
```

Reinicia una vez tras instalar para que el kernel cargue `bc250-s3.cpio`, `nvme.poll_queues=1` y el ajuste `CPU DC BTC`:

```bash
sudo reboot
```

Comprueba que S3 quedó listo tras reiniciar:

```bash
bc250-native-sleep status
```

## Uso

| Comando | Descripción |
| --- | --- |
| `bc250-native-sleep status [--json]` | Muestra placa, plataforma, estado S3/hibernación y módulos |
| `sudo bc250-native-sleep mode [s3\|hibernate]` | Ver o cambiar el modo de suspensión |
| `sudo bc250-native-sleep shutdown [default\|wake]` | Activar o desactivar el encendido por USB al apagar |
| `systemctl suspend` | Suspender con el modo configurado (o usar el botón del escritorio) |
| `sudo bc250-native-sleep uninstall` | Quitar servicios, DKMS, entradas de arranque y restaurar respaldo BIOS |

## Notas de hardware

- **Puertos USB azules:** Solo los puertos USB 3.x azules mantienen el despertar activo en S3 y `shutdown wake`.
- **Enfriamiento S3 de 3 minutos:** Volver a entrar en S3 antes de ~2–3 minutos tras un despertar puede colgar el firmware UEFI de la BC-250. `bc250-native-sleep` aplica un enfriamiento seguro de 180 s tras cada despertar.
- **Núcleos tras S3:** El firmware solo reactiva los 6 núcleos de fábrica al volver de S3 (la hibernación conserva los 8).
- **Recuperación si se cuelga el firmware:** Desconecta la corriente 15–30 segundos; `bc250-native-sleep-boot.service` restaura el ajuste de BIOS en el siguiente arranque.

## Créditos y licencia

Basado en la ingeniería inversa de hardware, tabla ACPI `SSDT-S3` y módulos GPL-2.0 (`bc250_pm.c`, `gfxcsb.c`) de [superkeka/bc250-sleep](https://github.com/superkeka/bc250-sleep).

Licenciado bajo **GNU General Public License v2.0 only** (`GPL-2.0-only`). Ver [LICENSE](../../LICENSE) y [LICENSES/GPL-2.0](../../LICENSES/GPL-2.0).

## Integración con BC250 Control Center

Esta herramienta está integrada en **BC250 Control Center → Ajustes adicionales → Compatibilidad → Sistema**.

- **Tiempo de despertar desde S3:** aproximadamente **15 segundos** desde que pulsas una tecla en un puerto USB azul hasta que vuelve la señal de video en tu sesión.

<p>
  <a href="https://github.com/movacx/bc250-control-center"><img src="https://img.shields.io/badge/BC250%20Control%20Center-GitHub-181717?style=for-the-badge&logo=github&logoColor=white" alt="BC250 Control Center on GitHub"></a>
</p>

## Estructura del proyecto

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
