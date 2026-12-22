import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import PhoneSettings from "./PhoneSettings";
import * as api from "../api";
import type { GuideDto } from "../guides/types";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const guides: api.GuideRef[] = [
  { id: "launcher", title: "Launcher" },
  { id: "reglas-notificaciones", title: "Reglas de notificaciones" },
];

const guideDto = (id: string): GuideDto => ({
  id,
  title: id,
  slides: [
    {
      illustration: "a.svg",
      title: `Diapositiva de ${id}`,
      body: ["Texto"],
      highlight: null,
      only_novato: false,
      open: { action: "android.settings.SETTINGS", package: null },
      check: null,
      wait_minutes: null,
      svg: "<svg xmlns='http://www.w3.org/2000/svg'/>",
    },
  ],
});

const progress = (done: string[]): api.DeviceProgress => ({ steps: {}, guides_done: done, keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "" });

let confirmed: string[] = [];
let allGuides: api.GuideRef[] = guides;

function setup(level: api.Level = "novato") {
  useStore.setState({ ...initialState(), level });
  const summary: api.SnapshotSummary = {
    serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
    soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0, untouchable_present: 0,
    profile_match: { kind: "supported", profile_id: "vivo-originos7", tested: false },
    writes_allowed: true, installer_step: true,
  };
  useStore.getState().setDevice(summary);
  useStore.getState().continueAfterBackup(summary);
  useStore.setState({ step: "phone_settings" });
  return render(<PhoneSettings />);
}

beforeEach(() => {
  vi.clearAllMocks();
  confirmed = [];
  allGuides = guides;
  vi.mocked(api.phoneSettingsGuides).mockImplementation(async () => allGuides);
  vi.mocked(api.getProgress).mockImplementation(async () => progress(confirmed));
  vi.mocked(api.getGuide).mockImplementation(async (_p, id) => guideDto(id));
  vi.mocked(api.confirmGuide).mockImplementation(async (id) => {
    if (!confirmed.includes(id)) confirmed.push(id);
    return progress(confirmed);
  });
  vi.mocked(api.stepGate).mockImplementation(async () => {
    const missing = allGuides.filter((g) => !confirmed.includes(g.id));
    return { open: missing.length === 0, reasons: missing.map((g) => `Falta confirmar la guía «${g.title}».`) };
  });
  vi.mocked(api.manualRules).mockResolvedValue([{ package: "com.whatsapp", name: "WhatsApp" }]);
  vi.mocked(api.notificationsPlan).mockResolvedValue({
    rows: [
      { package: "com.whatsapp", name: "WhatsApp", preselected: true, done: true },
      { package: "org.telegram.messenger", name: "Telegram", preselected: true, done: true },
      { package: "com.otra", name: "Otra", preselected: false, done: false },
    ],
    extra_allowed: false,
    user_apps: [],
    system_apps: [],
    refused_ops: [],
  });
  vi.mocked(api.markStep).mockResolvedValue(progress(confirmed));
  vi.mocked(api.openSlide).mockResolvedValue(undefined);
});

const row = (title: string) => screen.getByText(title).closest("li")!;

test("phone_settings_requires_all_guides", async () => {
  setup();
  expect(await screen.findByText("Launcher")).toBeInTheDocument();
  const go = screen.getByRole("button", { name: "Continuar al informe" });
  expect(go).toBeDisabled();
  expect(await screen.findByText("Falta confirmar la guía «Launcher».")).toBeInTheDocument();
  expect(within(row("Launcher")).getByText("Pendiente")).toBeInTheDocument();

  // Una guía normal: se abre en el visor y termina con «Hecho».
  fireEvent.click(within(row("Launcher")).getByRole("button", { name: "Abrir la guía" }));
  expect(await screen.findByRole("heading", { name: "Diapositiva de launcher" })).toBeInTheDocument();
  expect(api.getGuide).toHaveBeenCalledWith("vivo-originos7", "launcher");
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await waitFor(() => expect(api.confirmGuide).toHaveBeenCalledWith("launcher"));
  expect(await screen.findByText("Hecha")).toBeInTheDocument();
  // Falta la guía de las reglas: la puerta sigue cerrada.
  expect(screen.getByRole("button", { name: "Continuar al informe" })).toBeDisabled();

  fireEvent.click(within(row("Reglas de notificaciones")).getByRole("button", { name: "Abrir la guía" }));
  await screen.findByRole("heading", { name: "App 1 de 2: WhatsApp" });
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await screen.findByRole("heading", { name: "App 2 de 2: Telegram" });
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Continuar al informe" })).toBeEnabled());
});

