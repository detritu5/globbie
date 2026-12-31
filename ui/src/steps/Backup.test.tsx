import { render, screen, fireEvent, waitFor, act } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import { save } from "@tauri-apps/plugin-dialog";
import Backup from "./Backup";
import * as api from "../api";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const summary: api.SnapshotSummary = {
  serial: "10AD5Z2",
  brand: "vivo",
  profile_name: null,
  model: "V2507A",
  market_name: "vivo X300",
  rom_version: "OriginOS 6",
  android_release: "16",
  soc: "media_tek",
  package_count: 512,
  disabled_count: 7,
  third_party_count: 31,
  untouchable_present: 44,
  profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
  writes_allowed: false,
  installer_step: true,
};

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
  useStore.setState({ step: "backup" });
});

test("dice que solo va a leer antes de empezar", () => {
  render(<Backup />);
  expect(screen.getByText("Globbie solo va a leer. No cambia nada en tu móvil. Esta copia guarda el estado del móvil: las apps instaladas, los ajustes del sistema y el teclado, para poder deshacer los cambios de Globbie. No guarda tus fotos, tus vídeos, tus contactos, tus mensajes ni tus cuentas. Si quieres conservarlos, haz antes tu propia copia de seguridad, porque en el peor caso puede hacer falta restablecer el móvil de fábrica.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Hacer la copia" })).toBeEnabled();
  expect(api.captureBackup).not.toHaveBeenCalled();
});

test("muestra el resumen y el estado del perfil en pruebas", async () => {
  let resolve!: (s: api.SnapshotSummary) => void;
  vi.mocked(api.captureBackup).mockReturnValue(new Promise((r) => (resolve = r)));
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(screen.getByRole("progressbar")).not.toHaveAttribute("aria-valuenow");
  expect(screen.getByRole("button", { name: "Hacer la copia" })).toBeDisabled();
  resolve(summary);
  expect(await screen.findByText("Soportado (en pruebas)")).toBeInTheDocument();
  expect(screen.getByText("V2507A (vivo X300)")).toBeInTheDocument();
  expect(screen.getByText("MediaTek")).toBeInTheDocument();
  expect(screen.getByText("512")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar para revisar" })).toBeInTheDocument();
  expect(useStore.getState().stepStatus.backup).toBe("done");
  expect(useStore.getState().stepStatus.install_apps).toBe("locked");
  expect(useStore.getState().step).toBe("backup");
  expect(useStore.getState().device).toEqual(summary);
});

test("la copia conserva el transporte y el serial de hardware del móvil", async () => {
  useStore.getState().setDevice({
    serial: "10AD5Z2",
    model: "V2507A",
    transport: "tcp",
    hardwareSerial: "R5CT9XK2QA",
  });
  vi.mocked(api.captureBackup).mockResolvedValue(summary);
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("Soportado (en pruebas)")).toBeInTheDocument();
  expect(useStore.getState().device).toMatchObject({
    serial: "10AD5Z2",
    transport: "tcp",
    hardwareSerial: "R5CT9XK2QA",
  });
});

test("si se pierde el móvil no da la copia por buena y vuelve al paso 2", async () => {
  useStore.setState({ stepStatus: { ...initialState().stepStatus, connect: "done", backup: "active" } });
  vi.mocked(api.captureBackup).mockRejectedValue(
    "Se perdió la conexión con el móvil durante la copia; no se guardó nada. Vuelve a conectarlo y repite la copia.",
  );
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(
    await screen.findByText(
      "Se ha perdido la conexión con el móvil. No se ha guardado nada. Vuelve a conectarlo y repite la copia.",
    ),
  ).toBeInTheDocument();
  expect(useStore.getState().stepStatus.backup).not.toBe("done");
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  const s = useStore.getState();
  expect(s.step).toBe("connect");
  expect(s.stepStatus.connect).toBe("active");
  expect(s.stepStatus.backup).toBe("todo");
  expect(s.device).toBeUndefined();
});

