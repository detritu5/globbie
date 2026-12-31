import { render, screen, fireEvent, waitFor, within, act, cleanup } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import Debloat from "./Debloat";
import Settings from "../settings/Settings";
import * as api from "../api";
import { useStore, initialState, type LastStop } from "../state/store";
import type { Level } from "../api";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

function item(
  pkg: string,
  name: string | null,
  tier: number,
  status: api.ItemStatus,
  action: api.Action = "uninstall",
  notes: string | null = null,
): api.PlanItem {
  const command = {
    uninstall: `pm uninstall -k --user 0 ${pkg}`,
    disable: `pm disable-user --user 0 ${pkg}`,
    uninstall_on_phone: `am start -a android.intent.action.DELETE -d package:${pkg}`,
  }[action];
  const undo =
    action === "disable" ? `pm enable --user 0 ${pkg}` : `cmd package install-existing --user 0 ${pkg}`;
  return { package: pkg, name, notes, tier, action, status, command, undo, system: true };
}

const on = { kind: "proposed", detail: { selected: true } } as const;
const off = { kind: "proposed", detail: { selected: false } } as const;

const plan: api.DebloatPlan = {
  items: [
    item("com.facebook.appmanager", "Facebook App Manager", 1, on, "uninstall", "Instala apps de Facebook sin pedir permiso."),
    item("com.samsung.android.ardrawing", "AR Doodle", 1, on),
    item("com.facebook.services", "Facebook Services", 1, { kind: "not_present" }),
    item("com.facebook.system", "Facebook System", 1, { kind: "already_done" }),
    item("com.samsung.android.app.tips", "Consejos", 2, on),
    item("com.sec.android.app.sbrowser", "Samsung Internet", 2, { kind: "blocked", detail: "no_other_browser" }),
    item("com.samsung.android.bixby.agent", "Bixby", 3, off, "disable", "El asistente de voz de Samsung."),
  ],
  kept: [item("com.samsung.android.honeyboard", "Teclado Samsung", 4, { kind: "blocked", detail: "keep_tier" }, "disable")],
  protected_count: 44,
};

const ok = (pkgs: string[], batches = [1]): api.ApplyOutcome => ({
  results: pkgs.map((p) => [p, { kind: "uninstalled" }] as [string, api.ItemResult]),
  batches,
  stopped: null,
  last_postcheck: { problems: [] },
  layer3: null,
});

let emitProgress: ((p: api.DebloatProgress) => void) | undefined;

function setup(level: Level = "novato") {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "R5CT123", brand: "x", profile_name: null, model: "SM-A576B", market_name: "Galaxy A57", rom_version: "One UI 8", android_release: "16",
    soc: "media_tek", package_count: 400, disabled_count: 3, third_party_count: 20, untouchable_present: 44,
    profile_match: { kind: "supported", profile_id: "samsung-oneui", tested: false },
    writes_allowed: true, installer_step: false,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  render(<Debloat />);
}

async function applyAndConfirm(n: number) {
  fireEvent.click(await screen.findByRole("button", { name: `Quitar ${n} apps` }));
  fireEvent.click(screen.getByRole("button", { name: "Sí, quitar" }));
}

afterEach(() => {
  vi.useRealTimers();
});

beforeEach(() => {
  vi.clearAllMocks();
  emitProgress = undefined;
  // Tras restaurar se vuelve a preguntar al PC por la alerta: por defecto, ninguna.
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  vi.mocked(api.debloatPlan).mockResolvedValue(plan);
  vi.mocked(api.safetyLabels).mockResolvedValue({ available: true, labels: {} });
  vi.mocked(api.onDebloatProgress).mockImplementation(async (cb) => {
    emitProgress = cb;
    return vi.fn<() => void>();
  });
});

test("novato no ve el tier 3 y aplica solo lo marcado", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(ok(["com.facebook.appmanager"]));
  setup("novato");
  expect(await screen.findByText("1 · Telemetría y publicidad")).toBeInTheDocument();
  expect(screen.getByText("Si algo va mal, restaura antes de reiniciar el móvil.")).toBeInTheDocument();
  expect(screen.getByText("2 · Extras de fábrica")).toBeInTheDocument();
  expect(screen.queryByText("3 · Opcionales: tú eliges")).not.toBeInTheDocument();
  expect(screen.queryByText("Bixby")).not.toBeInTheDocument();
  expect(screen.getByText("Qué hace: Instala apps de Facebook sin pedir permiso.")).toBeInTheDocument();
  expect(screen.getAllByText("Se desinstala").length).toBeGreaterThan(0);
  expect(screen.getByText("No vienen en tu móvil (1)")).toBeInTheDocument();
  expect(screen.getByText("Ya quitados o desactivados en tu móvil (1)")).toBeInTheDocument();
  expect(
    screen.getByText("Es tu único navegador: primero instala otro navegador y vuelve a intentarlo."),
  ).toBeInTheDocument();
  expect(screen.getByText("Se conservan")).toBeInTheDocument();
  expect(screen.getByText("Teclado Samsung")).toBeInTheDocument();
  expect(screen.getByText("Protegidos: 44 paquetes")).toBeInTheDocument();
  // Novato no ve los comandos.
  expect(screen.queryByText("pm uninstall -k --user 0 com.facebook.appmanager")).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Quitar 3 apps" }));
  expect(
    screen.getByText(
      "Se quitarán 3 apps en lotes de 8. Después de cada lote Globbie comprueba que el móvil sigue bien.",
    ),
  ).toBeInTheDocument();
  expect(api.applyDebloat).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Sí, quitar" }));
  await waitFor(() => expect(api.applyDebloat).toHaveBeenCalledTimes(1));
  expect(api.applyDebloat).toHaveBeenCalledWith([
    "com.facebook.appmanager",
    "com.samsung.android.ardrawing",
    "com.samsung.android.app.tips",
  ]);
});

test("Mantener excluye un paquete de la orden apply_debloat", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(ok([]));
  setup("intermedio");
  const keep = await screen.findByRole("switch", { name: "Quitar Consejos" });
  expect(keep).toBeChecked();
  fireEvent.click(keep);
  expect(keep).not.toBeChecked();
  // El tier 3 sale en «Mantener» por defecto y se elige con «Quitar».
  const bixby = screen.getByRole("switch", { name: "Quitar Bixby" });
  expect(bixby).not.toBeChecked();
  expect(screen.getByRole("button", { name: "Quitar 2 apps" })).toBeInTheDocument();
  fireEvent.click(bixby);
  await applyAndConfirm(3);
  await waitFor(() => expect(api.applyDebloat).toHaveBeenCalledTimes(1));
  expect(api.applyDebloat).toHaveBeenCalledWith([
    "com.facebook.appmanager",
    "com.samsung.android.ardrawing",
    "com.samsung.android.bixby.agent",
  ]);
});

