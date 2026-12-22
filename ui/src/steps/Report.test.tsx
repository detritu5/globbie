import { render, screen, fireEvent, waitFor, act } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import Report from "./Report";
import * as api from "../api";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const base: api.FinalReport = {
  verdict: { kind: "PASS_READY_TO_REBOOT" },
  model: "SM-A576B",
  uninstalled: 12,
  uninstalled_on_phone: 0,
  disabled: 1,
  protected: ["com.samsung.android.app.tips", "com.samsung.android.app.spage"],
  failed: [],
  pending: [],
  restore_failed: [],
  tweaks_failed: [],
  tweaks_pending: [],
  steps: {},
  restored: 2,
  postcheck: { problems: [] },
};

const notReady: api.FinalReport = {
  ...base,
  verdict: {
    kind: "not_ready",
    detail: {
      reasons: [
        "Todavía no se ha comprobado el móvil después de los cambios.",
        "Hay cambios que fallaron: com.samsung.android.kidsinstaller.",
      ],
    },
  },
};

/** El texto de la página sin «No reinicies»: no debe quedar ninguna otra mención a reiniciar. */
const rebootMentions = () => (document.body.textContent ?? "").replaceAll("No reinicies", "");

function setup() {
  useStore.setState({ ...initialState(), step: "report" });
  render(<Report />);
}

beforeEach(() => {
  vi.clearAllMocks();
});

test("el informe solo dice que se puede reiniciar con PASS_READY_TO_REBOOT", async () => {
  vi.mocked(api.finalReport).mockResolvedValue(base);
  setup();
  expect(await screen.findByText("Todo en orden. Ya puedes reiniciar el móvil.")).toBeInTheDocument();
  expect(api.finalReport).toHaveBeenCalledTimes(1);
  expect(screen.getByText("12 apps desinstaladas")).toBeInTheDocument();
  expect(screen.getByText("1 app desactivada")).toBeInTheDocument();
  expect(screen.getByText("2 cambios restaurados")).toBeInTheDocument();
  expect(screen.getByText("Protegidos por el sistema")).toBeInTheDocument();
  expect(screen.getByText("El móvil no deja quitar estas apps sin root; se quedan como estaban.")).toBeInTheDocument();
  expect(screen.getByText("com.samsung.android.app.spage")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar los registros" })).toBeInTheDocument();
});

test("el informe NotReady lista los motivos y abre el historial", async () => {
  vi.mocked(api.finalReport).mockResolvedValue(notReady);
  setup();
  expect(
    await screen.findByText("Todavía no se ha comprobado el móvil después de los cambios."),
  ).toBeInTheDocument();
  expect(screen.getByText("Hay cambios que fallaron: com.samsung.android.kidsinstaller.")).toBeInTheDocument();
  expect(screen.queryByText("Todo en orden. Ya puedes reiniciar el móvil.")).not.toBeInTheDocument();
  expect(rebootMentions()).not.toMatch(/reinici/i);
  fireEvent.click(screen.getByRole("button", { name: "Abrir Restaurar e historial" }));
  expect(useStore.getState().historyOpen).toBe(true);
});

test("sin protegidos no sale la lista", async () => {
  vi.mocked(api.finalReport).mockResolvedValue({ ...base, protected: [] });
  setup();
  await screen.findByText("Todo en orden. Ya puedes reiniciar el móvil.");
  expect(screen.queryByText("Protegidos por el sistema")).not.toBeInTheDocument();
});

test("con BUSY_ERROR lo dice y deja reintentar", async () => {
  vi.mocked(api.finalReport).mockRejectedValueOnce(api.BUSY_ERROR).mockResolvedValueOnce(base);
  setup();
  expect(await screen.findByText("Ya hay cambios en marcha. Espera a que terminen.")).toBeInTheDocument();
  expect(rebootMentions()).not.toMatch(/reinici/i);
  fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
  expect(await screen.findByText("Todo en orden. Ya puedes reiniciar el móvil.")).toBeInTheDocument();
  await waitFor(() => expect(api.finalReport).toHaveBeenCalledTimes(2));
});

test("si se pierde el móvil ofrece volver a conectar", async () => {
  vi.mocked(api.finalReport).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo.`);
  setup();
  fireEvent.click(await screen.findByRole("button", { name: "Volver a conectar" }));
  expect(useStore.getState().step).toBe("connect");
});

test("report_shows_step_marks: hecho, no hacía falta y sin hacer, en español", async () => {
  vi.mocked(api.finalReport).mockResolvedValue({
    ...base,
    steps: { install_apps: "done", installer_bypass: "skipped", debloat: "done", phone_settings: "done" },
  });
  setup();
  const list = await screen.findByRole("list", { name: "Pasos del móvil" });
  expect(list).toHaveTextContent("Instalar apps: hecho");
  expect(list).toHaveTextContent("Limpieza: hecho");
  expect(list).toHaveTextContent("Quitar bloqueo del instalador: no hacía falta en este móvil");
  expect(list).toHaveTextContent("Notificaciones: sin hacer");
  expect(list).toHaveTextContent("Ajustes en el móvil: hecho");
});

test("las marcas de los pasos también salen si el informe no está listo", async () => {
  vi.mocked(api.finalReport).mockResolvedValue({ ...notReady, steps: { install_apps: "done" } });
  setup();
  expect(await screen.findByRole("list", { name: "Pasos del móvil" })).toHaveTextContent("Instalar apps: hecho");
});

test("muestra el progreso real del informe al recibir eventos report-progress", async () => {
  let emitProgress!: (p: api.StepProgress) => void;
  vi.mocked(api.onReportProgress).mockImplementation(async (cb) => {
    emitProgress = cb;
    return () => {};
  });
  vi.mocked(api.finalReport).mockReturnValue(new Promise(() => {}));
  render(<Report />);
  await waitFor(() => expect(api.onReportProgress).toHaveBeenCalled());
  act(() => emitProgress({ done: 2, total: 4, stage: "tweaks" }));
  expect(screen.getByText("Verificando ajustes en el móvil… (2 de 4)")).toBeInTheDocument();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "2");
});

test("el informe permite copiar y guardar un resumen legible sin datos personales", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText },
    configurable: true,
  });
  const createObjectURL = vi.fn(() => "blob:globbie-summary");
  const revokeObjectURL = vi.fn();
  Object.defineProperty(URL, "createObjectURL", { value: createObjectURL, configurable: true });
  Object.defineProperty(URL, "revokeObjectURL", { value: revokeObjectURL, configurable: true });
  vi.mocked(api.finalReport).mockResolvedValue({
    ...base,
    model: "V2602A",
    disabled: 12,
    protected: ["com.vivo.appstore"],
  });
  render(<Report />);
  fireEvent.click(await screen.findByRole("button", { name: "Copiar resumen legible" }));
  expect(await screen.findByText("Resumen copiado al portapapeles (sin datos personales).")).toBeInTheDocument();
  const copied = writeText.mock.calls[0][0] as string;
  expect(copied).toContain("V2602A");
  expect(copied).toContain("com.vivo.appstore");

  fireEvent.click(screen.getByRole("button", { name: "Guardar resumen (.txt)" }));
  expect(screen.getByText("Resumen descargado (globbie-resumen-V2602A.txt).")).toBeInTheDocument();
  expect(createObjectURL).toHaveBeenCalledTimes(1);
  expect(revokeObjectURL).toHaveBeenCalledWith("blob:globbie-summary");
});
