import { render, screen, fireEvent, waitFor, within, act } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import History from "./History";
import * as api from "../api";
import { useStore, initialState, type LastStop } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const installed = { installed: true, disabled: false };

function change(
  id: number,
  batch: number,
  pkg: string,
  name: string | null,
  status: api.ChangeStatus,
  restored = false,
  action: api.Action = "uninstall",
): api.HistoryItem {
  return {
    entry: {
      id,
      batch,
      ts: `2026-12-13T1${batch}:00:00Z`,
      session: "20261213-100000",
      package: pkg,
      name,
      action,
      original: installed,
      status,
    },
    restored,
  };
}

const done = (fallback = false): api.ChangeStatus => ({
  kind: "done",
  detail: { after: { installed: fallback, disabled: fallback }, fallback },
});

const view: api.HistoryView = {
  items: [
    change(1, 1, "com.facebook.appmanager", "Facebook App Manager", done()),
    change(2, 1, "com.samsung.android.ardrawing", "AR Doodle", done(true)),
    change(3, 1, "com.samsung.android.app.tips", "Consejos", {
      kind: "protected",
      detail: { detail: "Failure [DELETE_FAILED_INTERNAL_ERROR]" },
    }),
    change(4, 2, "com.samsung.android.bixby.agent", "Bixby", { kind: "pending" }, false, "disable"),
    change(5, 2, "com.samsung.android.game.gos", "Game Optimizing", done(), true),
    change(6, 2, "com.samsung.android.kidsinstaller", null, { kind: "failed", detail: { detail: "timeout" } }),
    // Lote sin nada que deshacer: protegido y ya restaurado.
    change(7, 3, "com.samsung.android.app.spage", "Samsung Free", {
      kind: "protected",
      detail: { detail: "SecurityException" },
    }),
    change(8, 3, "com.samsung.android.arzone", "AR Zone", done(), true),
  ],
  tweaks: [], skipped_lines: 0, alert: null,
};

const okOutcome = (restored: string[]): api.RestoreOutcome => ({
  restored,
  failed: [],
  postcheck: { problems: [] },
  stopped: null,
});

function setup() {
  useStore.setState({ ...initialState(), historyOpen: true });
  render(<History />);
}

const row = (name: string) => screen.getByText(name).closest("li")!;
const batchCard = (n: number) => screen.getByRole("heading", { name: new RegExp(`^Lote ${n} ·`) }).closest("section")!;

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.history).mockResolvedValue(view);
});

test("una alerta roja que el PC ve sin resolver sale en rojo con sus botones de restaurar", async () => {
  // Una tanda de instalaciones: no hay cambios ni ajustes a la vista, solo la alerta.
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: 2 });
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["com.herrkaizer.solcube"]));
  setup();
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByText("No reinicies el móvil.")).toBeInTheDocument();
  expect(
    screen.queryByText("Restaura antes de reiniciar si algo va mal. Funciona mientras el móvil esté conectado."),
  ).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Restaurar todo" })).toBeInTheDocument();
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  fireEvent.click(screen.getByRole("button", { name: "Restaurar el último lote" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "batch", detail: 2 }));
  await waitFor(() => expect(screen.queryByText("Algo no va bien.")).not.toBeInTheDocument());
});

test("los cambios pendientes salen como 'Sin confirmar'", async () => {
  setup();
  expect(await screen.findByText("Bixby")).toBeInTheDocument();
  expect(
    screen.getByText("Restaura antes de reiniciar si algo va mal. Funciona mientras el móvil esté conectado."),
  ).toBeInTheDocument();
  expect(within(row("Bixby")).getByText("Sin confirmar")).toBeInTheDocument();
  expect(within(row("Facebook App Manager")).getByText("Desinstalado")).toBeInTheDocument();
  expect(within(row("AR Doodle")).getByText("Desactivado (no se dejó desinstalar)")).toBeInTheDocument();
  expect(within(row("Consejos")).getByText("Protegido por el sistema")).toBeInTheDocument();
  expect(within(row("Game Optimizing")).getByText("Restaurado")).toBeInTheDocument();
  // Sin nombre sale el paquete.
  expect(within(row("com.samsung.android.kidsinstaller")).getByText("No se pudo cambiar")).toBeInTheDocument();
  // Lotes de más reciente a más antiguo.
  const headings = screen.getAllByRole("heading", { name: /^Lote \d+ ·/ }).map((h) => h.textContent);
  expect(headings.map((h) => h!.split(" ·")[0])).toEqual(["Lote 3", "Lote 2", "Lote 1"]);
  expect(screen.queryByText(/líneas? del historial/)).not.toBeInTheDocument();
});