test("al cambiar de nivel en Ajustes vuelve a pedir la lista cuando el nivel ya está guardado", async () => {
  const novatoPlan: api.DebloatPlan = { ...plan, items: plan.items.filter((it) => it.tier < 3) };
  vi.mocked(api.debloatPlan).mockResolvedValueOnce(novatoPlan).mockResolvedValueOnce(plan);
  let saved!: () => void;
  vi.mocked(api.setLevel).mockReturnValue(new Promise<void>((r) => (saved = r)));
  useStore.setState({ ...initialState(), level: "novato" });
  render(
    <>
      <Settings />
      <Debloat />
    </>,
  );
  await screen.findByRole("button", { name: "Quitar 3 apps" });
  fireEvent.click(screen.getByRole("radio", { name: "Intermedio" }));
  // El plan lo decide el PC con el nivel guardado: hasta guardarlo no se pide otro.
  expect(api.setLevel).toHaveBeenCalledWith("intermedio");
  expect(api.debloatPlan).toHaveBeenCalledTimes(1);
  await act(async () => saved());
  expect(await screen.findByText("3 · Opcionales: tú eliges")).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: "Quitar Bixby" })).not.toBeChecked();
  expect(api.debloatPlan).toHaveBeenCalledTimes(2);
});

test("intermedio ve el comando y cómo deshacerlo", async () => {
  setup("intermedio");
  expect(await screen.findByText("3 · Opcionales: tú eliges")).toBeInTheDocument();
  expect(screen.getByText("pm uninstall -k --user 0 com.facebook.appmanager")).toBeInTheDocument();
  expect(screen.getByText("cmd package install-existing --user 0 com.facebook.appmanager")).toBeInTheDocument();
  expect(screen.getAllByText("Para deshacer:").length).toBeGreaterThan(0);
  expect(screen.getByText("pm disable-user --user 0 com.samsung.android.bixby.agent")).toBeInTheDocument();
  // La acción de Bixby (grupo 3) solo se anuncia al elegir quitarla.
  fireEvent.click(screen.getByRole("switch", { name: "Quitar Bixby" }));
  expect(screen.getByText("Se desactiva")).toBeInTheDocument();
});

test("la alerta roja ofrece restaurar el lote y nunca reiniciar", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue({
    results: [
      ["com.facebook.appmanager", { kind: "uninstalled" }],
      ["com.samsung.android.ardrawing", { kind: "uninstalled" }],
    ],
    batches: [4, 5],
    stopped: {
      kind: "red_alert",
      detail: { problems: [{ kind: "system_ui_down" }, { kind: "new_crash", detail: { process: "system_server", count: 3 } }] },
    },
    last_postcheck: null,
    layer3: null,
  });
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: ["com.samsung.android.ardrawing"],
    failed: [],
    postcheck: { problems: [] },
    stopped: null,
  });
  setup("novato");
  await applyAndConfirm(3);
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByText("No reinicies el móvil.")).toBeInTheDocument();
  expect(
    screen.getByText("La pantalla del sistema (barra de estado y ajustes rápidos) no está funcionando."),
  ).toBeInTheDocument();
  expect(screen.getByText("system_server se ha cerrado de golpe 3 veces después de los cambios.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con las notificaciones" })).not.toBeInTheDocument();
  // Ningún texto invita a reiniciar: solo «No reinicies».
  const text = (document.body.textContent ?? "").replaceAll("No reinicies", "");
  expect(text).not.toMatch(/reinici/i);
  expect(screen.queryByRole("button", { name: /reinic/i })).not.toBeInTheDocument();

  // La parada queda ligada a este móvil.
  expect(useStore.getState().lastStop).toMatchObject({ serial: "R5CT123", lastBatch: 5 });
  expect(screen.getByRole("button", { name: "Restaurar todo" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Restaurar el último lote" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "batch", detail: 5 }));
  expect(await screen.findByText("Restaurado 1 cambio.")).toBeInTheDocument();
});

test("con BUSY_ERROR muestra el aviso y no duplica la orden", async () => {
  vi.mocked(api.applyDebloat).mockRejectedValue(api.BUSY_ERROR);
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Quitar 3 apps" }));
  const yes = screen.getByRole("button", { name: "Sí, quitar" });
  fireEvent.click(yes);
  fireEvent.click(yes);
  expect(await screen.findByText("Ya hay cambios en marcha. Espera a que terminen.")).toBeInTheDocument();
  expect(api.applyDebloat).toHaveBeenCalledTimes(1);
  // Se vuelve a la revisión sin lanzar otra orden.
  expect(screen.getByRole("button", { name: "Quitar 3 apps" })).toBeEnabled();
  expect(api.applyDebloat).toHaveBeenCalledTimes(1);
});

test("si falla el historial pide no reiniciar, restaurar todo y exportar los registros", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue({
    results: [["com.facebook.appmanager", { kind: "uninstalled" }]],
    batches: [1],
    stopped: { kind: "journal_failed", detail: "disco lleno" },
    last_postcheck: { problems: [] },
    layer3: null,
  });
  vi.mocked(api.restoreChanges).mockRejectedValue(api.NOTHING_TO_RESTORE_ERROR);
  setup("novato");
  await applyAndConfirm(3);
  expect(
    await screen.findByText(
      "No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con las notificaciones" })).not.toBeInTheDocument();
  expect(screen.queryByText("Algo no va bien.")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  expect(await screen.findByText("No hay cambios que restaurar.")).toBeInTheDocument();
});

