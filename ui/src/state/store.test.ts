import type { DeviceProgress, RestoreOutcome, SnapshotSummary, StepMarks } from "../api";
import { initialState, restoreClean, useStore, type AlertStop } from "./store";
// El progreso que deja de verdad `mark_step(debloat, done)` (lo comprueba commands.rs).
import debloatDone from "./fixtures/progress-debloat-done.json";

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
  brand: "vivo",
  profile_name: null,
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
  expect(s.stepStatus.installer_bypass).toBe("todo");
});

const progress = (steps: StepMarks, over: Partial<DeviceProgress> = {}): DeviceProgress => ({
  steps,
  guides_done: [],
  keyboard_chosen: false,
  manual_installed: [],
  forced_steps: [],
  updated: "",
  ...over,
});

test("resume_marks_steps_from_progress", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore
    .getState()
    .applyProgress(progress({ install_apps: "done", installer_bypass: "done" }, { guides_done: ["launcher"], keyboard_chosen: true }));
  const s = useStore.getState();
  expect(s.step).toBe("debloat");
  expect(s.stepStatus.backup).toBe("done");
  expect(s.stepStatus.install_apps).toBe("done");
  expect(s.stepStatus.installer_bypass).toBe("done");
  expect(s.stepStatus.debloat).toBe("active");
  expect(s.stepStatus.notifications).toBe("todo");
  expect(s.progress?.guides_done).toEqual(["launcher"]);
  expect(s.progress?.keyboard_chosen).toBe(true);
});

test("resume deja «No hace falta» el paso que el perfil no necesita y salta al informe si todo está hecho", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: false, writes_allowed: true } as never);
  useStore.getState().applyProgress(progress({ install_apps: "done" }));
  expect(useStore.getState().stepStatus.installer_bypass).toBe("skipped");
  expect(useStore.getState().step).toBe("debloat");

  useStore
    .getState()
    .applyProgress(progress({ install_apps: "done", debloat: "done", notifications: "done", phone_settings: "skipped" }));
  const s = useStore.getState();
  expect(s.stepStatus.phone_settings).toBe("skipped");
  expect(s.step).toBe("report");
  expect(s.stepStatus.report).toBe("active");
});

test("resume sin marcas deja activo el paso 4", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().applyProgress(progress({}));
  expect(useStore.getState().step).toBe("install_apps");
  expect(useStore.getState().stepStatus.install_apps).toBe("active");
});

test("completePhoneSettings pasa al informe", () => {
  useStore.setState(initialState());
  useStore.getState().completePhoneSettings();
  const s = useStore.getState();
  expect(s.step).toBe("report");
  expect(s.stepStatus.phone_settings).toBe("done");
  expect(s.stepStatus.report).toBe("active");
  useStore.getState().completePhoneSettings("skipped");
  expect(useStore.getState().stepStatus.phone_settings).toBe("skipped");
});

test("resume con la limpieza marcada por el PC sigue en las notificaciones", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().applyProgress(debloatDone as DeviceProgress);
  const s = useStore.getState();
  expect(s.stepStatus.debloat).toBe("done");
  expect(s.step).toBe("notifications");
  expect(s.stepStatus.notifications).toBe("active");
});

test("tras «Restaurar todo» limpio se empieza otra vez por el paso 4", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: false, writes_allowed: true } as never);
  useStore.getState().applyProgress(progress({ install_apps: "done", debloat: "done" }, { keyboard_chosen: true }));
  expect(useStore.getState().step).toBe("notifications");
  useStore.getState().startOver();
  const s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("active");
  // Lo que el perfil no necesita sigue igual.
  expect(s.stepStatus.installer_bypass).toBe("skipped");
  expect(s.stepStatus.debloat).toBe("todo");
  expect(s.stepStatus.notifications).toBe("todo");
  expect(s.stepStatus.report).toBe("todo");
  expect(s.progress).toBeNull();
});

test("antes de la copia «empezar de nuevo» no abre ningún paso", () => {
  useStore.setState(initialState());
  useStore.getState().startOver();
  expect(useStore.getState()).toMatchObject({ step: "prepare_pc", stepStatus: initialState().stepStatus });
});

