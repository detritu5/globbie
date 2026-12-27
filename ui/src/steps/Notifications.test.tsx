import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import Notifications from "./Notifications";
import * as api from "../api";
import { useStore, initialState } from "../state/store";
import type { Level } from "../api";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const rows: api.NotifRow[] = [
  { package: "com.whatsapp", name: "WhatsApp", preselected: true, done: false },
  { package: "org.telegram.messenger", name: "Telegram", preselected: true, done: true },
  { package: "com.rosan.installer.x.revived", name: null, preselected: false, done: false },
];

const extra = (pkg: string, name: string | null = null, done = false): api.NotifRow => ({
  package: pkg, name, preselected: false, done,
});
const userApps = [extra("com.ejemplo.app"), extra("org.thoughtcrime.securesms"), extra("com.ejemplo.banco", null, true)];
const systemApps = [extra("com.android.mms"), extra("com.vivo.easyshare", "EasyShare")];

const doze = (pkg: string): api.Tweak => ({ kind: "doze_allow", detail: { package: pkg } });
const op = (pkg: string, o: api.AppOp): api.Tweak => ({ kind: "app_op", detail: { package: pkg, op: o, mode: "allow" } });
const fourFor = (pkg: string): api.Tweak[] => [
  doze(pkg), op(pkg, "RUN_IN_BACKGROUND"), op(pkg, "RUN_ANY_IN_BACKGROUND"), op(pkg, "WAKE_LOCK"),
];
const outcome = (pkgs: string[], over: Partial<api.TweakOutcome> = {}): api.TweakOutcome => ({
  results: pkgs.flatMap(fourFor).map((t) => [t, { kind: "applied" }] as [api.Tweak, api.TweakResult]),
  batches: [1],
  stopped: null,
  last_postcheck: { problems: [] },
  ...over,
});

let emitProgress: ((p: api.DebloatProgress) => void) | undefined;
const unlisten = vi.fn<() => void>();

function setup(level: Level = "novato", withLists = false, refused: api.AppOp[] = []) {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
    soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0, untouchable_present: 0,
    profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
    writes_allowed: true, installer_step: true,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  vi.mocked(api.notificationsPlan).mockResolvedValue({
    rows, refused_ops: refused,
    // Como el núcleo: en Novato no hay lista del sistema.
    user_apps: withLists ? userApps : [], system_apps: withLists && level !== "novato" ? systemApps : [],
  });
  return render(<Notifications />);
}

beforeEach(() => {
  vi.clearAllMocks();
  emitProgress = undefined;
  vi.mocked(api.stepGate).mockResolvedValue({ open: true, reasons: [] });
  vi.mocked(api.manualRules).mockResolvedValue([]);
  vi.mocked(api.markStep).mockResolvedValue({ steps: {}, guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });
  vi.mocked(api.onTweakProgress).mockImplementation(async (cb) => {
    emitProgress = cb;
    return unlisten;
  });
});

test("las apps salen marcadas según el plan y se aplican solo las marcadas", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome(["com.whatsapp", "org.telegram.messenger"]));
  setup("novato");
  expect(await screen.findByRole("checkbox", { name: "Blindar WhatsApp" })).toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Blindar com.rosan.installer.x.revived" })).not.toBeChecked();
  expect(screen.getByText("Ya sin ahorro de batería")).toBeInTheDocument();
  // La etiqueta solo habla de la batería: la fila dice que aún falta revisar los permisos.
  expect(screen.getAllByText(/Falta comprobar sus permisos para avisarte/)).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Blindar 2 apps" }));
  await waitFor(() =>
    expect(api.applyNotifications).toHaveBeenCalledWith(["com.whatsapp", "org.telegram.messenger"]),
  );
});

test("lo que la ROM no guarda no se enseña como orden y se explica cómo ponerlo a mano", async () => {
  setup("avanzado", false, ["USE_FULL_SCREEN_INTENT", "SCHEDULE_EXACT_ALARM", "AUTO_REVOKE_PERMISSIONS_IF_UNUSED"]);
  await screen.findByRole("checkbox", { name: "Blindar WhatsApp" });
  expect(screen.queryByText(/appops set --uid/)).not.toBeInTheDocument();
  expect(screen.getAllByText(/netpolicy add/).length).toBeGreaterThan(0);
  expect(screen.getByText(/no deja que Globbie desactive la pausa/)).toBeInTheDocument();
});