test("exportar abre el diálogo de guardar y llama a exportSession con la ruta elegida", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue(summary);
  vi.mocked(api.exportSession).mockResolvedValue(undefined);
  vi.mocked(save).mockResolvedValueOnce(null).mockResolvedValueOnce("C:\\x\\copia.zip");
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  const exp = await screen.findByRole("button", { name: "Exportar para revisar" });

  fireEvent.click(exp);
  await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
  expect(api.exportSession).not.toHaveBeenCalled();

  fireEvent.click(exp);
  expect(await screen.findByText("Copia exportada sin datos personales: C:\\x\\copia.zip")).toBeInTheDocument();
  expect(screen.getByText(/sin el número de serie/)).toBeInTheDocument();
  expect(api.exportSession).toHaveBeenCalledWith("C:\\x\\copia.zip");
  const opts = vi.mocked(save).mock.calls[1][0] as { defaultPath: string; filters: unknown };
  expect(opts.defaultPath).toMatch(/^globbie-V2507A-\d{8}-\d{4}\.zip$/);
  expect(opts.filters).toEqual([{ name: "ZIP", extensions: ["zip"] }]);
});

test("si la copia falla, novato puede exportar los registros para pedir ayuda", async () => {
  vi.mocked(api.captureBackup).mockRejectedValue("No se pudo leer el móvil: boom. No se guardó nada.");
  vi.mocked(api.exportSession).mockResolvedValue(undefined);
  vi.mocked(save).mockResolvedValueOnce("C:\\x\\registros.zip");
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("No se ha podido hacer la copia.")).toBeInTheDocument();
  expect(screen.queryByText(/boom/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" }));
  expect(
    await screen.findByText("Registros exportados sin datos personales: C:\\x\\registros.zip"),
  ).toBeInTheDocument();
  expect(api.exportSession).toHaveBeenCalledWith("C:\\x\\registros.zip");
  const opts = vi.mocked(save).mock.calls[0][0] as { defaultPath: string; filters: unknown };
  expect(opts.defaultPath).toMatch(/^globbie-registros-\d{8}-\d{4}\.zip$/);
  expect(opts.filters).toEqual([{ name: "ZIP", extensions: ["zip"] }]);
});

test("si se pierde el móvil también se pueden exportar los registros", async () => {
  vi.mocked(api.captureBackup).mockRejectedValue("Conecta el móvil antes de hacer la copia");
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" })).toBeInTheDocument();
});

test("si falla la exportación de los registros lo dice en el aviso", async () => {
  vi.mocked(api.captureBackup).mockRejectedValue("No se pudo leer el móvil: boom. No se guardó nada.");
  vi.mocked(api.exportSession).mockRejectedValue("disco lleno");
  vi.mocked(save).mockResolvedValueOnce("C:\\x\\registros.zip");
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  fireEvent.click(await screen.findByRole("button", { name: "Exportar registros para pedir ayuda" }));
  await waitFor(() =>
    expect(useStore.getState().error).toBe("No se pudieron exportar los registros: disco lleno"),
  );
  expect(screen.queryByText(/Registros exportados/)).not.toBeInTheDocument();
});

test("sin writes_allowed no aparece Continuar", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue(summary);
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("Soportado (en pruebas)")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar" })).not.toBeInTheDocument();
  expect(
    screen.getByText("Este móvil todavía no está confirmado: de momento Globbie solo mira, no cambia nada."),
  ).toBeInTheDocument();
});

test("con writes_allowed se continúa al paso 4, Instalar apps", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true, installer_step: false });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar" }));
  const s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("active");
  expect(s.stepStatus.installer_bypass).toBe("skipped");
  expect(s.stepStatus.debloat).toBe("todo");
  expect(s.stepStatus.notifications).toBe("todo");
  expect(s.stepStatus.phone_settings).toBe("todo");
  expect(s.stepStatus.backup).toBe("done");
});

test("un móvil con progress.json se reanuda donde lo dejó al continuar", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true });
  vi.mocked(api.getProgress).mockResolvedValue({
    steps: { install_apps: "done", installer_bypass: "done" },
    guides_done: ["launcher"],
    keyboard_chosen: true,
    manual_installed: [],
    forced_steps: [],
    updated: "",
  });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  // Hasta pulsar «Continuar» se queda en el resumen de la copia.
  await screen.findByRole("button", { name: "Continuar" });
  expect(useStore.getState().step).toBe("backup");
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  const s = useStore.getState();
  expect(s.step).toBe("debloat");
  expect(s.stepStatus.install_apps).toBe("done");
  expect(s.stepStatus.installer_bypass).toBe("done");
  expect(s.stepStatus.debloat).toBe("active");
  expect(s.progress?.guides_done).toEqual(["launcher"]);
});