test("si se pierde el móvil al preparar la lista vuelve a Conectar el móvil", async () => {
  vi.mocked(api.debloatPlan).mockRejectedValue(
    `${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.`,
  );
  setup("novato");
  expect(
    await screen.findByText("Se ha perdido la conexión con el móvil. Vuelve a conectarlo para seguir."),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  const s = useStore.getState();
  expect(s.step).toBe("connect");
  expect(s.stepStatus.connect).toBe("active");
  expect(s.device).toBeUndefined();
});

test("si el móvil conectado no es el de la copia lo dice y vuelve a conectar", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue({
    results: [],
    batches: [],
    stopped: { kind: "wrong_device" },
    last_postcheck: null,
    layer3: null,
  });
  setup("novato");
  await applyAndConfirm(3);
  expect(
    await screen.findByText(
      "El móvil conectado no es el de la copia de seguridad. Globbie se ha parado sin tocarlo. Conecta el móvil de la copia.",
    ),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().step).toBe("connect");
});

test("muestra el progreso por lote y, sin alerta, lleva a las notificaciones", async () => {
  let finish!: (o: api.ApplyOutcome) => void;
  vi.mocked(api.applyDebloat).mockReturnValue(new Promise((r) => (finish = r)));
  setup("novato");
  await applyAndConfirm(3);
  await waitFor(() => expect(api.applyDebloat).toHaveBeenCalled());
  act(() =>
    emitProgress!({ batch: 1, batches: 1, done: 1, total: 3, package: "com.samsung.android.ardrawing" }),
  );
  expect(screen.getByText("Lote 1 de 1 · AR Doodle")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "1");
  await act(async () =>
    finish({
      results: [
        ["com.facebook.appmanager", { kind: "uninstalled" }],
        ["com.samsung.android.ardrawing", { kind: "disabled_fallback" }],
        ["com.samsung.android.app.tips", { kind: "protected", detail: "Failure [DELETE_FAILED_INTERNAL_ERROR]" }],
      ],
      batches: [1],
      stopped: null,
      last_postcheck: { problems: [] },
      layer3: null,
    }),
  );
  const results = screen.getByRole("list", { name: "Resultado" });
  expect(within(results).getByText("Desinstalada")).toBeInTheDocument();
  expect(within(results).getByText("Protegida por el sistema")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Continuar con las notificaciones" }));
  // El PC guarda el paso como hecho (para reanudar) antes de pasar al siguiente.
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("debloat", "done"));
  await waitFor(() => expect(useStore.getState().step).toBe("notifications"));
  const s = useStore.getState();
  expect(s.stepStatus.debloat).toBe("done");
  expect(s.stepStatus.notifications).toBe("active");
});

test("sin nada que quitar en la revisión se puede continuar: marca el paso y pasa al siguiente", async () => {
  const nothing: api.DebloatPlan = {
    ...plan,
    items: plan.items.filter((it) => it.status.kind !== "proposed"),
  };
  vi.mocked(api.debloatPlan).mockResolvedValue(nothing);
  setup("novato");
  expect(await screen.findByText("No hay nada que quitar en tu móvil con este nivel.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Continuar con las notificaciones" }));
  await waitFor(() => expect(useStore.getState().step).toBe("notifications"));
  expect(api.markStep).toHaveBeenCalledWith("debloat", "done");
  expect(api.applyDebloat).not.toHaveBeenCalled();
});

test("si el PC no deja dar la limpieza por hecha, enseña por qué y no avanza", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(ok(["com.facebook.appmanager"]));
  vi.mocked(api.markStep).mockRejectedValue(api.STEP_NOT_READY_ERROR);
  vi.mocked(api.stepGate).mockResolvedValue({
    open: false,
    reasons: ["Hay cambios sin confirmar: Consejos. Restáuralos en «Restaurar e historial» o vuelve a intentarlo."],
  });
  setup("novato");
  await applyAndConfirm(3);
  fireEvent.click(await screen.findByRole("button", { name: "Continuar con las notificaciones" }));
  expect(await screen.findByText(/Hay cambios sin confirmar: Consejos/)).toBeInTheDocument();
  expect(api.stepGate).toHaveBeenCalledWith("debloat");
  expect(useStore.getState().step).not.toBe("notifications");
  expect(useStore.getState().stepStatus.debloat).not.toBe("done");
});

test("con la limpieza a medias se puede continuar igualmente, avisando antes", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(ok(["com.facebook.appmanager"]));
  vi.mocked(api.markStep).mockRejectedValue(api.STEP_NOT_READY_ERROR);
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Hay cambios que fallaron: Consejos."] });
  vi.mocked(api.forceStep).mockResolvedValue({} as api.DeviceProgress);
  setup("novato");
  await applyAndConfirm(3);
  fireEvent.click(await screen.findByRole("button", { name: "Continuar con las notificaciones" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar igualmente" }));
  expect(screen.getByRole("alertdialog")).toHaveTextContent("no se toca nada en el móvil");
  expect(api.forceStep).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Sí, continuar igualmente" }));
  await waitFor(() => expect(useStore.getState().step).toBe("notifications"));
  expect(api.forceStep).toHaveBeenCalledWith("debloat");
});

function layer3Outcome(layer3: api.TweakOutcome | null): api.ApplyOutcome {
  return { ...ok(["com.facebook.appmanager"]), layer3 };
}
const bg = (pkg: string, op: api.AppOp): api.Tweak => ({
  kind: "app_op",
  detail: { package: pkg, op, mode: "ignore" },
});

test("debloat_shows_layer3_result", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(
    layer3Outcome({
      results: [
        [bg("com.a", "RUN_IN_BACKGROUND"), { kind: "applied" }],
        [bg("com.b", "RUN_ANY_IN_BACKGROUND"), { kind: "failed", detail: "boom" }],
        [bg("com.a", "RUN_ANY_IN_BACKGROUND"), { kind: "applied" }],
        [bg("com.c", "RUN_IN_BACKGROUND"), { kind: "already_done" }],
        [bg("com.b", "RUN_IN_BACKGROUND"), { kind: "applied" }],
      ],
      batches: [2],
      stopped: null,
      last_postcheck: { problems: [] },
    }),
  );
  setup("novato");
  await applyAndConfirm(3);
  // com.a y com.c limitadas del todo; com.b falló en una de las dos órdenes.
  expect(await screen.findByText("Segundo plano limitado en 2 apps protegidas por el sistema.")).toBeInTheDocument();
  expect(screen.getByText("1 app protegida no se pudo limitar.")).toBeInTheDocument();
});

test("sin capa 3 no se muestra su resumen", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(layer3Outcome(null));
  setup("novato");
  await applyAndConfirm(3);
  await screen.findByRole("list", { name: "Resultado" });
  expect(screen.queryByText(/Segundo plano limitado/)).not.toBeInTheDocument();
});