test("novato puede añadir apps suyas, pero no del sistema ni ve las órdenes", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome([]));
  setup("novato", true);
  fireEvent.click(await screen.findByRole("button", { name: /Tus apps \(3\)/ }));
  expect(screen.queryByRole("button", { name: /Apps del sistema/ })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("checkbox", { name: "Añadir com.ejemplo.banco" }));
  expect(screen.queryByText(/adb shell/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Blindar 3 apps" }));
  await waitFor(() =>
    expect(api.applyNotifications).toHaveBeenCalledWith(["com.whatsapp", "org.telegram.messenger", "com.ejemplo.banco"]),
  );
});

test("sin apps que añadir no se enseñan las listas", async () => {
  setup("intermedio");
  await screen.findByRole("checkbox", { name: "Blindar WhatsApp" });
  expect(screen.queryByText("Añadir más apps")).not.toBeInTheDocument();
  expect(screen.queryByRole("searchbox")).not.toBeInTheDocument();
});

test("intermedio elige apps de las listas de usuario y sistema y se envían con las demás", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome([]));
  setup("intermedio", true);
  // Las dos listas empiezan cerradas y dicen cuántas apps tienen.
  const user = await screen.findByRole("button", { name: /Tus apps \(3\)/ });
  const system = screen.getByRole("button", { name: /Apps del sistema \(2\)/ });
  expect(user).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByRole("checkbox", { name: "Añadir com.ejemplo.app" })).not.toBeInTheDocument();

  fireEvent.click(user);
  // Las que tienen nombre conocido van primero.
  const names = within(screen.getByRole("list", { name: "Tus apps" })).getAllByRole("checkbox").map((x) => x.getAttribute("aria-label"));
  expect(names).toEqual(["Añadir Signal", "Añadir com.ejemplo.app", "Añadir com.ejemplo.banco"]);
  fireEvent.click(screen.getByRole("checkbox", { name: "Añadir com.ejemplo.app" }));
  fireEvent.click(system);
  fireEvent.click(screen.getByRole("checkbox", { name: "Añadir Mensajes" }));

  const added = screen.getByRole("list", { name: "Apps que has añadido" });
  expect(within(added).getByText("adb shell dumpsys deviceidle whitelist +com.android.mms")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Blindar 4 apps" }));
  await waitFor(() =>
    expect(api.applyNotifications).toHaveBeenCalledWith([
      "com.whatsapp", "org.telegram.messenger", "com.ejemplo.app", "com.android.mms",
    ]),
  );
});

test("una app añadida se quita con la × o desmarcándola en la lista", async () => {
  setup("intermedio", true);
  fireEvent.click(await screen.findByRole("button", { name: /Tus apps/ }));
  const box = screen.getByRole("checkbox", { name: "Añadir Signal" });
  fireEvent.click(box);
  expect(screen.getByRole("button", { name: "Blindar 3 apps" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Quitar Signal" }));
  expect(box).not.toBeChecked();
  expect(screen.getByRole("button", { name: "Blindar 2 apps" })).toBeInTheDocument();
  fireEvent.click(box);
  fireEvent.click(box);
  expect(screen.queryByRole("list", { name: "Apps que has añadido" })).not.toBeInTheDocument();
});

test("el buscador mira el nombre y el paquete en las dos listas", async () => {
  setup("intermedio", true);
  const search = await screen.findByRole("searchbox");
  fireEvent.change(search, { target: { value: "SIGNÁL" } });
  expect(screen.getByRole("checkbox", { name: "Añadir Signal" })).toBeInTheDocument();
  expect(screen.queryByRole("list", { name: "Apps del sistema" })).not.toBeInTheDocument();
  fireEvent.change(search, { target: { value: "vivo easy" } });
  expect(screen.getByRole("checkbox", { name: "Añadir EasyShare" })).toBeInTheDocument();
  fireEvent.change(search, { target: { value: "nada de esto" } });
  expect(screen.getByText("No hay ninguna app activa que coincida.")).toBeInTheDocument();
  // Al borrar la búsqueda, las listas vuelven a estar cerradas.
  fireEvent.change(search, { target: { value: "" } });
  expect(screen.getByRole("button", { name: /Tus apps/ })).toHaveAttribute("aria-expanded", "false");
});

test("intermedio ve las órdenes de cada app", async () => {
  setup("intermedio");
  await screen.findByRole("checkbox", { name: "Blindar WhatsApp" });
  expect(screen.getByText("adb shell dumpsys deviceidle whitelist +com.whatsapp")).toBeInTheDocument();
  expect(screen.getByText("adb shell cmd appops set com.whatsapp WAKE_LOCK allow")).toBeInTheDocument();
});

test("notifications_lists_manual_rules_after_apply", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome(["com.whatsapp", "org.telegram.messenger"]));
  vi.mocked(api.manualRules).mockResolvedValue([
    { package: "com.whatsapp", name: "WhatsApp" },
    { package: "com.tuya.smart", name: null },
  ]);
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  const title = await screen.findByText("Reglas manuales para el paso «Ajustes en el móvil»");
  const section = title.closest("section")!;
  // WhatsApp (diario) + Telegram (ya estaba en Doze, sin línea en el diario) + paquete sin nombre; sin duplicados.
  const items = within(section).getAllByRole("listitem").map((li) => li.textContent);
  expect(items).toEqual(["WhatsApp", "com.tuya.smart", "Telegram"]);

  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("notifications", "done"));
  await waitFor(() => expect(useStore.getState().step).toBe("phone_settings"));
});