test("si no se puede leer el progreso se ve el error y se empieza por el paso 4", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true });
  vi.mocked(api.getProgress).mockRejectedValue("disco ilegible");
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar" }));
  expect(useStore.getState().error).toContain("disco ilegible");
  expect(useStore.getState().step).toBe("install_apps");
});

test("una alerta roja sin resolver del historial vuelve a mostrarse al reanudar", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true });
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: 3 });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  await screen.findByRole("button", { name: "Continuar" });
  expect(useStore.getState().lastStop).toMatchObject({
    serial: summary.serial,
    stop: { kind: "red_alert" },
    lastBatch: 3,
  });
});

test("sin alerta en el historial no se inventa ninguna parada", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true });
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  await screen.findByRole("button", { name: "Continuar" });
  expect(useStore.getState().lastStop).toBeNull();
});

test("con una copia anterior no obliga a repetirla: lectura rápida y lo que cambió", async () => {
  vi.mocked(api.previousBackup).mockResolvedValue({ captured_at: "2026-12-16T10:00:00Z" });
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, profile_name: "Vivo · OriginOS 7" },
    diff: {
      since: "2026-12-16T10:00:00Z",
      build_changed: ["PD2602C_A_17.0.15.22", "PD2602C_A_17.0.16.5"],
      installed: ["com.arslan.shizuwall"],
      removed: [],
      disabled: [],
      enabled: [],
    },
  });
  vi.mocked(api.phoneInfo).mockResolvedValue([
    { id: "battery", title: "Batería", rows: [{ label: "Ciclos de carga", value: "57" }] },
  ]);
  render(<Backup />);
  fireEvent.click(await screen.findByRole("button", { name: "Seguir con lectura rápida" }));
  expect(screen.getByRole("button", { name: "Hacer la copia completa otra vez" })).toBeInTheDocument();
  expect(await screen.findByText(/El sistema se ha actualizado/)).toBeInTheDocument();
  expect(screen.getByText("Apps nuevas (1)")).toBeInTheDocument();
  expect(api.captureBackup).not.toHaveBeenCalled();
  expect(screen.getByText(/Vivo · OriginOS 7 \(elegido solo por marca y modelo\)/)).toBeInTheDocument();
  // La ficha del móvil va por apartados desplegables.
  expect(await screen.findByText("Batería")).toBeInTheDocument();
  expect(screen.getByText("Ciclos de carga")).toBeInTheDocument();
  expect(useStore.getState().stepStatus.backup).toBe("done");
});

test("sin copia anterior ofrece solo la copia completa", async () => {
  vi.mocked(api.previousBackup).mockResolvedValue(null);
  render(<Backup />);
  await waitFor(() => expect(api.previousBackup).toHaveBeenCalled());
  expect(screen.getByRole("button", { name: "Hacer la copia" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "Seguir con lectura rápida" })).not.toBeInTheDocument();
});

test("una marca sin perfil dice que todavía solo mira", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({
    ...summary,
    brand: "oppo",
    profile_match: { kind: "no_profile" },
  });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(
    await screen.findByText("Globbie aún no tiene perfil para Oppo: de momento solo mira, no cambia nada"),
  ).toBeInTheDocument();
});

test("muestra el progreso real de la copia al recibir eventos backup-progress", async () => {
  let emitProgress!: (p: api.StepProgress) => void;
  vi.mocked(api.onBackupProgress).mockImplementation(async (cb) => {
    emitProgress = cb;
    return () => {};
  });
  vi.mocked(api.captureBackup).mockReturnValue(new Promise(() => {}));
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  await waitFor(() => expect(api.onBackupProgress).toHaveBeenCalled());
  act(() => emitProgress({ done: 2, total: 6, stage: "packages" }));
  expect(screen.getByText("Leyendo lista de apps… (2 de 6)")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "2");
});

