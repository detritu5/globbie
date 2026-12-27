import { render, screen, fireEvent, waitFor, within, act } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import InstallApps from "./InstallApps";
import * as api from "../api";
import { useStore, initialState } from "../state/store";
import type { Level } from "../api";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

function row(id: string, name: string, over: Partial<api.AppRow> = {}): api.AppRow {
  return {
    id, name, packages: [`pkg.${id}`], source: "github", priority: 1, status: "missing",
    preselected: true, locked: true, warning: null, marked: false, ...over,
  };
}

const rows: api.AppRow[] = [
  row("shevery", "Shevery"),
  row("installerx_revived", "InstallerX Revived", { status: "installed", preselected: false }),
  row("canta", "Canta", { priority: 2 }),
  row("shizucallrecorder", "ShizuCallRecorder", {
    source: "optional", priority: 255, preselected: false, locked: false,
    warning: "Grabar una llamada sin avisar puede ser ilegal.",
  }),
  row("callvault", "CallVault", {
    source: "optional", priority: 255, preselected: false, locked: false,
    warning: "Grabar una llamada sin avisar puede ser ilegal. Es una versión modificada (fork).",
  }),
  row("play_store", "Play Store", { source: "google", packages: ["com.android.vending"] }),
];

const gateOpen: api.Gate = { open: true, reasons: [] };
const guide = {
  id: "servicios-google", title: "Activar los servicios de Google",
  slides: [{
    illustration: "a.svg", title: "Abre Ajustes", body: ["Entra en Ajustes."], highlight: null,
    only_novato: false, open: null, check: null, wait_minutes: null, svg: "<svg/>",
  }],
};

const outcome = (results: [string, api.AppInstallResult][], over: Partial<api.InstallOutcome> = {}): api.InstallOutcome => ({
  results,
  stopped: null,
  last_postcheck: { problems: [] },
  batch: null,
  ...over,
});

let emit: ((p: api.AppInstallProgress) => void) | undefined;
const unlisten = vi.fn<() => void>();

function setup(level: Level = "novato", plan: Partial<api.InstallPlan> = {}) {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
    soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0, untouchable_present: 0,
    profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
    writes_allowed: true, installer_step: true,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  vi.mocked(api.installPlan).mockResolvedValue({ rows, gms_enabled: true, ...plan });
  return render(<InstallApps />);
}

const rowOf = (name: string) => screen.getByText(name).closest("li")!;

beforeEach(() => {
  vi.clearAllMocks();
  emit = undefined;
  // Tras restaurar se vuelve a preguntar al PC por la alerta: por defecto, ninguna.
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  vi.mocked(api.stepGate).mockResolvedValue(gateOpen);
  vi.mocked(api.keyboardChoices).mockResolvedValue([]);
  vi.mocked(api.getGuide).mockResolvedValue(guide);
  vi.mocked(api.onAppInstallProgress).mockImplementation(async (cb) => {
    emit = cb;
    return unlisten;
  });
  vi.mocked(api.onFileDrop).mockResolvedValue(vi.fn<() => void>());
});

afterEach(() => vi.useRealTimers());

test("novato_rows_are_locked", async () => {
  setup("novato");
  await screen.findByText("Shevery");
  // Novato no elige: ve lo que va a pasar, sin deslizador.
  expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  expect(within(rowOf("Shevery")).getByText("Se instalará")).toBeInTheDocument();
  expect(within(rowOf("Canta")).getByText("Se instalará")).toBeInTheDocument();
  expect(screen.getByText("Ya instalada")).toBeInTheDocument();
  expect(screen.getByText(/puede pedirte que confirmes cada instalación/)).toBeInTheDocument();
  // Novato no ve las apps opcionales.
  expect(screen.queryByText("Apps opcionales")).not.toBeInTheDocument();
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([
      ["shevery", { kind: "installed", message: "Shevery instalada." }],
      ["canta", { kind: "not_confirmed_on_phone", message: "Canta: sin confirmar en el móvil." }],
    ]),
  );
  fireEvent.click(screen.getByRole("button", { name: "Instalar 2 apps" }));
  await waitFor(() => expect(api.installApps).toHaveBeenCalledWith(["shevery", "canta"]));
  expect(await screen.findByText("Shevery instalada.")).toBeInTheDocument();
  expect(screen.getByText("Canta: sin confirmar en el móvil.")).toBeInTheDocument();
});