test("con una alerta roja pendiente no prepara otro plan; restaurar bien la resuelve", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: ["com.samsung.android.ardrawing"],
    failed: [],
    postcheck: { problems: [] },
    stopped: null,
  });
  useStore.setState({ ...initialState(), level: "novato" });
  useStore.getState().setLastStop({
    serial: "R5CT123",
    stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    lastBatch: 5,
  });
  const { unmount } = render(<Debloat />);
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Aplicar/ })).not.toBeInTheDocument();
  expect(api.debloatPlan).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Restaurar el último lote" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "batch", detail: 5 }));
  expect(await screen.findByText("El móvil ha pasado la comprobación después de restaurar.")).toBeInTheDocument();
  expect(useStore.getState().lastStop).toBeNull();
  expect(screen.queryByText("Algo no va bien.")).not.toBeInTheDocument();
  unmount();
  render(<Debloat />);
  expect(await screen.findByRole("button", { name: "Quitar 3 apps" })).toBeInTheDocument();
  expect(api.debloatPlan).toHaveBeenCalledTimes(1);
});

test("una restauración sin comprobación limpia deja la alerta pendiente", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: [],
    failed: [],
    postcheck: { problems: [{ kind: "system_ui_down" }] },
    stopped: null,
  });
  useStore.setState({ ...initialState(), level: "novato" });
  const stop: LastStop = { serial: "R5CT123", stop: { kind: "journal_failed", detail: "disco lleno" }, lastBatch: 2 };
  useStore.getState().setLastStop(stop);
  render(<Debloat />);
  expect(
    screen.getByText("No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros."),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
  expect(useStore.getState().lastStop).toEqual(stop);
  expect(screen.queryByRole("button", { name: /^Aplicar/ })).not.toBeInTheDocument();
});

test("una restauración con paquetes que no vuelven deja la alerta y no lleva al informe", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: ["com.facebook.appmanager"],
    failed: [["com.samsung.android.ardrawing", "El móvil no ha vuelto al estado de la copia original."]],
    postcheck: { problems: [] },
    stopped: null,
  });
  useStore.setState({ ...initialState(), level: "novato" });
  const stop: LastStop = {
    serial: "R5CT123",
    stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    lastBatch: 5,
  };
  useStore.getState().setLastStop(stop);
  render(<Debloat />);
  fireEvent.click(screen.getByRole("button", { name: "Restaurar el último lote" }));
  expect(await screen.findByText("No se pudieron restaurar: com.samsung.android.ardrawing")).toBeInTheDocument();
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
  expect(useStore.getState().lastStop).toEqual(stop);
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.queryByText("El móvil ha pasado la comprobación después de restaurar.")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con las notificaciones" })).not.toBeInTheDocument();
});

test("mientras se aplica, el historial no se puede abrir (writing)", async () => {
  let finish!: (o: api.ApplyOutcome) => void;
  vi.mocked(api.applyDebloat).mockReturnValue(new Promise((r) => (finish = r)));
  setup("novato");
  await applyAndConfirm(3);
  await waitFor(() => expect(useStore.getState().writing).toBe(true));
  await act(async () => finish(ok(["com.facebook.appmanager"])));
  expect(useStore.getState().writing).toBe(false);
  expect(useStore.getState().lastStop).toBeNull();
});

// ---- Desinstalar en el móvil (apps de /data/preload) ---------------------------------------

const TAOBAO = "com.taobao.taobao";
const VHOME = "com.vivo.vhome";

const phoneOutcome = (pkgs: string[], extra: Partial<api.ApplyOutcome> = {}): api.ApplyOutcome => ({
  results: pkgs.map((p) => [p, { kind: "waiting_on_phone" }] as [string, api.ItemResult]),
  batches: [],
  stopped: null,
  last_postcheck: null,
  layer3: null,
  ...extra,
});

const phonePlan: api.DebloatPlan = {
  items: [
    item(TAOBAO, "Taobao", 2, on, "uninstall_on_phone"),
    item(VHOME, "Vivo Smart Remote", 2, on, "uninstall_on_phone"),
  ],
  kept: [],
  protected_count: 10,
};

const postcheckOk: api.PhoneCheck = { postcheck: { problems: [] }, stopped: null, batch: 7 };

/** Aplica las dos apps de /data/preload y deja la pantalla en el resultado. */
async function applyPhoneApps(
  level: Level = "novato",
  outcome: api.ApplyOutcome = phoneOutcome([TAOBAO, VHOME]),
) {
  vi.mocked(api.debloatPlan).mockResolvedValue(phonePlan);
  vi.mocked(api.applyDebloat).mockResolvedValue(outcome);
  setup(level);
  await applyAndConfirm(2);
}

const tickPoll = (ms = 2000) =>
  act(async () => {
    vi.advanceTimersByTime(ms);
  });

beforeEach(() => {
  vi.mocked(api.phoneUninstallStart).mockResolvedValue();
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("still_installed");
  vi.mocked(api.phoneUninstallFinish).mockImplementation(async (_pkg, gaveUp) => ({
    kind: gaveUp ? "skipped_on_phone" : "uninstalled_on_phone",
  }));
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue(postcheckOk);
});

test("la limpieza no toca las apps de /data/preload: salen en un bloque aparte con Empezar", async () => {
  await applyPhoneApps();
  expect(await screen.findByText("Desinstalar en el móvil (2 apps)")).toBeInTheDocument();
  // Una vez en la lista de resultados y otra en el bloque.
  expect(screen.getAllByText("Taobao")).toHaveLength(2);
  expect(screen.getAllByText("Falta desinstalarla en el móvil")).toHaveLength(2);
  expect(screen.getByRole("button", { name: "Empezar" })).toBeInTheDocument();
  // Hasta que el usuario empieza, no se abre ninguna ventana en el móvil.
  expect(api.phoneUninstallStart).not.toHaveBeenCalled();
});