test("en móviles de solo lectura muestra el modo tester y copia una ficha sin número de serie", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText },
    configurable: true,
  });
  vi.mocked(api.captureBackup).mockResolvedValue({
    ...summary,
    serial: "SECRETO-SERIAL-999",
    brand: "honor",
    model: "BVL-AN16",
    market_name: "Magic 7 Pro",
    writes_allowed: false,
    profile_match: { kind: "supported", profile_id: "honor-magicos", tested: false },
  });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("Modo tester (solo lectura)")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Copiar ficha para enviar" }));
  expect(await screen.findByText("Ficha copiada al portapapeles (sin datos personales).")).toBeInTheDocument();
  expect(writeText).toHaveBeenCalledTimes(1);
  const copied = writeText.mock.calls[0][0] as string;
  expect(copied).toContain("BVL-AN16 (Magic 7 Pro)");
  expect(copied).toContain("Globbie v");
  expect(copied).not.toContain("SECRETO-SERIAL-999");
});

const recheckBase: api.OtaRecheck = {
  build_changed: null,
  apps: [],
  tweaks: [],
  reboot: [],
  unchecked: [],
  alert: null,
};

async function openQuickBackup() {
  vi.mocked(api.previousBackup).mockResolvedValue({ captured_at: "2026-12-19T10:00:00Z" });
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {} } as api.DeviceProgress);
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  render(<Backup />);
  fireEvent.click(await screen.findByRole("button", { name: "Seguir con lectura rápida" }));
}

test("si la lectura rápida detecta actualización OTA o apps reactivadas ofrece ir directo a Limpieza", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: {
      since: "2026-12-19T10:00:00Z",
      build_changed: ["PD2602_A_17.0.1", "PD2602_A_17.0.2"],
      installed: [],
      removed: [],
      disabled: [],
      enabled: ["com.vivo.appstore", "com.vivo.browser"],
    },
  });
  vi.mocked(api.otaRecheck).mockResolvedValue({
    ...recheckBase,
    build_changed: ["PD2602_A_17.0.1", "PD2602_A_17.0.2"],
    apps: [
      { id: 1, package: "com.vivo.appfilter", name: "Filtro de instalaciones", action: "disable" },
      { id: 2, package: "com.vivo.browser", name: null, action: "uninstall" },
    ],
  });
  await openQuickBackup();
  expect(await screen.findByText("Actualización del sistema detectada")).toBeInTheDocument();
  expect(screen.getAllByText("El sistema se ha actualizado: PD2602_A_17.0.1 → PD2602_A_17.0.2.").length).toBeGreaterThan(0);
  expect(screen.getByText("Apps que han vuelto (2)")).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: /Filtro de instalaciones/ })).toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Revisar en Limpieza" }));
  expect(useStore.getState().step).toBe("debloat");
});

test("si solo se reactivaron apps no dice que hubo una actualización del sistema", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: {
      since: "2026-12-19T10:00:00Z",
      build_changed: null,
      installed: [],
      removed: [],
      disabled: [],
      enabled: ["com.vivo.appstore", "com.vivo.browser"],
    },
  });
  vi.mocked(api.otaRecheck).mockResolvedValue({
    ...recheckBase,
    apps: [{ id: 1, package: "com.vivo.appstore", name: "App Store", action: "disable" }],
  });
  await openQuickBackup();
  expect(await screen.findByText("Hay cambios de Globbie que se han deshecho")).toBeInTheDocument();
  expect(screen.queryByText("Actualización del sistema detectada")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Revisar en Limpieza" }));
  expect(useStore.getState().step).toBe("debloat");
});

test("la tarjeta muestra ajustes, el grupo del reinicio y lo que no se pudo comprobar", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: {
      since: "2026-12-19T10:00:00Z",
      build_changed: null,
      installed: [],
      removed: [],
      disabled: [],
      enabled: [],
    },
  });
  vi.mocked(api.otaRecheck).mockResolvedValue({
    ...recheckBase,
    tweaks: [
      {
        id: 9,
        tweak: { kind: "setting", detail: { namespace: "global", key: "package_verifier_enable", value: "0" } },
        label: "Ajuste global/package_verifier_enable = 0",
        now: "1",
        target: "0",
      },
    ],
    reboot: [
      {
        id: 10,
        tweak: { kind: "firewall" },
        label: "Encender el cortafuegos de Android (cadena 3)",
        now: "apagado",
        target: "encendido",
      },
    ],
    unchecked: [{ label: "com.example.x", reason: "tiempo agotado" }],
  });
  await openQuickBackup();
  expect(await screen.findByText("Ajustes que han vuelto (1)")).toBeInTheDocument();
  expect(screen.getByText("Ahora: 1 · Globbie lo dejó en: 0")).toBeInTheDocument();
  expect(screen.getByText("Se deshace al reiniciar (1)")).toBeInTheDocument();
  expect(screen.getByText("No se ha podido comprobar (1)")).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: /package_verifier_enable/ })).toBeChecked();
});