test("el progreso de la descarga solo cuenta con la forma del paso 4 y se suelta al salir", async () => {
  let release!: (v: api.InstallOutcome) => void;
  vi.mocked(api.installApps).mockReturnValue(new Promise((r) => (release = r)));
  const { unmount } = setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  await waitFor(() => expect(emit).toBeDefined());
  // La forma del paso 1 ({downloaded,total}) se ignora.
  act(() => emit!({ downloaded: 5, total: 10 } as unknown as api.AppInstallProgress));
  act(() => emit!({ id: "shevery", phase: "download", done: 1, total: 2, bytes: [50, 100] }));
  expect(await screen.findByText("Descargando: 50 %")).toBeInTheDocument();
  act(() => release(outcome([])));
  unmount();
  expect(unlisten).toHaveBeenCalled();
});

test("gms_off_shows_google_guide", async () => {
  setup("novato", { gms_enabled: false });
  expect(await screen.findByText("Abre Ajustes")).toBeInTheDocument();
  expect(api.getGuide).toHaveBeenCalledWith("vivo-originos7", "servicios-google");
  expect(screen.queryByRole("button", { name: "Abrir en Play Store" })).not.toBeInTheDocument();
  vi.mocked(api.installPlan).mockResolvedValue({ rows, gms_enabled: true });
  fireEvent.click(screen.getByRole("button", { name: "Ya lo he activado" }));
  expect(await screen.findByRole("button", { name: "Abrir en Play Store" })).toBeInTheDocument();
  expect(api.installPlan).toHaveBeenCalledTimes(2);
});

