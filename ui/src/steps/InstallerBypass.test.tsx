import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import InstallerBypass from "./InstallerBypass";
import * as api from "../api";
import { useStore, initialState } from "../state/store";
import type { Level } from "../api";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const INSTALLERX = "com.rosan.installer.x.revived";
const PKG_INSTALLER = "com.android.packageinstaller";
const proposed: api.ItemStatus = { kind: "proposed", detail: { selected: true } };

function flag(key: string, purpose: string): api.BypassItem {
  return {
    kind: "flag",
    detail: { namespace: "global", key, target_value: "0", default_rollback_value: "1", purpose },
  };
}

const items = (status: api.ItemStatus = proposed): [api.BypassItem, api.ItemStatus][] => [
  [flag("package_verifier_enable", "Desactiva el escaneo de paquetes."), status],
  [flag("verifier_verify_adb_installs", "Evita la verificación en la nube."), status],
  [{ kind: "freeze", detail: { package: "com.vivo.appfilter", name: "el filtro de instalación de Vivo" } }, status],
  [{ kind: "shield", detail: { package: INSTALLERX } }, status],
  [{ kind: "shield", detail: { package: INSTALLERX } }, status],
  [{ kind: "shield", detail: { package: INSTALLERX } }, status],
];

const plan = (status?: api.ItemStatus): api.BypassPlan => ({ items: items(status), needed: true });

const setting = (key: string): api.Tweak => ({
  kind: "setting",
  detail: { namespace: "global", key, value: "0" },
});
const doze: api.Tweak = { kind: "doze_allow", detail: { package: INSTALLERX } };
const op = (o: api.AppOp): api.Tweak => ({ kind: "app_op", detail: { package: INSTALLERX, op: o, mode: "allow" } });

const applied = (tw: api.Tweak): [api.Tweak, api.TweakResult] => [tw, { kind: "applied" }];

const okOutcome = (): api.BypassOutcome => ({
  tweaks: {
    // Sin orden de la petición a propósito.
    results: [
      applied(op("RUN_ANY_IN_BACKGROUND")),
      applied(setting("verifier_verify_adb_installs")),
      applied(doze),
      [setting("package_verifier_enable"), { kind: "failed", detail: "exit 1" }],
      applied(op("RUN_IN_BACKGROUND")),
    ],
    batches: [1],
    stopped: null,
    last_postcheck: { problems: [] },
  },
  freeze: {
    results: [["com.vivo.appfilter", { kind: "disabled" }]],
    batches: [2],
    stopped: null,
    last_postcheck: { problems: [] },
    layer3: null,
  },
});

let emitProgress: ((p: api.DebloatProgress) => void) | undefined;
const unlisten = vi.fn<() => void>();

function setup(level: Level = "novato") {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
    soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0, untouchable_present: 0,
    profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
    writes_allowed: true, installer_step: true,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  useStore.getState().completeInstallApps();
  return render(<InstallerBypass />);
}

beforeEach(() => {
  vi.clearAllMocks();
  emitProgress = undefined;
  vi.mocked(api.bypassPlan).mockResolvedValue(plan());
  vi.mocked(api.stepGate).mockResolvedValue({ open: true, reasons: [] });
  vi.mocked(api.markStep).mockResolvedValue({ steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.installerBypassGuides).mockResolvedValue([]);
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.onTweakProgress).mockImplementation(async (cb) => {
    emitProgress = cb;
    return unlisten;
  });
});

test("bypass_shows_rows_and_commands_by_level", async () => {
  const { unmount } = setup("novato");
  expect(await screen.findByText("Congelar el filtro de instalación de Vivo")).toBeInTheDocument();
  expect(screen.getByText("Qué hace: Desactiva el escaneo de paquetes.")).toBeInTheDocument();
  // Novato no ve órdenes ni deshacer.
  expect(screen.queryByText("adb shell settings put global package_verifier_enable 0")).not.toBeInTheDocument();
  expect(screen.queryByText(/Para deshacer:/)).not.toBeInTheDocument();
  unmount();

  setup("intermedio");
  expect(await screen.findByText("adb shell settings put global package_verifier_enable 0")).toBeInTheDocument();
  expect(screen.getByText("adb shell settings put global package_verifier_enable 1")).toBeInTheDocument();
  expect(screen.getByText("adb shell pm disable-user --user 0 com.vivo.appfilter")).toBeInTheDocument();
  expect(screen.getByText("adb shell pm enable --user 0 com.vivo.appfilter")).toBeInTheDocument();
  expect(screen.getByText(`adb shell dumpsys deviceidle whitelist +${INSTALLERX}`)).toBeInTheDocument();
  expect(screen.getByText(`adb shell cmd appops set ${INSTALLERX} RUN_ANY_IN_BACKGROUND allow`)).toBeInTheDocument();
});