test("volver a aplicar lo seleccionado llama al PC y enseña el resumen", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: {
      since: "2026-12-19T10:00:00Z",
      build_changed: ["A", "B"],
      installed: [],
      removed: [],
      disabled: [],
      enabled: [],
    },
  });
  vi.mocked(api.otaRecheck)
    .mockResolvedValueOnce({
      ...recheckBase,
      build_changed: ["A", "B"],
      apps: [{ id: 1, package: "com.vivo.appfilter", name: "Filtro", action: "disable" }],
    })
    .mockResolvedValueOnce({ ...recheckBase, build_changed: ["A", "B"] });
  vi.mocked(api.applyOta).mockResolvedValue({
    applied: ["Filtro"],
    already: [],
    failed: [],
    on_phone: [],
    batches: [2],
    stopped: null,
    last_postcheck: { problems: [] },
  });
  await openQuickBackup();
  fireEvent.click(await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" }));
  expect(await screen.findByText("Vuelto a aplicar (1)")).toBeInTheDocument();
  expect(screen.getByText("Ya estaba bien (0)")).toBeInTheDocument();
  expect(screen.getByText("No se ha podido (0)")).toBeInTheDocument();
  expect(api.applyOta).toHaveBeenCalledWith(["com.vivo.appfilter"], []);
});

async function openUndoneChange() {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: { since: "2026-12-19T10:00:00Z", build_changed: null, installed: [], removed: [], disabled: [], enabled: [] },
  });
  vi.mocked(api.otaRecheck)
    .mockResolvedValueOnce({
      ...recheckBase,
      apps: [{ id: 1, package: "com.vivo.appfilter", name: "Filtro", action: "disable" }],
    })
    .mockResolvedValue(recheckBase);
  await openQuickBackup();
}

test("el resumen de volver a aplicar sigue a la vista aunque ya no quede nada deshecho", async () => {
  vi.mocked(api.applyOta).mockResolvedValue({
    applied: ["Filtro"],
    already: [],
    failed: [],
    on_phone: [],
    batches: [2],
    stopped: null,
    last_postcheck: { problems: [] },
  });
  await openUndoneChange();
  fireEvent.click(await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" }));
  expect(await screen.findByText("Vuelto a aplicar (1)")).toBeInTheDocument();
  await waitFor(() => expect(screen.queryByText("Apps que han vuelto (1)")).not.toBeInTheDocument());
  expect(screen.getByRole("heading", { name: "Resultado de volver a aplicar" })).toBeInTheDocument();
  expect(screen.queryByText("Hay cambios de Globbie que se han deshecho")).not.toBeInTheDocument();
});

test("si volver a aplicar acaba en alerta roja no se vuelve a leer el móvil", async () => {
  vi.mocked(api.applyOta).mockResolvedValue({
    applied: ["Filtro"],
    already: [],
    failed: [],
    on_phone: [],
    batches: [2],
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    last_postcheck: { problems: [{ kind: "system_ui_down" }] },
  });
  await openUndoneChange();
  const apply = await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" });
  vi.mocked(api.otaRecheck).mockClear();
  fireEvent.click(apply);
  expect(await screen.findByText("Vuelto a aplicar (1)")).toBeInTheDocument();
  expect(api.otaRecheck).not.toHaveBeenCalled();
});

test("con alerta roja la tarjeta no ofrece volver a aplicar", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({
    summary: { ...summary, writes_allowed: true },
    diff: {
      since: "2026-12-19T10:00:00Z",
      build_changed: ["A", "B"],
      installed: [],
      removed: [],
      disabled: [],
      enabled: [],
    },
  });
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: 3 });
  vi.mocked(api.otaRecheck).mockResolvedValue({
    ...recheckBase,
    build_changed: ["A", "B"],
    apps: [{ id: 1, package: "com.vivo.appfilter", name: "Filtro", action: "disable" }],
    alert: 3,
  });
  vi.mocked(api.previousBackup).mockResolvedValue({ captured_at: "2026-12-19T10:00:00Z" });
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {} } as api.DeviceProgress);
  render(<Backup />);
  fireEvent.click(await screen.findByRole("button", { name: "Seguir con lectura rápida" }));
  expect(await screen.findByText("Hay una alerta roja sin resolver. Restaura antes de volver a aplicar nada.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Volver a aplicar lo seleccionado" })).not.toBeInTheDocument();
  expect(api.applyOta).not.toHaveBeenCalled();
});