test("con el paso 8 omitido, continuar lleva al informe", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome(["com.whatsapp", "org.telegram.messenger"]));
  setup("novato");
  useStore.getState().setStepStatus("phone_settings", "skipped");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar" }));
  await waitFor(() => expect(useStore.getState().step).toBe("report"));
});

test("el resultado de cada app se busca por ajuste, no por posición", async () => {
  const wa = fourFor("com.whatsapp");
  const tg = fourFor("org.telegram.messenger");
  vi.mocked(api.applyNotifications).mockResolvedValue({
    results: [
      [tg[3], { kind: "applied" }],
      [wa[2], { kind: "failed", detail: "boom" }],
      [wa[0], { kind: "applied" }],
      [tg[0], { kind: "applied" }],
      [wa[3], { kind: "applied" }],
      [tg[1], { kind: "applied" }],
      [wa[1], { kind: "applied" }],
      [tg[2], { kind: "already_done" }],
    ],
    batches: [1, 2], stopped: null, last_postcheck: { problems: [] },
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  const list = await screen.findByRole("list", { name: "Resultado" });
  expect(within(within(list).getByText("WhatsApp").closest("li")!).getByText("Blindada a medias: 3 de 4 ajustes")).toBeInTheDocument();
  expect(within(within(list).getByText("Telegram").closest("li")!).getByText("Blindada")).toBeInTheDocument();
});

test("una alerta roja muestra el panel y bloquea continuar", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(
    outcome(["com.whatsapp"], {
      stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    }),
  );
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();
  expect(useStore.getState().lastStop?.stop.kind).toBe("red_alert");
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("si se pierde el móvil a mitad vuelve a Conectar", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(
    outcome([], { stopped: { kind: "device_lost" } }),
  );
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  fireEvent.click(await screen.findByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().step).toBe("connect");
});

test("escucha tweak-progress mientras está montada y se da de baja al salir", async () => {
  let finish!: (o: api.TweakOutcome) => void;
  vi.mocked(api.applyNotifications).mockReturnValue(new Promise((r) => (finish = r)));
  const { unmount } = setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  await waitFor(() => expect(emitProgress).toBeDefined());
  emitProgress!({ batch: 1, batches: 2, done: 1, total: 8, package: "com.whatsapp: permiso WAKE_LOCK en «allow»" });
  expect(await screen.findByText("Lote 1 de 2 · com.whatsapp: permiso WAKE_LOCK en «allow»")).toBeInTheDocument();
  unmount();
  expect(unlisten).toHaveBeenCalled();
  finish(outcome([]));
});

test("si manual_rules falla avisa, muestra la lista parcial y Reintentar la completa", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome(["com.whatsapp", "org.telegram.messenger"]));
  vi.mocked(api.manualRules)
    .mockRejectedValueOnce("sin diario")
    .mockResolvedValueOnce([{ package: "com.whatsapp", name: "WhatsApp" }]);
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  expect(await screen.findByText(/No se ha podido cargar la lista completa/)).toBeInTheDocument();
  // Lista parcial: solo las que ya estaban en Doze, marcada como parcial.
  const section = screen.getByText("Reglas manuales para el paso «Ajustes en el móvil»").closest("section")!;
  expect(within(section).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Telegram"]);
  expect(within(section).getByText(/lista parcial/i)).toBeInTheDocument();
  // Con la lista parcial no se puede dar el paso por hecho.
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
  fireEvent.click(within(section).getByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(screen.queryByText(/No se ha podido cargar la lista completa/)).not.toBeInTheDocument());
  expect(within(section).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["WhatsApp", "Telegram"]);
  expect(screen.getByRole("button", { name: "Continuar" })).toBeEnabled();
});

test("si apply_notifications falla con apps añadidas sugiere que quizá ya no estén en el móvil", async () => {
  vi.mocked(api.applyNotifications).mockRejectedValue("Hay paquetes que no están en la lista");
  setup("intermedio", true);
  fireEvent.click(await screen.findByRole("button", { name: /Tus apps/ }));
  fireEvent.click(screen.getByRole("checkbox", { name: "Añadir com.ejemplo.app" }));
  fireEvent.click(screen.getByRole("button", { name: "Blindar 3 apps" }));
  expect(await screen.findByText(/No se han podido aplicar los cambios/)).toBeInTheDocument();
  expect(screen.getByText(/alguna app añadida ya no esté en el móvil/)).toBeInTheDocument();
});

test("si Reintentar vuelve a fallar lo dice con el detalle y deja continuar con la lista parcial", async () => {
  vi.mocked(api.applyNotifications).mockResolvedValue(outcome(["com.whatsapp", "org.telegram.messenger"]));
  let fail!: (e: unknown) => void;
  vi.mocked(api.manualRules)
    .mockRejectedValueOnce("sin diario")
    .mockReturnValueOnce(new Promise((_, rej) => (fail = rej)));
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  const section = (await screen.findByText("Reglas manuales para el paso «Ajustes en el móvil»")).closest("section")!;
  // Antes de reintentar no hay salida.
  expect(within(section).queryByRole("button", { name: "Continuar con la lista parcial" })).not.toBeInTheDocument();
  fireEvent.click(within(section).getByRole("button", { name: "Reintentar" }));
  // Mientras comprueba, el botón está desactivado y lo dice.
  expect(within(section).getByRole("button", { name: "Comprobando…" })).toBeDisabled();
  fail("disco lleno");
  expect(await within(section).findByText(/Ha vuelto a fallar: disco lleno/)).toBeInTheDocument();
  expect(within(section).getByText(/pueden faltar apps/)).toBeInTheDocument();
  expect(within(section).getByRole("button", { name: "Reintentar" })).toBeEnabled();
  fireEvent.click(within(section).getByRole("button", { name: "Continuar con la lista parcial" }));
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("notifications", "done"));
  await waitFor(() => expect(useStore.getState().step).toBe("phone_settings"));
});