test("las tres filas de InstallerX se distinguen por su etiqueta", async () => {
  setup("novato");
  await screen.findByText("Congelar el filtro de instalación de Vivo");
  const titles = [
    "Blindar InstallerX: fuera del ahorro de batería",
    "Blindar InstallerX: permiso para trabajar en segundo plano",
    "Blindar InstallerX: permiso para trabajar en segundo plano sin límite",
  ];
  for (const title of titles) expect(screen.getAllByText(title)).toHaveLength(1);
});

test("bypass_without_installerx_points_to_step4", async () => {
  vi.mocked(api.bypassPlan).mockResolvedValue({
    needed: true,
    items: items().map(([it, st]) => [it, it.kind === "shield" ? { kind: "not_present" } : st]),
  });
  setup("novato");
  expect(await screen.findByText("Falta InstallerX Revived")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Aplicar los cambios" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver al paso 4" }));
  const s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("active");
});

test("aplicar muestra el resultado de cada fila por ajuste, no por posición, y sigue a la limpieza", async () => {
  vi.mocked(api.applyBypass).mockResolvedValue(okOutcome());
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Aplicar los cambios" }));
  await waitFor(() => expect(api.applyBypass).toHaveBeenCalledTimes(1));
  const list = await screen.findByRole("list", { name: "Resultado" });
  const row = (title: string) => within(list).getByText(title).closest("li")!;
  expect(within(row("Ajuste 1 del verificador de instalaciones")).getByText("Ha fallado")).toBeInTheDocument();
  expect(within(row("Ajuste 2 del verificador de instalaciones")).getByText("Hecho")).toBeInTheDocument();
  expect(within(row("Congelar el filtro de instalación de Vivo")).getByText("Hecho")).toBeInTheDocument();
  expect(within(row("Blindar InstallerX: fuera del ahorro de batería")).getByText("Hecho")).toBeInTheDocument();
  expect(within(row("Blindar InstallerX: permiso para trabajar en segundo plano sin límite")).getByText("Hecho")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Continuar con la limpieza" }));
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("installer_bypass", "done"));
  await waitFor(() => expect(useStore.getState().step).toBe("debloat"));
  expect(useStore.getState().stepStatus.installer_bypass).toBe("done");
});

