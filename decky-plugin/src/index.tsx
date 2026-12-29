// SPDX-License-Identifier: GPL-2.0-only
import {
  ButtonItem,
  ConfirmModal,
  DropdownItem,
  Field,
  PanelSection,
  PanelSectionRow,
  showModal,
  staticClasses,
} from "@decky/ui";
import { callable, definePlugin, toaster } from "@decky/api";
import { useEffect, useState } from "react";
import { FiAlertTriangle, FiMoon } from "react-icons/fi";

interface SleepState {
  available: boolean;
  version?: string;
  board_bc250: boolean;
  bios?: string;
  distro?: string;
  installed: boolean;
  mode?: "s3" | "hibernate" | "pause";
  shutdown_mode?: "default" | "wake";
  hibernate_disk_mode?: "platform" | "shutdown";
  s3_ready?: boolean;
  hibernate_ready?: boolean;
  resume_configured?: boolean;
  nvme_poll_queues?: boolean;
  pause_active?: boolean;
  bc250_pm_loaded?: boolean;
  reboot_required?: boolean;
  unlocked_8_cores?: boolean;
  cpu_threads_present?: number;
  cpu_threads_online?: string;
  problems: string[];
  log: string;
}

interface ActionResult {
  ok: boolean;
  log: string;
}

const getState = callable<[], SleepState>("get_state");
const setMode = callable<[mode: string], ActionResult>("set_mode");
const setShutdown = callable<[mode: string], ActionResult>("set_shutdown");
const setHibernateDiskMode = callable<[mode: string], ActionResult>("set_hibernate_disk_mode");
const sleepNow = callable<[], ActionResult>("sleep_now");
const hibernateNow = callable<[], ActionResult>("hibernate_now");
const pauseNow = callable<[], ActionResult>("pause_now");
const wakeNow = callable<[], ActionResult>("wake_now");
const reboot = callable<[], ActionResult>("reboot");

const toast = (body: string) => toaster.toast({ title: "BC-250 Native Sleep", body });

const MODE_OPTIONS = [
  { data: "s3", label: "ACPI S3 Sleep · ~10 W" },
  { data: "hibernate", label: "Hibernation (S4) · ~5.5 W · 8-core safe" },
  { data: "pause", label: "Quick Pause (Fake Sleep) · Instant · 8-core safe" },
];

const SHUTDOWN_OPTIONS = [
  { data: "default", label: "Normal power off (safe, no GPE wake)" },
  { data: "wake", label: "Gamepad USB wake · ~5 W" },
];

const HIBERNATE_DISK_OPTIONS = [
  { data: "platform", label: "ACPI Platform (USB wake capable)" },
  { data: "shutdown", label: "Clean Shutdown (max compatibility)" },
];

const MODE_DESC: Record<string, string> = {
  s3: "Suspends to RAM: <1 s down, ~5-15 s wake. ~7.3 kWh/month.",
  hibernate: "Saves RAM to disk and powers off: ~30-60 s down, ~20 s wake. Preserves all 8 unlocked cores.",
  pause: "Freezes the running game (SIGSTOP), mutes audio, turns off TV and quiets fans with a 65 C guard.",
};

