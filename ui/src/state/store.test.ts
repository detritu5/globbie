import type { RestoreOutcome, SnapshotSummary } from "../api";
import { initialState, restoreClean, useStore, type AlertStop } from "./store";

const clean: RestoreOutcome = {
  restored: ["com.facebook.appmanager"],
  failed: [],
  postcheck: { problems: [] },
  stopped: null,
};

test("restoreClean: sin parada, sin fallos y con la comprobación limpia", () => {
  expect(restoreClean(clean)).toBe(true);
  // Un paquete que no volvió deja el móvil a medias aunque la comprobación salga limpia.
  expect(restoreClean({ ...clean, failed: [["com.samsung.android.ardrawing", "no volvió"]] })).toBe(false);
  expect(restoreClean({ ...clean, postcheck: null })).toBe(false);
  expect(restoreClean({ ...clean, postcheck: { problems: [{ kind: "system_ui_down" }] } })).toBe(false);
  expect(restoreClean({ ...clean, stopped: { kind: "device_lost" } })).toBe(false);
});

const redStop: AlertStop = {
  kind: "red_alert",
  detail: { problems: [{ kind: "system_ui_down" }] },
};

const a57: SnapshotSummary = {
  serial: "R5CT123",
  model: "SM-A576B",
  market_name: "Galaxy A57",
  rom_version: "One UI 8",
  android_release: "16",
  soc: "media_tek",
  package_count: 400,
  disabled_count: 3,
  third_party_count: 20,
  untouchable_present: 44,
  profile_match: { kind: "supported", profile_id: "samsung-oneui", tested: false },
  writes_allowed: true,
  installer_step: false,
};

test("la parada guardada es del móvil conectado y se olvida al conectar otro", () => {
  useStore.setState(initialState());
  useStore.getState().setDevice({ serial: "R5CT123", model: "SM-A576B" });
  useStore.getState().raiseStop(redStop, 4);
  expect(useStore.getState().lastStop).toEqual({ serial: "R5CT123", stop: redStop, lastBatch: 4 });
  // Volver a conectar el mismo móvil y repetir su copia la conserva.
  useStore.getState().backToConnect();
  useStore.getState().setDevice({ serial: "R5CT123", model: "SM-A576B" });
  useStore.getState().setDevice(a57);
  expect(useStore.getState().lastStop?.serial).toBe("R5CT123");
  // Otro móvil: esa alerta no es suya.
  useStore.getState().setDevice({ serial: "RFOTHER999", model: "SM-S921B" });
  expect(useStore.getState().lastStop).toBeNull();
});

test("la copia de otro móvil también olvida la parada", () => {
  useStore.setState(initialState());
  useStore.getState().setDevice(a57);
  useStore.getState().raiseStop({ kind: "journal_failed", detail: "disco lleno" });
  expect(useStore.getState().lastStop?.serial).toBe("R5CT123");
  useStore.getState().setDevice({ ...a57, serial: "RFOTHER999" });
  expect(useStore.getState().lastStop).toBeNull();
});

test("completeInstallApps deja activo el paso 5, o la limpieza si el paso 5 no hace falta", () => {
  const summary = (installer_step: boolean) =>
    ({ serial: "S", installer_step, writes_allowed: true }) as never;
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup(summary(true));
  useStore.getState().completeInstallApps();
  let s = useStore.getState();
  expect(s.step).toBe("installer_bypass");
  expect(s.stepStatus.install_apps).toBe("done");
  expect(s.stepStatus.installer_bypass).toBe("active");

  useStore.setState(initialState());
  useStore.getState().continueAfterBackup(summary(false));
  useStore.getState().completeInstallApps();
  s = useStore.getState();
  expect(s.step).toBe("debloat");
  expect(s.stepStatus.debloat).toBe("active");
  expect(s.stepStatus.installer_bypass).toBe("skipped");
});

test("el recorrido sigue 5 -> 6 -> 7 -> 8, o el informe si el paso 8 no hace falta", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().completeInstallApps();
  expect(useStore.getState().step).toBe("installer_bypass");
  useStore.getState().completeInstallerBypass();
  expect(useStore.getState().step).toBe("debloat");
  expect(useStore.getState().stepStatus.installer_bypass).toBe("done");
  useStore.getState().completeDebloat();
  expect(useStore.getState().step).toBe("notifications");
  useStore.getState().completeNotifications();
  expect(useStore.getState().step).toBe("phone_settings");
  expect(useStore.getState().stepStatus.notifications).toBe("done");

  useStore.getState().setStepStatus("phone_settings", "skipped");
  useStore.getState().setStep("notifications");
  useStore.getState().completeNotifications();
  expect(useStore.getState().step).toBe("report");
  expect(useStore.getState().stepStatus.report).toBe("active");
});

test("backToInstallApps reactiva el paso 4 y vuelve a bloquear el 5", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().completeInstallApps();
  useStore.getState().backToInstallApps();
  const s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("active");
  expect(s.stepStatus.installer_bypass).toBe("locked");
});