test("sin writes_allowed no se comprueba ni se ofrece volver a aplicar", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue(summary);
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("Soportado (en pruebas)")).toBeInTheDocument();
  expect(api.otaRecheck).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Volver a aplicar lo seleccionado" })).not.toBeInTheDocument();
});

test("versión para testers: al terminar la copia pide exportar y enviar, sin Continuar", async () => {
  useStore.setState({ edition: "testers" });
  // Aunque el PC dijera que se puede escribir, la versión para testers no ofrece seguir.
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByRole("heading", { name: "Ya está. Solo falta enviar la copia" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar para revisar" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Copiar ficha para enviar" })).toBeInTheDocument();
  expect(screen.queryByText("Modo tester (solo lectura)")).not.toBeInTheDocument();
  expect(api.otaRecheck).not.toHaveBeenCalled();
  expect(api.applyOta).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Volver a aplicar lo seleccionado" })).not.toBeInTheDocument();
});

const noDiff: api.SnapshotDiff = {
  since: "2026-12-19T10:00:00Z",
  build_changed: null,
  installed: [],
  removed: [],
  disabled: [],
  enabled: [],
};
const checkFailed = /No se ha podido comprobar si el móvil ha deshecho cambios de Globbie/;

test("si la comprobación falla entera se avisa y «Comprobar otra vez» la repite", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({ summary: { ...summary, writes_allowed: true }, diff: noDiff });
  vi.mocked(api.otaRecheck)
    .mockRejectedValueOnce("No se pudo comprobar el móvil: tiempo agotado")
    .mockResolvedValueOnce({
      ...recheckBase,
      apps: [{ id: 1, package: "com.vivo.appfilter", name: "Filtro", action: "disable" }],
    });
  await openQuickBackup();
  expect(await screen.findByText(checkFailed)).toBeInTheDocument();
  // La copia vale: se puede seguir.
  expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Comprobar otra vez" }));
  expect(await screen.findByRole("checkbox", { name: /Filtro/ })).toBeChecked();
  expect(screen.queryByText(checkFailed)).not.toBeInTheDocument();
});