test("deshacer un cambio llama a restore_changes con {kind:'change', id}", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["com.samsung.android.ardrawing"]));
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Deshacer AR Doodle" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "change", detail: 2 }));
  expect(await screen.findByText("Restaurado 1 cambio.")).toBeInTheDocument();
  // Tras restaurar se vuelve a leer el historial.
  // Al abrir, al comprobar la alerta tras restaurar y al recargar la lista.
  await waitFor(() => expect(api.history).toHaveBeenCalledTimes(3));
});

test("los protegidos y los ya restaurados no tienen 'Deshacer'", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome([]));
  setup();
  await screen.findByText("Bixby");
  for (const name of ["Consejos", "Game Optimizing", "Samsung Free", "AR Zone"]) {
    expect(within(row(name)).queryByRole("button")).not.toBeInTheDocument();
  }
  for (const name of ["Facebook App Manager", "AR Doodle", "Bixby", "com.samsung.android.kidsinstaller"]) {
    expect(within(row(name)).getByRole("button", { name: `Deshacer ${name}` })).toHaveTextContent("Deshacer");
  }
  // El lote 3 no tiene nada que deshacer.
  expect(within(batchCard(3)).queryByRole("button", { name: "Deshacer este lote" })).not.toBeInTheDocument();
  fireEvent.click(within(batchCard(1)).getByRole("button", { name: "Deshacer este lote" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "batch", detail: 1 }));
});

test("restaurar todo pide confirmación", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["a", "b"]));
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar todo" }));
  expect(api.restoreChanges).not.toHaveBeenCalled();
  const dialog = screen.getByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Volver" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(api.restoreChanges).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "Restaurar todo" }));
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Sí, restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  expect(api.restoreChanges).toHaveBeenCalledTimes(1);
  expect(await screen.findByText("Restaurados 2 cambios.")).toBeInTheDocument();
});

test("avisa de las líneas dañadas del historial", async () => {
  vi.mocked(api.history).mockResolvedValue({ ...view, tweaks: [], skipped_lines: 3, alert: null });
  setup();
  expect(
    await screen.findByText(
      "Hay 3 líneas del historial dañadas que no se pueden mostrar. Exporta los registros si necesitas revisarlas.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" })).toBeInTheDocument();
});