function Content() {
  const [state, setState] = useState<SleepState | null>(null);
  const [busy, setBusy] = useState("");

  const refresh = async () => setState(await getState());
  useEffect(() => {
    refresh();
  }, []);

  const run = async (what: string, action: () => Promise<ActionResult>, okMsg: string) => {
    setBusy(what);
    try {
      const res = await action();
      toast(res.ok ? okMsg : res.log || "Action failed");
    } finally {
      setBusy("");
      await refresh();
    }
  };

  if (!state) {
    return (
      <PanelSection>
        <PanelSectionRow>
          <Field label="Loading..." />
        </PanelSectionRow>
      </PanelSection>
    );
  }

  if (!state.available || !state.board_bc250) {
    return (
      <PanelSection title="BC-250 Native Sleep">
        <PanelSectionRow>
          <Field
            label={!state.available ? "Backend not installed" : "Not an AMD BC-250"}
            description={state.problems?.[0] || "Install bc250-native-sleep on an AMD BC-250 first."}
          />
        </PanelSectionRow>
      </PanelSection>
    );
  }

  return (
    <>
      <PanelSection title="Power Modes">
        <PanelSectionRow>
          <DropdownItem
            layout="below"
            label="Sleep Button Mode"
            description={
              <>
                {MODE_DESC[state.mode || "s3"]}
                {state.mode === "s3" && state.unlocked_8_cores && (
                  <div style={{ color: "#e8b93a", marginTop: "6px" }}>
                    <FiAlertTriangle style={{ marginRight: "6px", verticalAlign: "-2px" }} />
                    S3 wakes with 6 of 8 cores until reboot. Choose Hibernation (S4) or Quick Pause to keep all 8.
                  </div>
                )}
              </>
            }
            rgOptions={MODE_OPTIONS}
            selectedOption={state.mode || "s3"}
            disabled={!!busy}
            onChange={(o) => run("mode", () => setMode(String(o.data)), `Sleep mode: ${o.data}`)}
          />
        </PanelSectionRow>

        <PanelSectionRow>
          <DropdownItem
            layout="below"
            label="Power Off Behavior"
            description={
              state.shutdown_mode === "wake"
                ? "Uses S4-zram path so a wired/2.4 GHz USB gamepad in a blue USB 3.0 port can power the board on."
                : "Standard S5 shutdown with GPE wake disabled to prevent spontaneous wakeups."
            }
            rgOptions={SHUTDOWN_OPTIONS}
            selectedOption={state.shutdown_mode || "default"}
            disabled={!!busy}
            onChange={(o) => run("shutdown", () => setShutdown(String(o.data)), `Power off: ${o.data}`)}
          />
        </PanelSectionRow>

        <PanelSectionRow>
          <DropdownItem
            layout="below"
            label="S4 Hibernation Shutdown"
            description="Switch to Clean Shutdown if ACPI Platform leaves fans or LEDs powered on after hibernating."
            rgOptions={HIBERNATE_DISK_OPTIONS}
            selectedOption={state.hibernate_disk_mode || "platform"}
            disabled={!!busy}
            onChange={(o) =>
              run("hibdisk", () => setHibernateDiskMode(String(o.data)), `S4 disk mode: ${o.data}`)
            }
          />
        </PanelSectionRow>
      </PanelSection>

      <PanelSection title="Quick Actions">
        <PanelSectionRow>
          <ButtonItem layout="below" disabled={!!busy} onClick={() => run("sleep", sleepNow, "Entering sleep")}>
            Sleep Now ({state.mode || "s3"})
          </ButtonItem>
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={!!busy || !state.hibernate_ready}
            onClick={() => run("hibernate", hibernateNow, "Entering S4 hibernation")}
          >
            Hibernate Now (S4)
          </ButtonItem>
        </PanelSectionRow>
        <PanelSectionRow>
          <ButtonItem
            layout="below"
            disabled={!!busy}
            onClick={() =>
              state.pause_active
                ? run("wake", wakeNow, "Resumed from Quick Pause")
                : run("pause", pauseNow, "Quick Pause active")
            }
          >
            {state.pause_active ? "Resume Quick Pause" : "Quick Pause Now"}
          </ButtonItem>
        </PanelSectionRow>
      </PanelSection>

      <PanelSection title="This Boot">
        <PanelSectionRow>
          <Field
            label="Status"
            description={`S3: ${state.s3_ready ? "ready" : "off"} · S4: ${
              state.hibernate_ready ? "ready" : "off"
            } · Threads: ${state.cpu_threads_online || "?"}/${state.cpu_threads_present || "?"}`}
          />
        </PanelSectionRow>
        {state.problems.length === 0 ? (
          <PanelSectionRow>
            <Field label="All checks passed" description={`BIOS ${state.bios || "?"} · bc250_pm loaded`} />
          </PanelSectionRow>
        ) : (
          state.problems.map((p, idx) => (
            <PanelSectionRow key={idx}>
              <Field label={`Notice ${idx + 1}`} description={p} />
            </PanelSectionRow>
          ))
        )}
        {state.reboot_required && (
          <PanelSectionRow>
            <ButtonItem
              layout="below"
              onClick={() =>
                showModal(
                  <ConfirmModal
                    strTitle="Reboot Required"
                    strDescription="Reboot now to apply BIOS / ACPI changes?"
                    strOKButtonText="Reboot"
                    onOK={() => reboot()}
                  />,
                )
              }
            >
              Reboot to Apply
            </ButtonItem>
          </PanelSectionRow>
        )}
      </PanelSection>
    </>
  );
}

export default definePlugin(() => ({
  name: "BC-250 Native Sleep",
  titleView: <div className={staticClasses.Title}>BC-250 Native Sleep</div>,
  content: <Content />,
  icon: <FiMoon />,
}));
