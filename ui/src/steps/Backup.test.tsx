import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import { save } from "@tauri-apps/plugin-dialog";
import Backup from "./Backup";
import * as api from "../api";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const summary: api.SnapshotSummary = {
  serial: "10AD5Z2",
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
  expect(screen.getByText("Globbie solo va a leer. No cambia nada en tu móvil.")).toBeInTheDocument();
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
  expect(await screen.findByText("Soportado · en pruebas")).toBeInTheDocument();
  expect(screen.getByText("V2507A (vivo X300)")).toBeInTheDocument();
  expect(screen.getByText("MediaTek")).toBeInTheDocument();
  expect(screen.getByText("512")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar para revisar" })).toBeInTheDocument();
  expect(useStore.getState().stepStatus.backup).toBe("done");
  expect(useStore.getState().stepStatus.install_apps).toBe("locked");
  expect(useStore.getState().step).toBe("backup");
  expect(useStore.getState().device).toEqual(summary);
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
  expect(await screen.findByText(/Copia exportada/)).toBeInTheDocument();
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
  expect(await screen.findByText("Registros exportados: C:\\x\\registros.zip")).toBeInTheDocument();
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

test("sin writes_allowed no aparece Continuar con la limpieza", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue(summary);
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  expect(await screen.findByText("Soportado · en pruebas")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Continuar con la limpieza" })).not.toBeInTheDocument();
  expect(
    screen.getByText("Este móvil todavía no está confirmado: de momento Globbie solo mira, no cambia nada."),
  ).toBeInTheDocument();
});

test("con writes_allowed se continúa al paso 4, Instalar apps", async () => {
  vi.mocked(api.captureBackup).mockResolvedValue({ ...summary, writes_allowed: true, installer_step: false });
  render(<Backup />);
  fireEvent.click(screen.getByRole("button", { name: "Hacer la copia" }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar con la limpieza" }));
  const s = useStore.getState();
  expect(s.step).toBe("install_apps");
  expect(s.stepStatus.install_apps).toBe("active");
  expect(s.stepStatus.installer_bypass).toBe("skipped");
  expect(s.stepStatus.debloat).toBe("locked");
  expect(s.stepStatus.notifications).toBe("locked");
  expect(s.stepStatus.phone_settings).toBe("locked");
  expect(s.stepStatus.backup).toBe("done");
});