test("el bloque de desinstalar en el móvil también lo ve Novato y avisa de Aceptar con el nombre", async () => {
  await applyPhoneApps("novato");
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenCalledWith(TAOBAO);
  expect(screen.getByRole("button", { name: "Ya lo he aceptado" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Saltar esta app" })).toBeInTheDocument();
  // Mientras se espera, el historial y el resto de pasos no se pueden abrir.
  expect(useStore.getState().writing).toBe(true);
  expect(screen.getByRole("button", { name: "Continuar con las notificaciones" })).toBeDisabled();
});

test("sondea cada 2 s, pasa a la siguiente app cuando se va y resume al final", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  await tickPoll();
  expect(api.phoneUninstallPoll).toHaveBeenCalledTimes(1);
  expect(api.phoneUninstallPoll).toHaveBeenCalledWith(TAOBAO);
  await tickPoll();
  expect(api.phoneUninstallPoll).toHaveBeenCalledTimes(2);
  expect(api.phoneUninstallFinish).not.toHaveBeenCalled();

  // El usuario acepta: la app ya no está.
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, false);
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Vivo Smart Remote")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenLastCalledWith(VHOME);

  // La segunda no se acepta: «Saltar esta app».
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("still_installed");
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Saltar esta app" }));
  });
  expect(api.phoneUninstallFinish).toHaveBeenLastCalledWith(VHOME, true);
  expect(await screen.findByText("1 desinstalada en el móvil, 1 desactivada")).toBeInTheDocument();
  // El post-check llega una sola vez, después de la última app.
  expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(1);
  expect(useStore.getState().writing).toBe(false);
  // La lista de resultados refleja lo que pasó con cada app.
  expect(screen.getByText("Desinstalada en el móvil")).toBeInTheDocument();
  expect(screen.getByText("Desactivada (no la desinstalaste)")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar con las notificaciones" })).toBeEnabled();
  // Ya no se sigue sondeando.
  const polls = vi.mocked(api.phoneUninstallPoll).mock.calls.length;
  await tickPoll(30_000);
  expect(api.phoneUninstallPoll).toHaveBeenCalledTimes(polls);
});

test("«Ya lo he aceptado» comprueba al momento, sin esperar a los 2 s", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  expect(api.phoneUninstallPoll).not.toHaveBeenCalled();
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Ya lo he aceptado" }));
  });
  expect(api.phoneUninstallPoll).toHaveBeenCalledTimes(1);
  expect(screen.getByText("Todavía no se ha desinstalado. Pulsa «Aceptar» en el móvil.")).toBeInTheDocument();
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Ya lo he aceptado" }));
  });
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, false);
});

test("a los 60 s sin respuesta se da por saltada y se sigue con la siguiente", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  await tickPoll(58_000);
  expect(api.phoneUninstallFinish).not.toHaveBeenCalled();
  await tickPoll(2000);
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, true);
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Vivo Smart Remote")).toBeInTheDocument();
});

test("un error al abrir la ventana se ve y no frena a las demás", async () => {
  await applyPhoneApps();
  vi.mocked(api.phoneUninstallStart).mockRejectedValueOnce("No se pudo abrir la ventana de desinstalar: error");
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Vivo Smart Remote")).toBeInTheDocument();
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  expect(await screen.findByText(/No se pudo desinstalar Taobao: No se pudo abrir la ventana/)).toBeInTheDocument();
  expect(screen.getByText("1 desinstalada en el móvil, 1 con error")).toBeInTheDocument();
});

test("los resultados se emparejan por paquete, no por posición", async () => {
  // El orden de los resultados no es el del plan y uno no está en el plan.
  await applyPhoneApps("novato", phoneOutcome([VHOME, "com.otra.app", TAOBAO]));
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  expect(await screen.findByText("Desinstalar en el móvil (3 apps)")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Vivo Smart Remote")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenLastCalledWith(VHOME);
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar com.otra.app")).toBeInTheDocument();
  await tickPoll();
  expect(await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenLastCalledWith(TAOBAO);
});

test("sin móvil durante la espera para y vuelve a Conectar", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  vi.mocked(api.phoneUninstallPoll).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.`);
  await tickPoll();
  expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
  expect(screen.getByText(/Se ha perdido la conexión con el móvil a mitad de las desinstalaciones/)).toBeInTheDocument();
  expect(api.phoneUninstallFinish).not.toHaveBeenCalled();
  expect(api.phoneUninstallPostcheck).not.toHaveBeenCalled();
  expect(useStore.getState().writing).toBe(false);
});

test("un error de lectura al sondear se ve y se sigue intentando", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  vi.mocked(api.phoneUninstallPoll).mockRejectedValueOnce("No se pudo leer el móvil: tiempo agotado");
  await tickPoll();
  expect(screen.getByText("No se puede comprobar el móvil ahora: No se pudo leer el móvil: tiempo agotado")).toBeInTheDocument();
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, false);
});

test("al salir de la pantalla se limpian los temporizadores", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  await tickPoll();
  const polls = vi.mocked(api.phoneUninstallPoll).mock.calls.length;
  cleanup();
  await tickPoll(10_000);
  expect(api.phoneUninstallPoll).toHaveBeenCalledTimes(polls);
  expect(api.phoneUninstallFinish).not.toHaveBeenCalled();
  expect(useStore.getState().writing).toBe(false);
});

test("una alerta roja del post-check para todo y no lleva al informe", async () => {
  await applyPhoneApps();
  const alert: api.StopReason = { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } };
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue({
    postcheck: { problems: [{ kind: "system_ui_down" }] },
    stopped: alert,
    batch: 7,
  });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Vivo Smart Remote");
  await tickPoll();
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(useStore.getState().lastStop).toMatchObject({ lastBatch: 7 });
  expect(screen.getByRole("button", { name: "Restaurar el último lote" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con las notificaciones" })).not.toBeInTheDocument();
});

test("si la limpieza se paró, no se ofrece desinstalar en el móvil", async () => {
  const stopped: api.StopReason = { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } };
  await applyPhoneApps("novato", phoneOutcome([TAOBAO], { stopped, batches: [3] }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.queryByText(/Desinstalar en el móvil/)).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
});

test("sin apps de /data/preload no hay bloque", async () => {
  vi.mocked(api.applyDebloat).mockResolvedValue(ok(["com.facebook.appmanager"]));
  setup("novato");
  await applyAndConfirm(3);
  await screen.findByRole("button", { name: "Continuar con las notificaciones" });
  expect(screen.queryByText(/Desinstalar en el móvil/)).not.toBeInTheDocument();
});

test("Intermedio ve en el plan que se desinstala en el móvil", async () => {
  vi.mocked(api.debloatPlan).mockResolvedValue(phonePlan);
  setup("intermedio");
  expect((await screen.findAllByText("Se desinstala en el móvil")).length).toBe(2);
  expect(screen.getAllByText("am start -a android.intent.action.DELETE -d package:com.taobao.taobao")).toHaveLength(1);
});

test("un fallo del historial al abrir la ventana para la tanda como la limpieza", async () => {
  await applyPhoneApps();
  vi.mocked(api.phoneUninstallStart).mockRejectedValueOnce(`${api.JOURNAL_FAILED_PREFIX}: disco lleno`);
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  expect(
    await screen.findByText(
      "No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros.",
    ),
  ).toBeInTheDocument();
  expect(useStore.getState().lastStop).toMatchObject({ stop: { kind: "journal_failed" } });
  // No sigue con la otra app ni se enseña como un simple «con error».
  expect(api.phoneUninstallStart).toHaveBeenCalledTimes(1);
  expect(screen.queryByText(/con error/)).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con las notificaciones" })).not.toBeInTheDocument();
  expect(useStore.getState().writing).toBe(false);
});

test("un fallo del historial al cerrar una app también para la tanda", async () => {
  await applyPhoneApps();
  vi.mocked(api.phoneUninstallFinish).mockRejectedValueOnce(`${api.JOURNAL_FAILED_PREFIX}: disco lleno`);
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  await tickPoll();
  await waitFor(() => expect(useStore.getState().lastStop).toMatchObject({ stop: { kind: "journal_failed" } }));
  expect(api.phoneUninstallStart).toHaveBeenCalledTimes(1);
  // Lo ya mandado se comprueba antes de parar.
  expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(1);
});

test("con el móvil perdido no se puede continuar a las notificaciones", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  vi.mocked(api.phoneUninstallPoll).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.`);
  await tickPoll();
  expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar con las notificaciones" })).toBeDisabled();
});