test("tras la copia se puede volver al paso 4 sin deshacer nada y al terminar sigue donde ibas", () => {
  useStore.setState(initialState());
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().applyProgress(progress({ install_apps: "done", installer_bypass: "done" }));
  expect(useStore.getState().step).toBe("debloat");

  useStore.getState().openInstallApps();
  let s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("done");
  expect(s.stepStatus.installer_bypass).toBe("done");
  expect(s.stepStatus.debloat).toBe("active");

  // Volver sin instalar nada.
  useStore.getState().resumeFlow();
  expect(useStore.getState().step).toBe("debloat");

  // Instalar y continuar: sigue por la limpieza, no por el paso 5 ya hecho.
  useStore.getState().openInstallApps();
  useStore.getState().completeInstallApps();
  s = useStore.getState();
  expect(s.step).toBe("debloat");
  expect(s.stepStatus.installer_bypass).toBe("done");
  expect(s.stepStatus.debloat).toBe("active");
});

test("antes de la copia o con cambios en marcha no se abre el paso 4", () => {
  useStore.setState(initialState());
  useStore.getState().openInstallApps();
  expect(useStore.getState().step).toBe("prepare_pc");
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().applyProgress(progress({ install_apps: "done" }));
  useStore.setState({ writing: true });
  useStore.getState().openInstallApps();
  expect(useStore.getState().step).toBe("installer_bypass");
});

test("cualquier paso del 4 al 9 se abre a mano tras la copia, nunca antes ni con cambios en marcha", () => {
  useStore.setState(initialState());
  useStore.getState().openStep("notifications");
  expect(useStore.getState().step).toBe("prepare_pc");
  useStore.getState().continueAfterBackup({ serial: "S", installer_step: true, writes_allowed: true } as never);
  useStore.getState().openStep("backup");
  expect(useStore.getState().step).toBe("install_apps");
  useStore.getState().openStep("report");
  let s = useStore.getState();
  expect(s.step).toBe("report");
  expect(s.stepStatus.report).toBe("active");
  expect(s.stepStatus.install_apps).toBe("todo");
  useStore.setState({ writing: true });
  useStore.getState().openStep("debloat");
  expect(useStore.getState().step).toBe("report");
  useStore.setState({ writing: false, historyOpen: true });
  useStore.getState().openStep("debloat");
  s = useStore.getState();
  expect(s.step).toBe("debloat");
  expect(s.historyOpen).toBe(false);
});

test("versión para testers: tras la copia no se abre ningún paso del 4 en adelante", () => {
  useStore.setState({ ...initialState(), edition: "testers" });
  const st = useStore.getState();
  st.completeBackup();
  st.continueAfterBackup({ ...a57, writes_allowed: true });
  st.openStep("debloat");
  st.openInstallApps();
  st.startOver();
  const s = useStore.getState();
  expect(s.step).toBe("prepare_pc");
  expect(s.stepStatus.backup).toBe("done");
  for (const id of ["install_apps", "installer_bypass", "debloat", "notifications", "phone_settings", "report"] as const) {
    expect(s.stepStatus[id]).toBe("locked");
  }
});

test("pushConsole limita el historial en memoria a 500 líneas conservando las más recientes", () => {
  useStore.setState(initialState());
  const push = useStore.getState().pushConsole;
  for (let i = 0; i < 510; i++) {
    push({
      ts: `t${i}`,
      step: "connect",
      program: "adb",
      args: ["devices"],
      exit_code: 0,
      timed_out: false,
      duration_ms: 1,
      stdout: `line-${i}`,
      stderr: "",
    });
  }
  const lines = useStore.getState().console;
  expect(lines).toHaveLength(500);
  expect(lines[0].stdout).toBe("line-10");
  expect(lines[499].stdout).toBe("line-509");
});

test("backToConnect olvida el reintento sin cable", () => {
  useStore.setState(initialState());
  useStore.getState().setResumeWireless(true);
  useStore.getState().backToConnect();
  expect(useStore.getState().step).toBe("connect");
  expect(useStore.getState().resumeWireless).toBe(false);
});

test("la edición sale de initialState como principal y se fija con setEdition", () => {
  useStore.setState(initialState());
  expect(useStore.getState().edition).toBe("principal");
  useStore.getState().setEdition("testers");
  expect(useStore.getState().edition).toBe("testers");
});