test("play_store_button_polls_until_installed", async () => {
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockResolvedValue(false);
  setup("novato");
  const button = await screen.findByRole("button", { name: "Abrir en Play Store" });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(button);
  await act(async () => {});
  expect(api.openPlayStore).toHaveBeenCalledWith("com.android.vending");
  expect(api.packageInstalled).not.toHaveBeenCalled();
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(1);
  expect(api.packageInstalled).toHaveBeenCalledWith("com.android.vending");
  expect(within(rowOf("Play Store")).queryByText("Ya instalada")).not.toBeInTheDocument();
  vi.mocked(api.packageInstalled).mockResolvedValue(true);
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(within(rowOf("Play Store")).getByText("Ya instalada")).toBeInTheDocument();
  // Ya no sigue preguntando.
  await act(async () => { vi.advanceTimersByTime(30000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(2);
});

test("play_store_that_does_not_open_says_so_and_does_not_wait", async () => {
  vi.mocked(api.openPlayStore).mockRejectedValue(
    "No se pudo abrir Play Store en el móvil: Error: Activity not started, unable to resolve Intent",
  );
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Abrir en Play Store" }));
  expect(await screen.findByText(/No se pudo abrir Play Store en el móvil/)).toBeInTheDocument();
  expect(screen.queryByText("Esperando a que se instale…")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Abrir en Play Store" })).toBeInTheDocument();
});

test("play_store_polling_gives_up_after_five_minutes_and_can_retry", async () => {
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockResolvedValue(false);
  setup("novato");
  const button = await screen.findByRole("button", { name: "Abrir en Play Store" });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(button);
  await act(async () => {});
  await act(async () => { vi.advanceTimersByTime(300_000); });
  expect(screen.getByText("No la veo instalada todavía")).toBeInTheDocument();
  const calls = vi.mocked(api.packageInstalled).mock.calls.length;
  await act(async () => { vi.advanceTimersByTime(30_000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(calls);
  expect(screen.getByRole("button", { name: "Volver a comprobar" })).toBeInTheDocument();
});

test("callvault_requires_warning_ack", async () => {
  vi.mocked(api.installApps).mockResolvedValue(outcome([]));
  setup("avanzado");
  const card = (await screen.findByText("Apps opcionales")).closest("section")!;
  expect(within(card).getByRole("radio", { name: "Ninguna" })).toBeChecked();
  fireEvent.click(within(card).getByRole("radio", { name: "CallVault" }));
  expect(screen.getByText(/Es una versión modificada/)).toBeInTheDocument();
  const install = screen.getByRole("button", { name: "Instalar 3 apps" });
  expect(install).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: /Entiendo y acepto/ }));
  expect(install).toBeEnabled();
  fireEvent.click(install);
  await waitFor(() =>
    expect(api.installApps).toHaveBeenCalledWith(expect.arrayContaining(["callvault"])),
  );
  expect(vi.mocked(api.installApps).mock.calls[0][0]).not.toContain("shizucallrecorder");
});

test("intermedio no ve CallVault pero sí ShizuCallRecorder", async () => {
  setup("intermedio");
  const card = (await screen.findByText("Apps opcionales")).closest("section")!;
  expect(within(card).getByRole("radio", { name: "ShizuCallRecorder" })).toBeInTheDocument();
  expect(within(card).queryByRole("radio", { name: "CallVault" })).not.toBeInTheDocument();
});

test("continue_disabled_until_gate_open", async () => {
  vi.mocked(api.stepGate).mockResolvedValue({
    open: false, reasons: ["Falta instalar InstallerX Revived o Shevery."],
  });
  setup("novato");
  expect(await screen.findByText("Falta instalar InstallerX Revived o Shevery.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

const prog = (over: Partial<api.DeviceProgress> = {}): api.DeviceProgress => ({
  steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "", ...over,
});

test("con la puerta cerrada se puede continuar igualmente tras confirmarlo", async () => {
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Falta Shevery: instálala en este paso."] });
  vi.mocked(api.forceStep).mockResolvedValue(prog({ steps: { install_apps: "done" }, forced_steps: ["install_apps"] }));
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Continuar igualmente" }));
  // Primero avisa; cancelar no hace nada.
  expect(screen.getByRole("alertdialog")).toHaveTextContent("Faltan cosas de este paso");
  fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  expect(api.forceStep).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Continuar igualmente" }));
  fireEvent.click(screen.getByRole("button", { name: "Sí, continuar igualmente" }));
  await waitFor(() => expect(api.forceStep).toHaveBeenCalledWith("install_apps"));
  await waitFor(() => expect(useStore.getState().step).toBe("installer_bypass"));
});

test("con la puerta abierta no se ofrece continuar igualmente", async () => {
  setup("novato");
  await waitFor(() => expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled());
  expect(screen.queryByRole("button", { name: "Continuar igualmente" })).not.toBeInTheDocument();
});

test("una app se puede marcar a mano como instalada y quitar la marca", async () => {
  vi.mocked(api.markAppInstalled).mockResolvedValue(prog({ manual_installed: ["shevery"] }));
  setup("novato");
  // InstallerX ya está instalada: no tiene botón.
  const installerx = (await screen.findByText("InstallerX Revived")).closest("li")!;
  expect(within(installerx).queryByRole("button", { name: /Márcala como instalada/ })).not.toBeInTheDocument();
  const shevery = screen.getByText("Shevery").closest("li")!;
  // Después de marcarla, el PC la devuelve marcada en el plan.
  vi.mocked(api.installPlan).mockResolvedValue({ rows: rows.map((r) => (r.id === "shevery" ? { ...r, marked: true } : r)), gms_enabled: true });
  fireEvent.click(within(shevery).getByRole("button", { name: /Márcala como instalada/ }));
  await waitFor(() => expect(api.markAppInstalled).toHaveBeenCalledWith("shevery", true));
  // Sale la etiqueta, no se vuelve a instalar y se puede desmarcar.
  const marked = (await screen.findByText("Marcada por ti como instalada")).closest("li")!;
  expect(within(marked).queryByText("Se instalará")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Instalar 1 app" })).toBeInTheDocument();
  fireEvent.click(within(marked).getByRole("button", { name: /^Quitar la marca/ }));
  await waitFor(() => expect(api.markAppInstalled).toHaveBeenCalledWith("shevery", false));
});

test("Continuar marca el paso hecho y pasa al paso 5", async () => {
  vi.mocked(api.markStep).mockResolvedValue({
    steps: { install_apps: "done" }, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "",
  });
  setup("novato");
  const go = await screen.findByRole("button", { name: "Continuar" });
  await waitFor(() => expect(go).toBeEnabled());
  fireEvent.click(go);
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("install_apps", "done"));
  await waitFor(() => expect(useStore.getState().step).toBe("installer_bypass"));
  expect(useStore.getState().stepStatus.install_apps).toBe("done");
});

test("el teclado de Novato con Gboard oficial se pone con un botón", async () => {
  vi.mocked(api.keyboardChoices).mockResolvedValue([
    { id: "ime.official", label: "Gboard", official: true, is_default: false },
    { id: "ime.mod", label: "Gboard modificado", official: false, is_default: false },
  ]);
  vi.mocked(api.setKeyboard).mockResolvedValue({ results: [], batches: [1], stopped: null, last_postcheck: null });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Poner Gboard" }));
  await waitFor(() => expect(api.setKeyboard).toHaveBeenCalledWith("ime.official"));
  expect(screen.queryByText("Gboard (otra versión)")).not.toBeInTheDocument();
});

test("un archivo soltado se instala y se muestra su resultado", async () => {
  let drop: ((paths: string[]) => void) | undefined;
  vi.mocked(api.onFileDrop).mockImplementation(async (cb) => {
    drop = cb;
    return vi.fn<() => void>();
  });
  vi.mocked(api.installDropped).mockResolvedValue({
    package: "com.google.android.apps.maps",
    result: { kind: "installed", message: "Maps instalada." },
    stopped: null,
    last_postcheck: { problems: [] },
    batch: null,
  });
  setup("novato");
  await screen.findByText(/Suelta aquí/);
  await waitFor(() => expect(drop).toBeDefined());
  await act(async () => drop!(["C:\\Descargas\\maps.apkm"]));
  expect(api.installDropped).toHaveBeenCalledWith("C:\\Descargas\\maps.apkm");
  expect(await screen.findByText("Maps instalada.")).toBeInTheDocument();
});

test("fix1_deselection_survives_a_reload", async () => {
  vi.mocked(api.installApps).mockResolvedValue(outcome([]));
  setup("intermedio");
  const canta = await screen.findByRole("switch", { name: "Instalar Canta" });
  const shevery = screen.getByRole("switch", { name: "Instalar Shevery" });
  expect(canta).toBeChecked();
  fireEvent.click(canta);
  expect(canta).not.toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Instalar 1 app" }));
  await waitFor(() => expect(api.installApps).toHaveBeenCalledWith(["shevery"]));
  await waitFor(() => expect(api.installPlan).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(screen.getByRole("button", { name: "Instalar 1 app" })).toBeEnabled());
  expect(screen.getByRole("switch", { name: "Instalar Canta" })).not.toBeChecked();
  expect(shevery).toBeChecked();
});

test("fix1_single_install_button_lives_in_tools_card", async () => {
  vi.mocked(api.installApps).mockResolvedValue(outcome([]));
  setup("avanzado");
  const tools = (await screen.findByText("Herramientas")).closest("section")!;
  const optional = screen.getByText("Apps opcionales").closest("section")!;
  expect(screen.getAllByRole("button", { name: /^Instalar \d+ apps?$/ })).toHaveLength(1);
  expect(within(optional).queryByRole("button", { name: /^Instalar \d+ apps?$/ })).not.toBeInTheDocument();
  fireEvent.click(within(optional).getByRole("radio", { name: "ShizuCallRecorder" }));
  fireEvent.click(within(tools).getByRole("button", { name: "Instalar 3 apps" }));
  await waitFor(() => expect(api.installApps).toHaveBeenCalledWith(["shevery", "canta", "shizucallrecorder"]));
});

test("fix1_polling_survives_parent_rerenders", async () => {
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockResolvedValue(false);
  setup("intermedio");
  const button = await screen.findByRole("button", { name: "Abrir en Play Store" });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(button);
  await act(async () => {});
  await act(async () => { vi.advanceTimersByTime(150_000); });
  // El padre se vuelve a pintar (cambia un estado suyo).
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  await act(async () => { vi.advanceTimersByTime(150_000); });
  expect(screen.getByText("No la veo instalada todavía")).toBeInTheDocument();
});

test("fix1_gate_failure_is_explained", async () => {
  vi.mocked(api.stepGate).mockRejectedValue(new Error("sin respuesta"));
  setup("novato");
  expect(await screen.findByText(/No se ha podido comprobar si puedes continuar/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("fix1_guide_failure_is_explained", async () => {
  vi.mocked(api.getGuide).mockRejectedValue(new Error("no existe"));
  setup("novato", { gms_enabled: false });
  expect(await screen.findByText(/No se ha podido abrir la guía/)).toBeInTheDocument();
});

test("fix1_polling_error_stops_the_row_and_shows_it", async () => {
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockRejectedValue(new Error("móvil desconectado"));
  setup("novato");
  const button = await screen.findByRole("button", { name: "Abrir en Play Store" });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(button);
  await act(async () => {});
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(screen.getByText(/móvil desconectado/)).toBeInTheDocument();
  await act(async () => { vi.advanceTimersByTime(30_000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(1);
});

test("fix1_unmount_releases_drop_listener_and_stops_polling", async () => {
  const dropUnlisten = vi.fn<() => void>();
  vi.mocked(api.onFileDrop).mockResolvedValue(dropUnlisten);
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockResolvedValue(false);
  const { unmount } = setup("novato");
  const button = await screen.findByRole("button", { name: "Abrir en Play Store" });
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  fireEvent.click(button);
  await act(async () => {});
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(1);
  unmount();
  await act(async () => {});
  expect(dropUnlisten).toHaveBeenCalled();
  await act(async () => { vi.advanceTimersByTime(30_000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(1);
});

test("fix1_keyboard_and_drop_set_writing_and_keyboard_buttons_lock_while_busy", async () => {
  vi.mocked(api.keyboardChoices).mockResolvedValue([
    { id: "ime.official", label: "Gboard", official: true, is_default: false },
  ]);
  let finish!: (o: api.TweakOutcome) => void;
  vi.mocked(api.setKeyboard).mockReturnValue(new Promise((r) => (finish = r)));
  vi.mocked(api.installApps).mockReturnValue(new Promise(() => {}));
  setup("novato");
  const set = await screen.findByRole("button", { name: "Poner Gboard" });
  fireEvent.click(set);
  await waitFor(() => expect(useStore.getState().writing).toBe(true));
  expect(screen.getByRole("button", { name: "Poner Gboard" })).toBeDisabled();
  await act(async () => finish({ results: [], batches: [1], stopped: null, last_postcheck: null }));
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
  // Instalando, el teclado también se bloquea.
  fireEvent.click(screen.getByRole("button", { name: "Instalar 2 apps" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Poner Gboard" })).toBeDisabled());
});

test("fix1_unknown_phase_falls_back_to_generic_text", async () => {
  vi.mocked(api.installApps).mockReturnValue(new Promise(() => {}));
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  await waitFor(() => expect(emit).toBeDefined());
  act(() => emit!({ id: "shevery", phase: "verify_sha_internal", done: 1, total: 2, bytes: null }));
  expect(await screen.findByText("Trabajando en ello…")).toBeInTheDocument();
  expect(screen.queryByText(/verify_sha_internal/)).not.toBeInTheDocument();
});

const redAlert: api.StopReason = { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } };

test("una alerta roja después de instalar para, ofrece restaurar y no deja continuar", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["shevery", { kind: "installed", message: "Shevery instalada." }]], { stopped: redAlert }),
  );
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByText("No reinicies el móvil.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Restaurar todo" })).toBeInTheDocument();
  expect(useStore.getState().lastStop).toMatchObject({ stop: { kind: "red_alert" } });
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Instalar 2 apps" })).toBeDisabled();
});

test("la parada de una tanda de instalaciones restaura ese lote y el PC decide si queda resuelta", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["solcube", { kind: "installed", message: "SolCube instalada." }]], { stopped: redAlert, batch: 3 }),
  );
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: ["com.herrkaizer.solcube"],
    failed: [],
    postcheck: { problems: [] },
    stopped: null,
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar el último lote" }));
  expect(useStore.getState().lastStop).toMatchObject({ lastBatch: 3 });
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "batch", detail: 3 }));
  await waitFor(() => expect(useStore.getState().lastStop).toBeNull());
  expect(api.history).toHaveBeenCalled();
});

test("si se pierde el móvil al instalar se ofrece volver a conectar", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["shevery", { kind: "failed", message: "Se perdió la conexión con el móvil." }]], {
      stopped: { kind: "device_lost" },
      last_postcheck: null,
    }),
  );
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  fireEvent.click(await screen.findByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().step).toBe("connect");
});

test("si la orden de instalar no encuentra el móvil también se ofrece volver a conectar", async () => {
  vi.mocked(api.installApps).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo y repite.`);
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
});

test("una alerta roja al poner el teclado para y no deja continuar", async () => {
  vi.mocked(api.keyboardChoices).mockResolvedValue([
    { id: "ime.official", label: "Gboard", official: true, is_default: false },
  ]);
  vi.mocked(api.setKeyboard).mockResolvedValue({
    results: [],
    batches: [4],
    stopped: redAlert,
    last_postcheck: { problems: [{ kind: "system_ui_down" }] },
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Poner Gboard" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(useStore.getState().lastStop).toMatchObject({ stop: { kind: "red_alert" }, lastBatch: 4 });
  expect(screen.getByRole("button", { name: "Restaurar el último lote" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("un fallo del historial al poner el teclado también para", async () => {
  vi.mocked(api.keyboardChoices).mockResolvedValue([
    { id: "ime.official", label: "Gboard", official: true, is_default: false },
  ]);
  vi.mocked(api.setKeyboard).mockResolvedValue({
    results: [],
    batches: [],
    stopped: { kind: "journal_failed", detail: "disco lleno" },
    last_postcheck: null,
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Poner Gboard" }));
  expect(
    await screen.findByText(
      "No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("una alerta roja después de instalar un archivo soltado también para", async () => {
  let drop: ((paths: string[]) => void) | undefined;
  vi.mocked(api.onFileDrop).mockImplementation(async (cb) => {
    drop = cb;
    return vi.fn<() => void>();
  });
  vi.mocked(api.installDropped).mockResolvedValue({
    package: "com.example.app",
    result: { kind: "installed", message: "Instalada." },
    stopped: redAlert,
    last_postcheck: { problems: [{ kind: "system_ui_down" }] },
    batch: 5,
  });
  setup("novato");
  await waitFor(() => expect(drop).toBeDefined());
  await act(async () => drop!(["C:\\a.apk", "C:\\b.apk"]));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  // El segundo archivo ya no se instala.
  expect(api.installDropped).toHaveBeenCalledTimes(1);
});

test("restaurar desde la parada del paso 4 la resuelve si queda limpio", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: ["Teclado"],
    failed: [],
    postcheck: { problems: [] },
    stopped: null,
  });
  setup("novato");
  await screen.findByRole("button", { name: "Instalar 2 apps" });
  act(() => useStore.getState().raiseStop(redAlert));
  fireEvent.click(await screen.findByRole("button", { name: "Restaurar todo" }));
  await waitFor(() => expect(api.restoreChanges).toHaveBeenCalledWith({ kind: "all" }));
  await waitFor(() => expect(useStore.getState().lastStop).toBeNull());
});

test("al buscar una fila que no coincide desaparece, las tarjetas vacías se ocultan y la selección sobrevive", async () => {
  setup("avanzado");
  await screen.findByRole("button", { name: "Instalar 2 apps" });

  // Desmarcamos Canta para comprobar que el estado de selección sobrevive al filtro.
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  expect(screen.getByRole("switch", { name: "Instalar Shevery" })).toBeChecked();
  expect(screen.getByRole("switch", { name: "Instalar Canta" })).not.toBeChecked();

  const search = screen.getByRole("searchbox", { name: "Buscar en las apps para instalar" });
  fireEvent.change(search, { target: { value: "shevery" } });
  expect(screen.getByText("Shevery")).toBeInTheDocument();
  expect(screen.queryByText("Canta")).not.toBeInTheDocument();
  // Opcionales no tiene coincidencias: la tarjeta entera se oculta.
  expect(screen.queryByRole("heading", { name: "Apps opcionales" })).not.toBeInTheDocument();

  // Al buscar algo que no coincide con nada, también se oculta Herramientas.
  fireEvent.change(search, { target: { value: "inexistente-xyz" } });
  expect(screen.queryByRole("heading", { name: "Herramientas" })).not.toBeInTheDocument();
  expect(screen.getByText("Ninguna app coincide con ese filtro.")).toBeInTheDocument();

  // Al limpiar el filtro vuelven todas las filas y la selección sigue intacta.
  fireEvent.click(screen.getAllByRole("button", { name: "Limpiar filtro" })[0]);
  expect(screen.getByText("Canta")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Apps opcionales" })).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: "Instalar Shevery" })).toBeChecked();
  expect(screen.getByRole("switch", { name: "Instalar Canta" })).not.toBeChecked();
});

test("con apps marcadas ocultas por el filtro muestra el aviso, el botón indica cuántas instalará y se puede limpiar", async () => {
  setup("intermedio");
  await screen.findByRole("button", { name: "Instalar 2 apps" });

  // Pulsamos «Instaladas»: Shevery y Canta (marcadas) quedan ocultas; InstallerX Revived sigue visible.
  fireEvent.click(screen.getByRole("button", { name: "Instaladas" }));
  expect(screen.getByText("InstallerX Revived")).toBeInTheDocument();
  expect(screen.queryByText("Shevery")).not.toBeInTheDocument();
  expect(screen.getByText("2 apps que se instalarán están ocultas por el filtro")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Instalar 2 apps" })).toBeEnabled();

  // El botón junto al aviso limpia el filtro y devuelve las filas ocultas.
  const warn = screen.getByText("2 apps que se instalarán están ocultas por el filtro").closest("div")!;
  fireEvent.click(within(warn).getByRole("button", { name: "Limpiar filtro" }));
  expect(screen.queryByText("2 apps que se instalarán están ocultas por el filtro")).not.toBeInTheDocument();
  expect(screen.getByText("Shevery")).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: "Instalar Shevery" })).toBeChecked();
});

test("si el filtro oculta CallVault, su aviso y su casilla siguen junto al botón de instalar", async () => {
  setup("avanzado");
  fireEvent.click(await screen.findByRole("radio", { name: "CallVault" }));
  expect(screen.getAllByRole("checkbox", { name: /Entiendo y acepto/ })).toHaveLength(1);

  const search = screen.getByRole("searchbox", { name: "Buscar en las apps para instalar" });
  fireEvent.change(search, { target: { value: "shevery" } });
  expect(screen.queryByRole("radio", { name: "CallVault" })).not.toBeInTheDocument();
  expect(screen.getByText(/Es una versión modificada/)).toBeInTheDocument();
  const install = screen.getByRole("button", { name: "Instalar 3 apps" });
  expect(install).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: /Entiendo y acepto/ }));
  expect(install).toBeEnabled();

  // Al quitar el filtro la casilla vuelve a su sitio, sin duplicarse y ya aceptada.
  fireEvent.change(search, { target: { value: "" } });
  expect(screen.getByRole("checkbox", { name: /Entiendo y acepto/ })).toBeChecked();
});

test("una app pendiente dice si se instalará, no que ya está instalada", async () => {
  setup("intermedio");
  await screen.findByText("Canta");
  expect(screen.queryByText("Ya está instalada")).not.toBeInTheDocument();
  expect(within(rowOf("Canta")).getByText("Se instalará")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  expect(within(rowOf("Canta")).getByText("No se instalará")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Instalar 1 app" })).toBeInTheDocument();
});

test("una app ya instalada solo lleva su etiqueta", async () => {
  setup("intermedio");
  await screen.findByText("InstallerX Revived");
  const row = within(rowOf("InstallerX Revived"));
  expect(row.getByText("Ya instalada")).toBeInTheDocument();
  expect(row.queryByRole("switch")).not.toBeInTheDocument();
  expect(row.queryByRole("button")).not.toBeInTheDocument();
});

test("si la instalación falla la fila dice Sin instalar", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["canta", { kind: "not_confirmed_on_phone", message: "Canta: sin confirmar en el móvil." }]]),
  );
  setup("intermedio");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  expect(await within(rowOf("Canta")).findByText("Sin instalar (se reintentará)")).toBeInTheDocument();
  expect(within(rowOf("Canta")).queryByText("Se instalará")).not.toBeInTheDocument();
});

test("una app que falló y ya no se quiere instalar dice solo Sin instalar, y al reintentar se limpia el fallo", async () => {
  vi.mocked(api.installApps).mockResolvedValueOnce(
    outcome([["canta", { kind: "failed", message: "Canta: ha fallado." }]]),
  );
  setup("intermedio");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  await screen.findByText("Canta: ha fallado.");
  await waitFor(() => expect(screen.getByRole("switch", { name: "Instalar Canta" })).toBeEnabled());
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  expect(within(rowOf("Canta")).getByText("Sin instalar")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  vi.mocked(api.installApps).mockReturnValue(new Promise(() => {}));
  fireEvent.click(screen.getByRole("button", { name: "Instalar 2 apps" }));
  await waitFor(() => expect(screen.queryByText("Canta: ha fallado.")).not.toBeInTheDocument());
  expect(within(rowOf("Canta")).getByText("Se instalará")).toBeInTheDocument();
});

test("tras una alerta roja, la app instalada no dice que se instalará y la otra tampoco", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["shevery", { kind: "installed", message: "Shevery instalada." }]], {
      stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
      batch: 1,
    }),
  );
  setup("intermedio");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  await screen.findByText("Shevery instalada.");
  expect(within(rowOf("Shevery")).getByText("Ya instalada")).toBeInTheDocument();
  expect(within(rowOf("Shevery")).queryByRole("switch")).not.toBeInTheDocument();
  expect(within(rowOf("Canta")).getByText("Sin instalar")).toBeInTheDocument();
  expect(screen.queryByText("Se instalará")).not.toBeInTheDocument();
});

test("una app marcada a mano no tiene deslizador y una desactivada dice su estado y lo que va a pasar", async () => {
  setup("intermedio", {
    rows: rows.map((r) =>
      r.id === "shevery" ? { ...r, marked: true } : r.id === "canta" ? { ...r, status: "disabled", preselected: false } : r,
    ),
  });
  await screen.findByText("Marcada por ti como instalada");
  expect(screen.queryByRole("switch", { name: "Instalar Shevery" })).not.toBeInTheDocument();
  const canta = within(rowOf("Canta"));
  expect(canta.getByText("Instalada pero desactivada")).toBeInTheDocument();
  expect(canta.getByText("No se instalará")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  expect(canta.getByText("Se instalará")).toBeInTheDocument();
});

test("instalar un APK arrastrado recarga los teclados y se ignora si hay otra escritura en marcha", async () => {
  let dropCb: ((paths: string[]) => void) | undefined;
  vi.mocked(api.onFileDrop).mockImplementation(async (cb) => {
    dropCb = cb;
    return vi.fn<() => void>();
  });
  vi.mocked(api.installDropped).mockResolvedValue({
    package: "com.google.android.inputmethod.latin",
    result: { kind: "installed", message: "Gboard instalado." },
    stopped: null,
    last_postcheck: { problems: [] },
    batch: 1,
  });
  setup("novato");
  await screen.findByText("Shevery");
  await waitFor(() => expect(dropCb).toBeDefined());

  // Si otra escritura está activa, soltar un APK se ignora sin apagar `writing`.
  useStore.getState().setWriting(true);
  await act(async () => {
    await dropCb!(["C:\\tmp\\gboard.apk"]);
  });
  expect(api.installDropped).not.toHaveBeenCalled();
  expect(useStore.getState().writing).toBe(true);

  // Cuando termina la otra escritura, el drop sí instala y recarga la lista de teclados.
  useStore.getState().setWriting(false);
  vi.mocked(api.keyboardChoices).mockClear();
  await act(async () => {
    await dropCb!(["C:\\tmp\\gboard.apk"]);
  });
  expect(api.installDropped).toHaveBeenCalledWith("C:\\tmp\\gboard.apk");
  await waitFor(() => expect(api.keyboardChoices).toHaveBeenCalled());
  expect(useStore.getState().writing).toBe(false);
});

test("detectar una app de Google instalada desde Play Store recarga los teclados", async () => {
  vi.useFakeTimers();
  vi.mocked(api.openPlayStore).mockResolvedValue();
  vi.mocked(api.packageInstalled).mockResolvedValue(true);
  setup("novato");
  await act(async () => {
    await Promise.resolve();
  });
  vi.mocked(api.keyboardChoices).mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Abrir en Play Store" }));
  await act(async () => {
    await Promise.resolve();
  });
  await act(async () => {
    await vi.advanceTimersByTimeAsync(3000);
  });
  expect(api.keyboardChoices).toHaveBeenCalled();
});

test("si setKeyboard devuelve parada no recarga teclados ni puerta y libera writing", async () => {
  vi.mocked(api.keyboardChoices).mockResolvedValue([
    { id: "com.google.android.inputmethod.latin/.LatinIME", label: "Gboard", official: true, is_default: false },
  ]);
  vi.mocked(api.setKeyboard).mockResolvedValue({
    results: [],
    batches: [2],
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    last_postcheck: { problems: [{ kind: "system_ui_down" }] },
  });
  setup("novato");
  const btn = await screen.findByRole("button", { name: "Poner Gboard" });
  vi.mocked(api.keyboardChoices).mockClear();
  vi.mocked(api.stepGate).mockClear();

  fireEvent.click(btn);
  await waitFor(() => expect(useStore.getState().lastStop?.lastBatch).toBe(2));
  expect(useStore.getState().writing).toBe(false);
  expect(api.keyboardChoices).not.toHaveBeenCalled();
  expect(api.stepGate).not.toHaveBeenCalled();
});

test("solo un botón principal a la vez con GMS apagado y al abrir Continuar igualmente", async () => {
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Falta activar Google."] });
  setup("novato", {
    gms_enabled: false,
    rows: [row("shizuku", "Shizuku", { status: "installed", preselected: false })],
  });
  const gmsBtn = await screen.findByRole("button", { name: "Ya lo he activado" });
  expect(gmsBtn).toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Descargar e instalar" })).not.toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar" })).not.toHaveClass("primary");

  fireEvent.click(screen.getByRole("button", { name: "Continuar igualmente" }));
  expect(screen.getByRole("button", { name: "Sí, continuar igualmente" })).toHaveClass("primary");
  expect(gmsBtn).not.toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar" })).not.toHaveClass("primary");
});