test("una alerta roja al restaurar muestra el panel rojo y nunca invita a reiniciar", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValueOnce({
    restored: ["com.samsung.android.ardrawing"],
    failed: [],
    postcheck: null,
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
  });
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Deshacer AR Doodle" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByText("No reinicies el móvil.")).toBeInTheDocument();
  expect(
    screen.getByText("La pantalla del sistema (barra de estado y ajustes rápidos) no está funcionando."),
  ).toBeInTheDocument();
  await waitFor(() => expect(api.history).toHaveBeenCalledTimes(2));
  const text = (document.body.textContent ?? "").replaceAll("No reinicies", "");
  expect(text).not.toMatch(/reinici/i);

  vi.mocked(api.restoreChanges).mockResolvedValueOnce(okOutcome([]));
  const panel = screen.getByText("Algo no va bien.").closest("[role=alert]") as HTMLElement;
  // El último lote con algo que deshacer es el 2.
  fireEvent.click(within(panel).getByRole("button", { name: "Restaurar el último lote" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenLastCalledWith({ kind: "batch", detail: 2 }));
});

test("si se pierde el móvil vuelve a Conectar el móvil y cierra el historial", async () => {
  vi.mocked(api.history).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo.`);
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Volver a conectar" }));
  const s = useStore.getState();
  expect(s.step).toBe("connect");
  expect(s.historyOpen).toBe(false);
});

test("con BUSY_ERROR o nada que restaurar muestra el aviso sin romperse", async () => {
  vi.mocked(api.restoreChanges).mockRejectedValueOnce(api.BUSY_ERROR);
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Deshacer Bixby" }));
  expect(await screen.findByText("Ya hay cambios en marcha. Espera a que terminen.")).toBeInTheDocument();
  vi.mocked(api.restoreChanges).mockRejectedValueOnce(api.NOTHING_TO_RESTORE_ERROR);
  fireEvent.click(screen.getByRole("button", { name: "Deshacer Bixby" }));
  expect(await screen.findByText("No hay cambios que restaurar.")).toBeInTheDocument();
  expect(screen.getByText("Bixby")).toBeInTheDocument();
});

test("'Cerrar el historial' vuelve al paso", async () => {
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Cerrar el historial" }));
  expect(useStore.getState().historyOpen).toBe(false);
});

test("muestra el panel rojo de una alerta pendiente del paso 6", async () => {
  useStore.setState({
    ...initialState(),
    historyOpen: true,
    lastStop: { serial: "R5CT123", stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } }, lastBatch: 2 },
  });
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["x"]));
  render(<History />);
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  await screen.findByText("Bixby");
  expect((document.body.textContent ?? "").replaceAll("No reinicies", "")).not.toMatch(/reinici/i);
  const panel = screen.getByText("Algo no va bien.").closest("[role=alert]") as HTMLElement;
  fireEvent.click(within(panel).getByRole("button", { name: "Restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  // Restaurar bien la resuelve: vuelve el aviso fijo.
  await waitFor(() => expect(useStore.getState().lastStop).toBeNull());
  expect(screen.queryByText("Algo no va bien.")).not.toBeInTheDocument();
  expect(
    screen.getByText("Restaura antes de reiniciar si algo va mal. Funciona mientras el móvil esté conectado."),
  ).toBeInTheDocument();
});

test("una restauración con paquetes que no vuelven no resuelve la alerta", async () => {
  const lastStop: LastStop = {
    serial: "R5CT123",
    stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    lastBatch: 2,
  };
  useStore.setState({ ...initialState(), historyOpen: true, lastStop });
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: [],
    failed: [["com.samsung.android.bixby.agent", "no volvió"]],
    postcheck: { problems: [] },
    stopped: null,
  });
  render(<History />);
  fireEvent.click(await screen.findByRole("button", { name: "Deshacer Bixby" }));
  expect(await screen.findByText("No se pudieron restaurar: com.samsung.android.bixby.agent")).toBeInTheDocument();
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
  expect(useStore.getState().lastStop).toEqual(lastStop);
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.queryByText("El móvil ha pasado la comprobación después de restaurar.")).not.toBeInTheDocument();
});

test("perder el móvil al restaurar deja la alerta pendiente y bloquea el enlace mientras restaura", async () => {
  const lastStop: LastStop = {
    serial: "R5CT123",
    stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    lastBatch: 2,
  };
  useStore.setState({ ...initialState(), historyOpen: true, lastStop });
  let finish!: (o: api.RestoreOutcome) => void;
  vi.mocked(api.restoreChanges).mockReturnValue(new Promise((r) => (finish = r)));
  render(<History />);
  fireEvent.click(await screen.findByRole("button", { name: "Deshacer Bixby" }));
  await waitFor(() => expect(useStore.getState().writing).toBe(true));
  await act(async () => finish({ restored: [], failed: [], postcheck: null, stopped: { kind: "device_lost" } }));
  expect(useStore.getState().writing).toBe(false);
  expect(
    screen.getByText(
      "Se ha perdido la conexión con el móvil a mitad de la restauración. Lo que ya se hizo está en el historial. Vuelve a conectarlo para seguir.",
    ),
  ).toBeInTheDocument();
  expect(useStore.getState().lastStop).toEqual(lastStop);
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().lastStop).toEqual(lastStop);
});

const tweakItem = (
  id: number,
  batch: number,
  tweak: api.Tweak,
  label: string,
  status: api.TweakStatus = { kind: "done" },
  restored = false,
): api.TweakItem => ({
  entry: {
    id, batch, ts: `2026-12-13T1${batch}:30:00Z`, session: "20261213-100000", step: "installer_bypass",
    tweak, original: { kind: "setting", detail: { kind: "value", value: "1" } }, status,
  },
  label,
  restored,
});

const tweakView = (): api.HistoryView => ({
  items: [change(1, 1, "com.facebook.appmanager", "Facebook App Manager", done())],
  tweaks: [
    tweakItem(2, 2, { kind: "setting", detail: { namespace: "global", key: "package_verifier_enable", value: "0" } },
      "Ajuste global/package_verifier_enable = 0"),
    tweakItem(3, 2, { kind: "doze_allow", detail: { package: "com.whatsapp" } },
      "com.whatsapp: fuera del ahorro de batería (Doze)", { kind: "pending" }),
    tweakItem(4, 2, { kind: "doze_allow", detail: { package: "com.tuya.smart" } },
      "com.tuya.smart: fuera del ahorro de batería (Doze)", { kind: "done" }, true),
  ],
  skipped_lines: 0,
  alert: null,
});

test("history_shows_tweaks_and_uninstall_checkbox", async () => {
  vi.mocked(api.history).mockResolvedValue(tweakView());
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["x"]));
  setup();
  const li = (text: string) => screen.getByText(text).closest("li")!;
  expect(await screen.findByText("Ajuste global/package_verifier_enable = 0")).toBeInTheDocument();
  expect(within(li("Ajuste global/package_verifier_enable = 0")).getByText("Hecho")).toBeInTheDocument();
  expect(within(li("com.whatsapp: fuera del ahorro de batería (Doze)")).getByText("Sin confirmar")).toBeInTheDocument();
  expect(within(li("com.tuya.smart: fuera del ahorro de batería (Doze)")).getByText("Restaurado")).toBeInTheDocument();
  // El ajuste restaurado no tiene «Deshacer»; los demás sí, con su etiqueta.
  expect(within(li("com.tuya.smart: fuera del ahorro de batería (Doze)")).queryByRole("button")).not.toBeInTheDocument();
  expect(
    within(li("com.whatsapp: fuera del ahorro de batería (Doze)")).getByRole("button", {
      name: "Deshacer com.whatsapp: fuera del ahorro de batería (Doze)",
    }),
  ).toBeInTheDocument();
  // Los ajustes y los cambios de paquetes comparten lotes.
  expect(within(batchCard(2)).getByText("Ajuste global/package_verifier_enable = 0")).toBeInTheDocument();

  // Deshacer un ajuste usa su id.
  fireEvent.click(screen.getByRole("button", { name: "Deshacer Ajuste global/package_verifier_enable = 0" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "change", detail: 2 }));

  // «Restaurar todo»: la casilla viene apagada y, marcada, pide desinstalar lo que instaló Globbie.
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar todo" }));
  const dialog = screen.getByRole("dialog");
  const box = within(dialog).getByRole("checkbox", { name: "Desinstalar también las apps que instaló Globbie" });
  expect(box).not.toBeChecked();
  fireEvent.click(box);
  fireEvent.click(within(dialog).getByRole("button", { name: "Sí, restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenLastCalledWith({ kind: "all" }, true));
});

test("sin marcar la casilla, restaurar todo no pide desinstalar", async () => {
  vi.mocked(api.history).mockResolvedValue(tweakView());
  vi.mocked(api.restoreChanges).mockResolvedValue(okOutcome(["x"]));
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar todo" }));
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Sí, restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  expect(api.restoreChanges).not.toHaveBeenCalledWith({ kind: "all" }, true);
});

test("un historial solo con ajustes no sale vacío", async () => {
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: tweakView().tweaks, skipped_lines: 0, alert: null });
  setup();
  expect(await screen.findByText("Ajuste global/package_verifier_enable = 0")).toBeInTheDocument();
  expect(screen.queryByText("Todavía no hay cambios en este móvil.")).not.toBeInTheDocument();
});

test("una app desinstalada en el móvil se ve como tal en el historial", async () => {
  vi.mocked(api.history).mockResolvedValue({
    items: [
      change(1, 1, "com.taobao.taobao", "Taobao", done(), false, "uninstall_on_phone"),
      change(2, 1, "com.vivo.vhome", "Vivo Smart Remote", done(true), false, "uninstall_on_phone"),
    ],
    tweaks: [],
    skipped_lines: 0,
    alert: null,
  });
  setup();
  expect(await within(await screen.findByText("Taobao").then((e) => e.closest("li")!)).findByText("Desinstalado en el móvil")).toBeInTheDocument();
  // Si el usuario no la aceptó, quedó desactivada.
  expect(within(row("Vivo Smart Remote")).getByText("Desactivado (no se dejó desinstalar)")).toBeInTheDocument();
});

test("el buscador y los filtros del Historial ocultan lotes vacíos y permiten limpiar", async () => {
  vi.mocked(api.history).mockResolvedValue({
    items: [
      change(1, 1, "com.facebook.appmanager", "Facebook App Manager", done(), true),
      change(2, 2, "com.samsung.android.bixby.agent", "Bixby", done(), false),
      change(3, 2, "com.vivo.protected", "Protegida", { kind: "protected", detail: { detail: "no" } }, false),
    ],
    tweaks: [],
    skipped_lines: 0,
    alert: null,
  });
  setup();
  await screen.findByText("Bixby");

  fireEvent.click(screen.getByRole("button", { name: "Restaurados" }));
  expect(screen.getByText("Facebook App Manager")).toBeInTheDocument();
  expect(screen.queryByText("Bixby")).not.toBeInTheDocument();
  expect(screen.queryByText("Protegida")).not.toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Protegidos" }));
  expect(screen.getByText("Protegida")).toBeInTheDocument();
  expect(screen.queryByText("Facebook App Manager")).not.toBeInTheDocument();

  const search = screen.getByRole("searchbox", { name: "Buscar en el historial" });
  fireEvent.change(search, { target: { value: "nada-que-ver" } });
  expect(screen.getByText("Ningún cambio coincide con ese filtro.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Limpiar filtro" }));
  expect(screen.getByText("Bixby")).toBeInTheDocument();
  expect(screen.getByText("Facebook App Manager")).toBeInTheDocument();
});

test("el botón Volver se deshabilita mientras se está restaurando", async () => {
  vi.mocked(api.history).mockResolvedValue({
    items: [change(1, 1, "com.samsung.android.bixby.agent", "Bixby", done(), false)],
    tweaks: [],
    skipped_lines: 0,
    alert: null,
  });
  let resolveRestore!: (v: api.RestoreOutcome) => void;
  vi.mocked(api.restoreChanges).mockImplementation(
    () =>
      new Promise<api.RestoreOutcome>((r) => {
        resolveRestore = r;
      }),
  );
  setup();
  await screen.findByText("Bixby");
  fireEvent.click(screen.getByRole("button", { name: "Deshacer Bixby" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Cerrar el historial" })).toBeDisabled());

  resolveRestore({
    restored: ["com.samsung.android.bixby.agent"],
    failed: [],
    stopped: null,
    postcheck: { problems: [] },
  });
  await waitFor(() => expect(screen.getByRole("button", { name: "Cerrar el historial" })).toBeEnabled());
});