test("si el móvil no admite un ajuste extra, la app sigue blindada y se dice cuál falta", async () => {
  const base = outcome(["com.whatsapp"]);
  vi.mocked(api.applyNotifications).mockResolvedValue({
    ...base,
    results: [
      ...base.results,
      [{ kind: "notification_permission", detail: { package: "com.whatsapp" } }, { kind: "applied" }],
      [op("com.whatsapp", "SCHEDULE_EXACT_ALARM"), { kind: "failed", detail: "x" }],
      [{ kind: "background_data", detail: { package: "com.whatsapp", uid: 10500 } }, { kind: "failed", detail: "x" }],
    ],
  });
  setup("novato");
  fireEvent.click(await screen.findByRole("button", { name: "Blindar 2 apps" }));
  const list = await screen.findByRole("list", { name: "Resultado" });
  expect(within(list).getByText(/Blindada/)).toHaveTextContent(
    "Blindada · tu móvil no ha admitido: alarmas exactas, datos en segundo plano",
  );
});

test("solo un botón principal a la vez con 0 apps marcadas o al fallar el plan", async () => {
  vi.mocked(api.notificationsPlan).mockResolvedValueOnce({
    rows: [{ package: "com.whatsapp", name: "WhatsApp", preselected: false, done: false }],
    user_apps: [],
    system_apps: [],
    refused_ops: [],
  });
  vi.mocked(api.stepGate).mockResolvedValue({ open: false, reasons: ["Falta blindar."] });
  const { unmount } = setup("novato");
  const applyBtn = await screen.findByRole("button", { name: "Blindar 0 apps" });
  expect(applyBtn).not.toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar" })).not.toHaveClass("primary");
  unmount();

  vi.mocked(api.notificationsPlan).mockRejectedValueOnce("timeout");
  vi.mocked(api.stepGate).mockResolvedValue({ open: true, reasons: [] });
  setup("novato");
  const retry = await screen.findByRole("button", { name: "Reintentar" });
  expect(retry).toHaveClass("primary");
  expect(screen.getByRole("button", { name: "Continuar" })).not.toHaveClass("primary");
});