test("una alerta roja que viene del historial (sin problemas guardados) lo explica y ofrece restaurar", async () => {
  useStore.setState({ ...initialState(), level: "novato" });
  useStore.getState().setLastStop({ serial: "R5CT123", stop: { kind: "red_alert", detail: { problems: [] } }, lastBatch: 3 });
  render(<Debloat />);
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  expect(
    screen.getByText("La última vez hubo una alerta roja con este móvil y todavía no se ha restaurado todo lo que cambió."),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Restaurar todo" })).toBeInTheDocument();
  expect(api.debloatPlan).not.toHaveBeenCalled();
});

// ---- Lotes, «Parar aquí» y «Empezar» otra vez (desinstalar en el móvil) --------------------

const many = Array.from({ length: 10 }, (_, i) => `com.preload.app${i}`);

async function applyManyPhoneApps() {
  vi.mocked(api.debloatPlan).mockResolvedValue({
    items: many.map((p) => item(p, null, 2, on, "uninstall_on_phone")),
    kept: [],
    protected_count: 10,
  });
  vi.mocked(api.applyDebloat).mockResolvedValue(phoneOutcome(many));
  setup("novato");
  await applyAndConfirm(10);
}

test("con más de 8 apps se comprueba el móvil cada 8 y al final", async () => {
  await applyManyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  for (let i = 0; i < 10; i++) {
    await screen.findByText(`Pulsa «Aceptar» en el móvil para desinstalar ${many[i]}`);
    if (i < 8) expect(api.phoneUninstallPostcheck).not.toHaveBeenCalled();
    else expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(1);
    await tickPoll();
  }
  await screen.findByText("10 desinstaladas en el móvil");
  expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(2);
  // Todas se fueron: no hay nada que volver a empezar.
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
});

test("una alerta roja tras las primeras 8 para la tanda: la novena ni se abre", async () => {
  await applyManyPhoneApps();
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue({
    postcheck: { problems: [{ kind: "system_ui_down" }] },
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    batch: 7,
  });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  vi.mocked(api.phoneUninstallPoll).mockResolvedValue("gone");
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  for (let i = 0; i < 8; i++) {
    await screen.findByText(`Pulsa «Aceptar» en el móvil para desinstalar ${many[i]}`);
    await tickPoll();
  }
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenCalledTimes(8);
  expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(1);
  expect(useStore.getState().lastStop).toMatchObject({ lastBatch: 7 });
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
});

test("si falla la comprobación a mitad de tanda no se ofrece «Empezar» hasta que una salga bien", async () => {
  await applyManyPhoneApps();
  vi.mocked(api.phoneUninstallPostcheck).mockRejectedValue("adb no responde");
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  // Las 8 primeras no se aceptan: siguen instaladas.
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  for (let i = 0; i < 8; i++) {
    await screen.findByText(`Pulsa «Aceptar» en el móvil para desinstalar ${many[i]}`);
    fireEvent.click(screen.getByRole("button", { name: "Saltar esta app" }));
  }
  expect(await screen.findByText("No se pudo comprobar el móvil: adb no responde")).toBeInTheDocument();
  expect(api.phoneUninstallStart).toHaveBeenCalledTimes(8);
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
  // Comprobar otra vez: si sigue fallando, tampoco.
  fireEvent.click(screen.getByRole("button", { name: "Comprobar otra vez" }));
  await waitFor(() => expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(2));
  expect(await screen.findByText("No se pudo comprobar el móvil: adb no responde")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Empezar" })).not.toBeInTheDocument();
  // Cuando sale bien, vuelve a ofrecer las que siguen instaladas.
  vi.mocked(api.phoneUninstallPostcheck).mockResolvedValue(postcheckOk);
  fireEvent.click(screen.getByRole("button", { name: "Comprobar otra vez" }));
  expect(await screen.findByRole("button", { name: "Empezar" })).toBeInTheDocument();
  expect(screen.queryByText(/No se pudo comprobar el móvil/)).not.toBeInTheDocument();
  expect(screen.getByText("Siguen instaladas 10 apps. Puedes volver a intentarlo:")).toBeInTheDocument();
});

test("«Parar aquí» desactiva la app de ahora, comprueba el móvil y deja empezar otra vez con las que siguen", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  fireEvent.click(screen.getByRole("button", { name: "Parar aquí" }));
  await waitFor(() => expect(api.phoneUninstallPostcheck).toHaveBeenCalledTimes(1));
  expect(api.phoneUninstallFinish).toHaveBeenCalledWith(TAOBAO, true);
  // La segunda no se abre.
  expect(api.phoneUninstallStart).toHaveBeenCalledTimes(1);
  expect(await screen.findByText("1 desactivada")).toBeInTheDocument();
  // Siguen las dos en el móvil (leído del móvil, no de la lista vieja).
  expect(screen.getByText("Siguen instaladas 2 apps. Puedes volver a intentarlo:")).toBeInTheDocument();
  expect(api.phoneUninstallPoll).toHaveBeenCalledWith(TAOBAO);
  expect(api.phoneUninstallPoll).toHaveBeenCalledWith(VHOME);
  expect(useStore.getState().writing).toBe(false);

  // «Empezar» otra vez: ahora Vivo Smart Remote ya no está.
  vi.mocked(api.phoneUninstallPoll).mockImplementation(async (pkg) => (pkg === VHOME ? "gone" : "still_installed"));
  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  expect(api.phoneUninstallStart).toHaveBeenLastCalledWith(TAOBAO);
  expect(screen.getByText("App 1 de 2")).toBeInTheDocument();
});

test("al volver a empezar solo salen las que el móvil dice que siguen", async () => {
  await applyPhoneApps();
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(await screen.findByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  // Taobao se salta; mientras, el usuario desinstaló Vivo Smart Remote por su cuenta.
  vi.mocked(api.phoneUninstallPoll).mockImplementation(async (pkg) => (pkg === VHOME ? "gone" : "still_installed"));
  fireEvent.click(screen.getByRole("button", { name: "Parar aquí" }));
  expect(await screen.findByText("Sigue instalada 1 app. Puedes volver a intentarlo:")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Empezar" }));
  await screen.findByText("Pulsa «Aceptar» en el móvil para desinstalar Taobao");
  expect(screen.getByText("App 1 de 1")).toBeInTheDocument();
});

test("el buscador y los filtros de Limpieza filtran sin perder la selección", async () => {
  setup("intermedio");
  await screen.findByText("Facebook App Manager");

  // Filtrar por texto encuentra por paquete y oculta el resto.
  const search = screen.getByRole("searchbox", { name: "Buscar en la lista de limpieza" });
  fireEvent.change(search, { target: { value: "bixby" } });
  expect(screen.queryByText("Facebook App Manager")).not.toBeInTheDocument();
  expect(screen.getByText("Bixby")).toBeInTheDocument();

  // Sin coincidencias muestra aviso y botón de limpiar filtro.
  fireEvent.change(search, { target: { value: "inexistente-xyz" } });
  expect(screen.getByText("Ninguna app coincide con ese filtro.")).toBeInTheDocument();
  fireEvent.click(screen.getAllByRole("button", { name: "Limpiar filtro" })[0]);
  expect(screen.getByText("Facebook App Manager")).toBeInTheDocument();

  // Filtro «Bloqueadas» deja solo las bloqueadas.
  fireEvent.click(screen.getByRole("button", { name: "Bloqueadas" }));
  expect(screen.queryByText("Facebook App Manager")).not.toBeInTheDocument();
  expect(screen.getByText("Samsung Internet")).toBeInTheDocument();

  // Al volver a «Todas», el contador de seleccionadas sigue intacto.
  fireEvent.click(screen.getByRole("button", { name: "Todas" }));
  expect(screen.getByRole("button", { name: "Quitar 3 apps" })).toBeInTheDocument();
});

test("con apps marcadas ocultas por el filtro Limpieza avisa antes de aplicar y al confirmar", async () => {
  setup("intermedio");
  await screen.findByText("Facebook App Manager");
  expect(screen.queryByText(/ocultas? por el filtro/)).not.toBeInTheDocument();

  // Buscar «consejos» esconde las otras dos marcadas, que se quitarían igual.
  const search = screen.getByRole("searchbox", { name: "Buscar en la lista de limpieza" });
  fireEvent.change(search, { target: { value: "consejos" } });
  expect(screen.getByText("2 apps en «Quitar» ocultas por el filtro: también se quitarán")).toBeInTheDocument();

  // El aviso sigue a la vista en la confirmación.
  fireEvent.click(screen.getByRole("button", { name: "Quitar 3 apps" }));
  const warn = screen.getByText("2 apps en «Quitar» ocultas por el filtro: también se quitarán").closest("div")!;

  // Limpiar el filtro devuelve las filas, con la selección intacta, y quita el aviso.
  fireEvent.click(within(warn).getByRole("button", { name: "Limpiar filtro" }));
  expect(screen.queryByText(/ocultas? por el filtro/)).not.toBeInTheDocument();
  expect(screen.getByText("Facebook App Manager")).toBeInTheDocument();
  expect(search).toHaveValue("");
});

test("si el filtro solo oculta apps sin marcar, Limpieza no avisa", async () => {
  setup("intermedio");
  await screen.findByText("Facebook App Manager");
  fireEvent.click(screen.getByRole("button", { name: "Para quitar" }));
  expect(screen.queryByText("Bixby")).not.toBeInTheDocument();
  expect(screen.queryByText(/ocultas? por el filtro/)).not.toBeInTheDocument();
});

const rowOf = (name: string) => screen.getByText(name).closest("li")!;

test("la etiqueta de cada fila sigue al deslizador", async () => {
  setup("intermedio");
  await screen.findByText("Bixby");
  // Grupo 3: viene en «Mantener» y no dice que se quite.
  expect(within(rowOf("Bixby")).getByText("Se mantiene")).toBeInTheDocument();
  expect(within(rowOf("Bixby")).queryByText("Se desactiva")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Quitar Bixby" }));
  expect(within(rowOf("Bixby")).getByText("Se desactiva")).toBeInTheDocument();
  // Grupo 2: viene en «Quitar»; al mantenerla deja de decir que se desinstala.
  const tips = screen.getByRole("switch", { name: "Quitar Consejos" });
  expect(tips).toBeChecked();
  fireEvent.click(tips);
  expect(within(rowOf("Consejos")).getByText("Se mantiene")).toBeInTheDocument();
  expect(within(rowOf("Consejos")).queryByText("Se desinstala")).not.toBeInTheDocument();
});

test("una app bloqueada dice que no se toca y no tiene deslizador", async () => {
  setup("intermedio");
  await screen.findByText("Samsung Internet");
  const row = within(rowOf("Samsung Internet"));
  expect(row.getByText("No se toca")).toBeInTheDocument();
  expect(row.queryByText("Se desinstala")).not.toBeInTheDocument();
  expect(row.queryByRole("switch")).not.toBeInTheDocument();
});

test("con todo en Mantener no dice que no haya nada que quitar", async () => {
  setup("novato");
  await screen.findByText("Consejos");
  for (const sw of screen.getAllByRole("switch")) fireEvent.click(sw);
  expect(screen.getByText("Todas las apps están en «Mantener»: no se quitará nada.")).toBeInTheDocument();
  expect(screen.queryByText("No hay nada que quitar en tu móvil con este nivel.")).not.toBeInTheDocument();
});

test("con el filtro «Para quitar», mantener una app la saca de la lista y baja el recuento", async () => {
  setup("intermedio");
  await screen.findByText("Consejos");
  fireEvent.click(screen.getByRole("button", { name: "Para quitar" }));
  fireEvent.click(screen.getByRole("switch", { name: "Quitar Consejos" }));
  expect(screen.queryByText("Consejos")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Quitar 2 apps" })).toBeInTheDocument();
});

test("cada app lleva su etiqueta de UAD-ng y no cambia lo que se va a quitar", async () => {
  vi.mocked(api.debloatPlan).mockResolvedValue({
    ...plan,
    items: plan.items.map((it) => (it.name === "Bixby" ? { ...it, system: null } : it)),
  });
  vi.mocked(api.safetyLabels).mockResolvedValue({
    available: true,
    labels: {
      "com.facebook.appmanager": "recommended",
      "com.samsung.android.ardrawing": "advanced",
      "com.samsung.android.app.tips": "expert",
      "com.sec.android.app.sbrowser": "unsafe",
    },
  });
  setup("intermedio");
  expect(await screen.findByText("Facebook App Manager")).toBeInTheDocument();
  await waitFor(() => expect(within(rowOf("Facebook App Manager")).getByText("Recomendada")).toBeInTheDocument());
  expect(within(rowOf("AR Doodle")).getByText("Avanzada")).toBeInTheDocument();
  expect(within(rowOf("Consejos")).getByText("Experta")).toBeInTheDocument();
  expect(within(rowOf("Consejos")).getByText("Sistema")).toBeInTheDocument();
  expect(within(rowOf("Samsung Internet")).getByText("No segura")).toBeInTheDocument();
  expect(within(rowOf("Bixby")).getByText("Sin clasificar")).toBeInTheDocument();
  expect(within(rowOf("Bixby")).queryByText("Sistema")).not.toBeInTheDocument();
  expect(api.safetyLabels).toHaveBeenCalledWith(plan.items.map((it) => it.package));
  // La selección sigue siendo la del plan, también en una «Experta».
  expect(screen.getByRole("switch", { name: "Quitar Consejos" })).toBeChecked();
  expect(screen.getByRole("switch", { name: "Quitar Bixby" })).not.toBeChecked();
  expect(screen.getByRole("button", { name: "Quitar 3 apps" })).toBeEnabled();
  expect(screen.getByText("¿Qué significan las etiquetas?")).toBeInTheDocument();
});

test("una app que UAD-ng no conoce y no es del sistema sale como «App normal»", async () => {
  vi.mocked(api.debloatPlan).mockResolvedValue({
    ...plan,
    items: plan.items.map((it) =>
      ["Bixby", "Facebook App Manager"].includes(it.name ?? "") ? { ...it, system: false } : it,
    ),
  });
  vi.mocked(api.safetyLabels).mockResolvedValue({
    available: true,
    labels: { "com.facebook.appmanager": "expert" },
  });
  setup("intermedio");
  expect(await screen.findByText("Facebook App Manager")).toBeInTheDocument();
  await waitFor(() => expect(within(rowOf("Bixby")).getByText("App normal")).toBeInTheDocument());
  expect(within(rowOf("Bixby")).queryByText("Sin clasificar")).not.toBeInTheDocument();
  // El nivel de la comunidad manda, aunque no sea del sistema.
  expect(within(rowOf("Facebook App Manager")).getByText("Experta")).toBeInTheDocument();
  expect(within(rowOf("Facebook App Manager")).queryByText("App normal")).not.toBeInTheDocument();
  // Una del sistema que no está en la lista sigue sin clasificar.
  expect(within(rowOf("Consejos")).getByText("Sin clasificar")).toBeInTheDocument();
});

test("mientras llegan las etiquetas la lista ya se puede usar, sin decir «Sin clasificar»", async () => {
  vi.mocked(api.safetyLabels).mockReturnValue(new Promise(() => {}));
  setup("novato");
  expect(await screen.findByRole("button", { name: "Quitar 3 apps" })).toBeEnabled();
  expect(within(rowOf("Consejos")).queryByText("Sin clasificar")).not.toBeInTheDocument();
  expect(within(rowOf("Consejos")).getByText("Sistema")).toBeInTheDocument();
});

test.each([
  ["sin lista", () => vi.mocked(api.safetyLabels).mockResolvedValueOnce({ available: false, labels: {} })],
  ["con un error", () => vi.mocked(api.safetyLabels).mockRejectedValueOnce("x")],
])("%s avisa, deja limpiar y se puede reintentar", async (_, fail) => {
  fail();
  setup("novato");
  expect(await screen.findByText(/No se han podido descargar las etiquetas/)).toBeInTheDocument();
  expect(within(rowOf("Consejos")).queryByText("Sin clasificar")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Quitar 3 apps" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(within(rowOf("Consejos")).getByText("Sin clasificar")).toBeInTheDocument());
  expect(screen.queryByText(/No se han podido descargar las etiquetas/)).not.toBeInTheDocument();
});

test("sin perfil propio explica de dónde sale la lista", async () => {
  vi.mocked(api.debloatPlan).mockResolvedValue({ ...plan, generic: true, uad_missing: false });
  setup();
  expect(await screen.findByText(/Este móvil no tiene perfil propio/)).toBeInTheDocument();
  expect(screen.queryByText(/No se ha podido descargar la lista/)).not.toBeInTheDocument();
});

test("sin perfil propio ni lista de UAD-ng avisa, deja reintentar y seguir", async () => {
  vi.mocked(api.debloatPlan)
    .mockResolvedValueOnce({ items: [], kept: [], protected_count: 20, generic: true, uad_missing: true })
    .mockResolvedValue({ ...plan, generic: true, uad_missing: false });
  setup();
  expect(await screen.findByText(/No se ha podido descargar la lista/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar con las notificaciones" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  expect(await screen.findByText("Facebook App Manager")).toBeInTheDocument();
  expect(screen.queryByText(/No se ha podido descargar la lista/)).not.toBeInTheDocument();
});
