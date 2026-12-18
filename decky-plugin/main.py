# SPDX-License-Identifier: GPL-2.0-only
"""Decky backend for BC-250 Native Sleep.

Wraps the native Rust CLI (`/usr/local/bin/bc250-native-sleep`) so Game Mode
can inspect boot readiness, switch between S3 / S4 (Hibernation) / Quick Pause,
configure S4 disk mode (platform vs shutdown) and USB gamepad wake on power-off,
and trigger sleep/pause/wake actions cleanly.
"""
import asyncio
import json
import os
import subprocess

import decky

BIN = "/usr/local/bin/bc250-native-sleep"
LOG = "/var/lib/bc250-native-sleep/sleep.log"
VALID_MODES = ("s3", "hibernate", "pause")
VALID_SHUTDOWN = ("default", "wake")
VALID_HIBERNATE_DISK = ("platform", "shutdown")


def _clean_env():
    env = dict(os.environ)
    orig = env.pop("LD_LIBRARY_PATH_ORIG", None)
    if orig:
        env["LD_LIBRARY_PATH"] = orig
    else:
        env.pop("LD_LIBRARY_PATH", None)
    return env


def _run(*cmd, timeout=120):
    try:
        proc = subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            timeout=timeout,
            env=_clean_env(),
        )
    except (OSError, subprocess.TimeoutExpired) as exc:
        decky.logger.error("%s failed: %s", " ".join(cmd), exc)
        return 1, str(exc)
    out = (proc.stdout + proc.stderr).strip()
    return proc.returncode, out


def _tail_log(lines=8):
    try:
        with open(LOG, encoding="utf-8", errors="replace") as f:
            return "\n".join(f.read().splitlines()[-lines:])
    except OSError:
        return ""


class Plugin:
    async def _main(self):
        decky.logger.info("BC-250 Native Sleep Decky plugin loaded")

    async def _unload(self):
        pass

    async def get_state(self):
        if not os.access(BIN, os.X_OK):
            return {
                "available": False,
                "board_bc250": False,
                "installed": False,
                "problems": ["Binary /usr/local/bin/bc250-native-sleep not found."],
                "log": "",
            }
        code, out = await asyncio.to_thread(_run, BIN, "status", "--json", timeout=30)
        if code != 0:
            return {
                "available": False,
                "board_bc250": False,
                "installed": False,
                "problems": [out or "bc250-native-sleep status failed"],
                "log": _tail_log(),
            }
        try:
            data = json.loads(out)
        except ValueError as exc:
            return {
                "available": False,
                "board_bc250": False,
                "installed": False,
                "problems": [f"Invalid JSON from bc250-native-sleep: {exc}"],
                "log": _tail_log(),
            }
        data["available"] = True
        data["log"] = _tail_log()
        return data

    async def set_mode(self, mode: str):
        if mode not in VALID_MODES:
            return {"ok": False, "log": f"Unsupported mode: {mode}"}
        code, out = await asyncio.to_thread(_run, BIN, "mode", mode, timeout=30)
        return {"ok": code == 0, "log": out}

    async def set_shutdown(self, mode: str):
        if mode not in VALID_SHUTDOWN:
            return {"ok": False, "log": f"Unsupported shutdown mode: {mode}"}
        code, out = await asyncio.to_thread(_run, BIN, "shutdown", mode, timeout=60)
        return {"ok": code == 0, "log": out}

    async def set_hibernate_disk_mode(self, mode: str):
        if mode not in VALID_HIBERNATE_DISK:
            return {"ok": False, "log": f"Unsupported hibernate disk mode: {mode}"}
        code, out = await asyncio.to_thread(_run, BIN, "hibernate-mode", mode, timeout=30)
        return {"ok": code == 0, "log": out}

    async def sleep_now(self):
        code, out = await asyncio.to_thread(_run, "systemctl", "suspend", timeout=30)
        return {"ok": code == 0, "log": out}

    async def hibernate_now(self):
        code, out = await asyncio.to_thread(_run, "systemctl", "hibernate", timeout=30)
        return {"ok": code == 0, "log": out}

    async def pause_now(self):
        subprocess.Popen([BIN, "pause"], start_new_session=True, env=_clean_env())
        return {"ok": True, "log": "Quick Pause started"}

    async def wake_now(self):
        code, out = await asyncio.to_thread(_run, BIN, "wake", timeout=15)
        return {"ok": code == 0, "log": out}

    async def reboot(self):
        await asyncio.to_thread(_run, "systemctl", "reboot", timeout=30)
        return {"ok": True, "log": "Rebooting"}