test("bypass_red_alert_shows_panel", async () => {
  const stop: api.StopReason = {
    kind: "red_alert",
    detail: { problems: [{ kind: "system_ui_down" }] },
  };
  vi.mocked(api.applyBypass).mockResolvedValue({
    tweaks: { results: [applied(doze)], batches: [1], stopped: stop, last_postcheck: { problems: [{ kind: "system_ui_down" }] } },
    freeze: null,
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Aplicar los cambios" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByText("No reinicies el móvil.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Restaurar el último lote" })).toBeInTheDocument();
  expect(useStore.getState().lastStop?.stop.kind).toBe("red_alert");
  expect(useStore.getState().lastStop?.lastBatch).toBe(1);
  // Con la alerta sin resolver no se puede continuar.
  expect(screen.getByRole("button", { name: "Continuar con la limpieza" })).toBeDisabled();
});

test("si se pierde el móvil a mitad muestra el panel de volver a conectar", async () => {
  vi.mocked(api.applyBypass).mockResolvedValue({
    tweaks: { results: [], batches: [1], stopped: { kind: "device_lost" }, last_postcheck: null },
    freeze: null,
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Aplicar los cambios" }));
  expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().step).toBe("connect");
});

test("escucha tweak-progress mientras está montada y se da de baja al salir", async () => {
  let finish!: (o: api.BypassOutcome) => void;
  vi.mocked(api.applyBypass).mockReturnValue(new Promise((r) => (finish = r)));
  const { unmount } = setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Aplicar los cambios" }));
  await waitFor(() => expect(emitProgress).toBeDefined());
  emitProgress!({ batch: 1, batches: 2, done: 1, total: 4, package: "Ajuste global/x = 0" });
  expect(await screen.findByText("Lote 1 de 2 · Ajuste global/x = 0")).toBeInTheDocument();
  unmount();
  expect(unlisten).toHaveBeenCalled();
  finish(okOutcome());
});

test("con la puerta cerrada no se puede continuar y dice por qué", async () => {
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Falta InstallerX Revived."] });
  setup("novato");
  expect(await screen.findByText("Falta InstallerX Revived.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar con la limpieza" })).toBeDisabled();
});

const refusedStatus: api.ItemStatus = { kind: "blocked", detail: "refused_by_rom" };

test("lo que OriginOS 7 no deja va aparte, sin intentarlo, y explica qué no se toca nunca", async () => {
  vi.mocked(api.bypassPlan).mockResolvedValue({
    needed: true,
    items: [
      [flag("package_verifier_enable", "Desactiva el escaneo de paquetes."), refusedStatus],
      [{ kind: "freeze", detail: { package: "com.vivo.appfilter", name: "el filtro de instalación de Vivo" } }, refusedStatus],
      [{ kind: "firewall" }, proposed],
      [{ kind: "network_block", detail: { package: PKG_INSTALLER, name: "el instalador de paquetes del sistema" } }, proposed],
      [{ kind: "shield", detail: { package: INSTALLERX } }, proposed],
      [{ kind: "shield", detail: { package: INSTALLERX } }, proposed],
      [{ kind: "shield", detail: { package: INSTALLERX } }, proposed],
    ],
  });
  setup("intermedio");
  const refused = await screen.findByRole("list", { name: "Lo que tu móvil no deja cambiar" });
  expect(within(refused).getByText("Congelar el filtro de instalación de Vivo")).toBeInTheDocument();
  expect(within(refused).getByText("Ajuste 1 del verificador de instalaciones")).toBeInTheDocument();
  expect(within(refused).getAllByText("No se puede sin root")).toHaveLength(2);
  expect(within(refused).getByText("adb shell pm disable-user --user 0 com.vivo.appfilter")).toBeInTheDocument();
  expect(screen.getByText(/com\.android\.packageinstaller\) e i Manager \(com\.iqoo\.secure\) no se desactivan ni se quitan nunca/)).toBeInTheDocument();
  // La lista de cambios solo lleva lo que sí se hace.
  const changes = screen.getAllByRole("list").find((l) => l !== refused)!;
  expect(within(changes).queryByText("Congelar el filtro de instalación de Vivo")).not.toBeInTheDocument();
  expect(within(changes).getByText("Blindar InstallerX: fuera del ahorro de batería")).toBeInTheDocument();
  // Cortar internet al instalador sí se hace, con su orden y la de deshacer.
  expect(within(changes).getByText("Encender el cortafuegos de Android")).toBeInTheDocument();
  expect(within(changes).getByText("Dejar sin internet a el instalador de paquetes del sistema")).toBeInTheDocument();
  expect(
    within(changes).getByText(`adb shell cmd connectivity set-package-networking-enabled false ${PKG_INSTALLER}`),
  ).toBeInTheDocument();
  expect(
    within(changes).getByText(`adb shell cmd connectivity set-package-networking-enabled true ${PKG_INSTALLER}`, { exact: false }),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Aplicar los cambios" })).toBeEnabled();
});

test("el resultado del corte de internet se casa con su fila", async () => {
  const net: api.Tweak = { kind: "network_block", detail: { package: PKG_INSTALLER } };
  vi.mocked(api.bypassPlan).mockResolvedValue({
    needed: true,
    items: [
      [{ kind: "firewall" }, proposed],
      [{ kind: "network_block", detail: { package: PKG_INSTALLER, name: null } }, proposed],
    ],
  });
  vi.mocked(api.applyBypass).mockResolvedValue({
    tweaks: {
      results: [
        [net, { kind: "applied" }],
        [{ kind: "firewall" }, { kind: "already_done" }],
      ],
      batches: [1],
      stopped: null,
      last_postcheck: { problems: [] },
    },
    freeze: null,
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Aplicar los cambios" }));
  const fw = (await screen.findByText("Encender el cortafuegos de Android")).closest("li")!;
  expect(within(fw).getByText(/ya estaba/i)).toBeInTheDocument();
  const row = screen.getByText(`Dejar sin internet a ${PKG_INSTALLER}`).closest("li")!;
  expect(within(row).getByText(/hecho|aplicado/i)).toBeInTheDocument();
});

const guideDto = (id: string): api.GuideDto => ({
  id,
  title: id,
  slides: [
    {
      illustration: "a.svg",
      title: `Diapositiva de ${id}`,
      body: ["Texto"],
      highlight: null,
      only_novato: false,
      open: null,
      check: null,
      wait_minutes: null,
      svg: "<svg xmlns='http://www.w3.org/2000/svg'/>",
    },
  ],
});

test("las guías del paso se abren, se confirman y vuelven a mirar la puerta", async () => {
  vi.mocked(api.installerBypassGuides).mockResolvedValue([
    { id: "installerx-shevery", title: "Preparar InstallerX y Shevery" },
    { id: "cortar-red-instalador", title: "Cortar internet al instalador con ShizuWall" },
  ]);
  vi.mocked(api.getProgress).mockResolvedValue({ steps: {}, guides_done: ["installerx-shevery"], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.getGuide).mockImplementation(async (_p, id) => guideDto(id));
  vi.mocked(api.confirmGuide).mockResolvedValue({ steps: {}, guides_done: ["installerx-shevery", "cortar-red-instalador"], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Falta confirmar la guía «Cortar internet al instalador con ShizuWall»."] });
  setup("novato");
  const list = await screen.findByRole("list", { name: "Guías para hacer en el móvil" });
  const row = (title: string) => within(list).getByText(title).closest("li")!;
  expect(within(row("Preparar InstallerX y Shevery")).getByText("Hecha")).toBeInTheDocument();
  expect(within(row("Cortar internet al instalador con ShizuWall")).getByText("Pendiente")).toBeInTheDocument();
  expect(screen.getByText("Falta confirmar la guía «Cortar internet al instalador con ShizuWall».")).toBeInTheDocument();

  vi.mocked(api.stepGate).mockResolvedValue({ open: true, reasons: [] });
  fireEvent.click(within(row("Cortar internet al instalador con ShizuWall")).getByRole("button", { name: "Abrir la guía" }));
  expect(await screen.findByRole("heading", { name: "Diapositiva de cortar-red-instalador" })).toBeInTheDocument();
  expect(api.getGuide).toHaveBeenCalledWith("vivo-originos7", "cortar-red-instalador");
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await waitFor(() => expect(api.confirmGuide).toHaveBeenCalledWith("cortar-red-instalador"));
  await waitFor(() => expect(screen.getByRole("button", { name: "Continuar con la limpieza" })).toBeEnabled());
  const after = screen.getByRole("list", { name: "Guías para hacer en el móvil" });
  expect(within(after).getAllByText("Hecha")).toHaveLength(2);
});

test("solo un botón principal a la vez cuando falla el plan o falta InstallerX", async () => {
  vi.mocked(api.bypassPlan).mockRejectedValueOnce("timeout");
  vi.mocked(api.stepGate).mockResolvedValue({ open: true, reasons: [] });
  const { unmount } = setup("novato");
  const retry = await screen.findByRole("button", { name: "Reintentar" });
  expect(retry).toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar con la limpieza" })).not.toHaveClass("primary");
  unmount();

  vi.mocked(api.bypassPlan).mockResolvedValueOnce({
    needed: true,
    items: [[{ kind: "shield", detail: { package: "com.rosan.installer.x.revived" } }, { kind: "not_present" }]],
  });
  setup("novato");
  const back = await screen.findByRole("button", { name: "Volver al paso 4" });
  expect(back).toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar con la limpieza" })).not.toHaveClass("primary");
});