test("si se pierde el móvil al comprobar se ofrece volver a conectarlo", async () => {
  vi.mocked(api.quickBackup).mockResolvedValue({ summary: { ...summary, writes_allowed: true }, diff: noDiff });
  vi.mocked(api.otaRecheck).mockRejectedValueOnce(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.`);
  await openQuickBackup();
  expect(await screen.findByText(/^La copia está hecha, pero se ha perdido la conexión/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Comprobar otra vez" })).not.toBeInTheDocument();
});

test("si falla la lectura tras volver a aplicar se avisa y se conserva el resultado", async () => {
  vi.mocked(api.applyOta).mockResolvedValue({
    applied: ["Filtro"],
    already: [],
    failed: [],
    on_phone: [],
    batches: [2],
    stopped: null,
    last_postcheck: { problems: [] },
  });
  await openUndoneChange();
  const apply = await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" });
  vi.mocked(api.otaRecheck).mockRejectedValueOnce("No se pudo comprobar el móvil: tiempo agotado");
  fireEvent.click(apply);
  expect(await screen.findByText(checkFailed)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Comprobar otra vez" }));
  await waitFor(() => expect(screen.queryByText("Apps que han vuelto (1)")).not.toBeInTheDocument());
  expect(screen.getByText("Vuelto a aplicar (1)")).toBeInTheDocument();
});

const TAOBAO = "com.taobao.taobao";

async function openPhoneApp(extra: Partial<api.OtaRecheck> = {}) {
  vi.mocked(api.quickBackup).mockResolvedValue({ summary: { ...summary, writes_allowed: true }, diff: noDiff });
  vi.mocked(api.otaRecheck).mockResolvedValue({
    ...recheckBase,
    apps: [{ id: 1, package: TAOBAO, name: "Taobao", action: "uninstall_on_phone" }],
    ...extra,
  });
  vi.mocked(api.phoneUninstallStart).mockResolvedValue();
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  vi.mocked(api.phoneUninstallFinish).mockResolvedValue({ kind: "uninstalled_on_phone" });
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue({ postcheck: { problems: [] }, stopped: null, batch: 7 });
  await openQuickBackup();
  await screen.findByText("Apps que han vuelto (1)");
}

test("las apps que se desinstalan en el móvil tienen su botón y no van con «Volver a aplicar»", async () => {
  await openPhoneApp();
  expect(screen.getByText("Hay que desinstalarla en el móvil")).toBeInTheDocument();
  expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Volver a aplicar lo seleccionado" })).not.toBeInTheDocument();
  expect(api.phoneUninstallStart).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  const accepted = await screen.findByRole("button", { name: "Ya lo he aceptado" });
  expect(api.phoneUninstallStart).toHaveBeenCalledWith(TAOBAO);
  // A medias no se sale del paso.
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Revisar en Limpieza" })).toBeDisabled();

  fireEvent.click(accepted);
  expect(await screen.findByText("1 desinstalada en el móvil")).toBeInTheDocument();
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, false);
  expect(api.phoneUninstallPostcheck).toHaveBeenCalled();
  expect(screen.getByText("Ya desinstalada en el móvil")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled();
});

test("una alerta roja al desinstalar en el móvil enseña la parada", async () => {
  await openPhoneApp();
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue({
    postcheck: { problems: [{ kind: "system_ui_down" }] },
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    batch: 7,
  });
  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  fireEvent.click(await screen.findByRole("button", { name: "Ya lo he aceptado" }));
  await waitFor(() => expect(useStore.getState().lastStop?.lastBatch).toBe(7));
  expect(await screen.findByText("Hay una alerta roja sin resolver. Restaura antes de volver a aplicar nada.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
});

test("con una alerta roja guardada no se ofrece desinstalar en el móvil", async () => {
  await openPhoneApp({ alert: 3 });
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
});

test("volver a aplicar tras actualizar activa writing y deshabilita Continuar y Revisar en Limpieza", async () => {
  let resolveApply!: (v: api.OtaApplyOutcome) => void;
  vi.mocked(api.applyOta).mockImplementation(
    () =>
      new Promise<api.OtaApplyOutcome>((r) => {
        resolveApply = r;
      }),
  );
  await openUndoneChange();
  fireEvent.click(await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" }));

  await waitFor(() => expect(useStore.getState().writing).toBe(true));
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Revisar en Limpieza" })).toBeDisabled();

  resolveApply({
    applied: ["Filtro"],
    already: [],
    failed: [],
    on_phone: [],
    batches: [2],
    stopped: null,
    last_postcheck: { problems: [] },
  });
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
  expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "Revisar en Limpieza" })).toBeEnabled();
});

test("desmarcar todos los elementos deshabilita Volver a aplicar lo seleccionado", async () => {
  await openUndoneChange();
  const apply = await screen.findByRole("button", { name: "Volver a aplicar lo seleccionado" });
  expect(apply).toBeEnabled();
  for (const cb of screen.getAllByRole("checkbox")) {
    fireEvent.click(cb);
  }
  expect(apply).toBeDisabled();
});

test("un móvil sin perfil propio dice que se adapta y deja continuar", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({
    ...summary,
    brand: "google",
    profile_name: "Móvil sin perfil propio",
    profile_match: { kind: "generic", profile_id: "generico", reason: "Android 18 no está soportado todavía." },
    writes_allowed: true,
    installer_step: false,
  });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText(/Globbie se adapta a este móvil/)).toBeInTheDocument();
  expect(screen.getByText(/Android 18 no está soportado todavía/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled();
});