test("rules_guide_repeats_per_app", async () => {
  confirmed = ["launcher"];
  setup();
  await screen.findByText("Reglas de notificaciones");
  // WhatsApp (diario) + Telegram (ya estaba en Doze), sin duplicados y sin la app no hecha.
  expect(await screen.findByText("Se repite para cada una de las 2 apps.")).toBeInTheDocument();
  fireEvent.click(within(row("Reglas de notificaciones")).getByRole("button", { name: "Abrir la guía" }));
  expect(await screen.findByRole("heading", { name: "App 1 de 2: WhatsApp" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Abrir en el móvil" }));
  expect(api.openSlide).toHaveBeenLastCalledWith("reglas-notificaciones", 0, "com.whatsapp");
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  expect(await screen.findByRole("heading", { name: "App 2 de 2: Telegram" })).toBeInTheDocument();
  expect(api.confirmGuide).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Abrir en el móvil" }));
  expect(api.openSlide).toHaveBeenLastCalledWith("reglas-notificaciones", 0, "org.telegram.messenger");
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await waitFor(() => expect(api.confirmGuide).toHaveBeenCalledTimes(1));
  expect(api.confirmGuide).toHaveBeenCalledWith("reglas-notificaciones");

  // Puerta abierta: se continúa al informe.
  const go = await screen.findByRole("button", { name: "Continuar al informe" });
  await waitFor(() => expect(go).toBeEnabled());
  fireEvent.click(go);
  await waitFor(() => expect(useStore.getState().step).toBe("report"));
  expect(api.markStep).toHaveBeenCalledWith("phone_settings", "done");
  expect(useStore.getState().stepStatus.phone_settings).toBe("done");
});

test("sin apps con reglas manuales la guía se confirma directamente", async () => {
  vi.mocked(api.manualRules).mockResolvedValue([]);
  vi.mocked(api.notificationsPlan).mockResolvedValue({ rows: [], extra_allowed: false, user_apps: [], system_apps: [], refused_ops: [] });
  confirmed = ["launcher"];
  setup();
  expect(await screen.findByText(/Ninguna app necesita reglas manuales/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Dar la guía por hecha" }));
  await waitFor(() => expect(api.confirmGuide).toHaveBeenCalledWith("reglas-notificaciones"));
  expect(api.getGuide).not.toHaveBeenCalled();
});

test("si manual_rules falla avisa, deja reintentar y no bloquea para siempre", async () => {
  confirmed = ["launcher"];
  vi.mocked(api.manualRules).mockRejectedValue("sin móvil");
  setup();
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent("No se ha podido cargar la lista completa de apps");
  expect(within(row("Reglas de notificaciones")).getByRole("button", { name: "Abrir la guía" })).toBeDisabled();

  // El reintento falla otra vez: se puede seguir con la lista parcial (la del paso 7).
  fireEvent.click(within(alert).getByRole("button", { name: "Reintentar" }));
  expect(await screen.findByText("Ha vuelto a fallar: sin móvil")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Seguir con la lista parcial" }));
  const open = within(row("Reglas de notificaciones")).getByRole("button", { name: "Abrir la guía" });
  expect(open).toBeEnabled();
  fireEvent.click(open);
  expect(await screen.findByRole("heading", { name: "App 1 de 2: WhatsApp" })).toBeInTheDocument();
});

test("un reintento que sale bien quita el aviso", async () => {
  confirmed = ["launcher"];
  vi.mocked(api.manualRules).mockRejectedValueOnce("sin móvil");
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
  await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  expect(within(row("Reglas de notificaciones")).getByRole("button", { name: "Abrir la guía" })).toBeEnabled();
});

test("si no se puede confirmar una guía se ve el error y se puede repetir", async () => {
  vi.mocked(api.confirmGuide).mockRejectedValueOnce("disco lleno");
  setup();
  fireEvent.click(await within(await screen.findByText("Launcher").then((e) => e.closest("li")!)).findByRole("button", { name: "Abrir la guía" }));
  fireEvent.click(await screen.findByRole("button", { name: "Hecho" }));
  expect(await screen.findByText("No se ha podido guardar que has terminado la guía: disco lleno")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  await waitFor(() => expect(api.confirmGuide).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(screen.queryByText(/disco lleno/)).not.toBeInTheDocument());
});

test("sin guías en el perfil el paso se omite", async () => {
  allGuides = [];
  setup();
  expect(await screen.findByText(/no necesita ajustes a mano/)).toBeInTheDocument();
  const go = screen.getByRole("button", { name: "Continuar al informe" });
  await waitFor(() => expect(go).toBeEnabled());
  fireEvent.click(go);
  await waitFor(() => expect(api.markStep).toHaveBeenCalledWith("phone_settings", "skipped"));
  expect(useStore.getState().stepStatus.phone_settings).toBe("skipped");
});

test("si falla dar el paso por hecho se ve el error", async () => {
  allGuides = [];
  vi.mocked(api.markStep).mockRejectedValue("paso no listo");
  setup();
  const go = await screen.findByRole("button", { name: "Continuar al informe" });
  await waitFor(() => expect(go).toBeEnabled());
  fireEvent.click(go);
  expect(await screen.findByText("No se ha podido dar el paso por hecho: paso no listo")).toBeInTheDocument();
  expect(useStore.getState().step).toBe("phone_settings");
});

test("perder el móvil al cargar enseña el panel de reconexión", async () => {
  vi.mocked(api.phoneSettingsGuides).mockRejectedValue("Se perdió la conexión con el móvil");
  setup();
  expect(await screen.findByText(/Se ha perdido la conexión con el móvil/)).toBeInTheDocument();
});

test("un fallo al cargar deja reintentar", async () => {
  vi.mocked(api.phoneSettingsGuides).mockRejectedValueOnce("raro");
  setup();
  expect(await screen.findByText("No se han podido cargar las guías.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  expect(await screen.findByText("Launcher")).toBeInTheDocument();
});
