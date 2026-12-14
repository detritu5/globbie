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
    preselected: true, locked: true, warning: null, ...over,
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

let emit: ((p: api.AppInstallProgress) => void) | undefined;
const unlisten = vi.fn<() => void>();

function setup(level: Level = "novato", plan: Partial<api.InstallPlan> = {}) {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "10AD5Z2", model: "V2507A", market_name: null, rom_version: null, android_release: "16",
    soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0, untouchable_present: 0,
    profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
    writes_allowed: true, installer_step: true,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  vi.mocked(api.installPlan).mockResolvedValue({ rows, gms_enabled: true, ...plan });
  return render(<InstallApps />);
}

beforeEach(() => {
  vi.clearAllMocks();
  emit = undefined;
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
  const shevery = await screen.findByRole("checkbox", { name: "Shevery" });
  expect(shevery).toBeChecked();
  expect(shevery).toBeDisabled();
  expect(screen.getByRole("checkbox", { name: "Canta" })).toBeDisabled();
  expect(screen.getByText("Ya instalada")).toBeInTheDocument();
  expect(screen.getByText(/puede pedirte que confirmes cada instalación/)).toBeInTheDocument();
  // Novato no ve las apps opcionales.
  expect(screen.queryByText("Apps opcionales")).not.toBeInTheDocument();
  vi.mocked(api.installApps).mockResolvedValue([
    ["shevery", { kind: "installed", message: "Shevery instalada." }],
    ["canta", { kind: "not_confirmed_on_phone", message: "Canta: sin confirmar en el móvil." }],
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Descargar e instalar" }));
  await waitFor(() => expect(api.installApps).toHaveBeenCalledWith(["shevery", "canta"]));
  expect(await screen.findByText("Shevery instalada.")).toBeInTheDocument();
  expect(screen.getByText("Canta: sin confirmar en el móvil.")).toBeInTheDocument();
});

test("el progreso de la descarga solo cuenta con la forma del paso 4 y se suelta al salir", async () => {
  let release!: (v: [string, api.AppInstallResult][]) => void;
  vi.mocked(api.installApps).mockReturnValue(new Promise((r) => (release = r)));
  const { unmount } = setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Descargar e instalar" }));
  await waitFor(() => expect(emit).toBeDefined());
  // La forma del paso 1 ({downloaded,total}) se ignora.
  act(() => emit!({ downloaded: 5, total: 10 } as unknown as api.AppInstallProgress));
  act(() => emit!({ id: "shevery", phase: "download", done: 1, total: 2, bytes: [50, 100] }));
  expect(await screen.findByText("Descargando: 50 %")).toBeInTheDocument();
  act(() => release([]));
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
  expect(screen.queryByText("Instalada")).not.toBeInTheDocument();
  vi.mocked(api.packageInstalled).mockResolvedValue(true);
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(screen.getByText("Instalada")).toBeInTheDocument();
  // Ya no sigue preguntando.
  await act(async () => { vi.advanceTimersByTime(30000); });
  expect(api.packageInstalled).toHaveBeenCalledTimes(2);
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
  vi.mocked(api.installApps).mockResolvedValue([]);
  setup("avanzado");
  const card = (await screen.findByText("Apps opcionales")).closest("section")!;
  expect(within(card).getByRole("radio", { name: "Ninguna" })).toBeChecked();
  fireEvent.click(within(card).getByRole("radio", { name: "CallVault" }));
  expect(screen.getByText(/Es una versión modificada/)).toBeInTheDocument();
  const install = screen.getByRole("button", { name: "Descargar e instalar" });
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

test("Continuar marca el paso hecho y pasa al paso 5", async () => {
  vi.mocked(api.markStep).mockResolvedValue({
    steps: { install_apps: "done" }, guides_done: [], keyboard_chosen: false, updated: "",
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
  vi.mocked(api.installDropped).mockResolvedValue([
    "com.google.android.apps.maps", { kind: "installed", message: "Maps instalada." },
  ]);
  setup("novato");
  await screen.findByText(/Suelta aquí/);
  await waitFor(() => expect(drop).toBeDefined());
  await act(async () => drop!(["C:\\Descargas\\maps.apkm"]));
  expect(api.installDropped).toHaveBeenCalledWith("C:\\Descargas\\maps.apkm");
  expect(await screen.findByText("Maps instalada.")).toBeInTheDocument();
});
