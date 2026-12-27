import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import Console from "./Console";
import type { CommandRecord } from "../api";
import * as api from "../api";
import { save } from "@tauri-apps/plugin-dialog";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const line = (n: number, over: Partial<CommandRecord> = {}): CommandRecord => ({
  ts: `2026-12-13T10:20:0${n}Z`,
  step: "connect",
  program: "adb",
  args: ["devices", `-l${n}`],
  exit_code: 0,
  stdout: "",
  stderr: "",
  duration_ms: 5,
  timed_out: false,
  ...over,
});
const three = [line(1), line(2), line(3)];

const local = (ts: string) =>
  new Date(ts).toLocaleTimeString("es-ES", { hourCycle: "h23" });

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  useStore.setState(initialState());
});

test("novato no ve la consola", () => {
  const { container } = render(<Console level="novato" lines={three} />);
  expect(container).toBeEmptyDOMElement();
});

test("la hora usa el reloj de 0 a 23 (hourCycle h23, no hour12: false)", () => {
  const spy = vi.spyOn(Date.prototype, "toLocaleTimeString");
  render(<Console level="avanzado" lines={[line(1)]} />);
  expect(spy).toHaveBeenCalledWith("es-ES", { hourCycle: "h23" });
  spy.mockRestore();
});

test("intermedio la ve plegada con el número de registros", () => {
  render(<Console level="intermedio" lines={three} />);
  const head = screen.getByRole("button", { name: /Consola \(3 registros\)/ });
  expect(screen.queryByText(/adb devices -l1/)).not.toBeInTheDocument();
  fireEvent.click(head);
  expect(screen.getByText(/adb devices -l1/)).toBeInTheDocument();
  expect(screen.getAllByText(/adb devices/)).toHaveLength(3);
});

test("avanzado la ve abierta, con hora, paso y código de salida", () => {
  render(<Console level="avanzado" lines={[line(1), line(2, { exit_code: null, timed_out: true })]} />);
  expect(screen.getByText(local("2026-12-13T10:20:01Z"))).toBeInTheDocument();
  expect(screen.getAllByText("Conectar el móvil").length).toBe(2);
  expect(screen.getByText(/adb devices -l1/)).toBeInTheDocument();
  expect(screen.getByText("tiempo agotado")).toBeInTheDocument();
});

test("exportar registros pide destino y llama a exportSession; cancelar no hace nada", async () => {
  render(<Console level="avanzado" lines={three} />);
  vi.mocked(save).mockResolvedValueOnce("C:\\x\\globbie-registros.zip");
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros" }));
  await waitFor(() => expect(api.exportSession).toHaveBeenCalledWith("C:\\x\\globbie-registros.zip"));
  expect(vi.mocked(save).mock.calls[0][0]).toMatchObject({ defaultPath: "globbie-registros.zip" });

  vi.mocked(api.exportSession).mockClear();
  vi.mocked(save).mockResolvedValueOnce(null);
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros" }));
  await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
  expect(api.exportSession).not.toHaveBeenCalled();
});

test("la hora se muestra en hora local, también con desfase distinto de Z", () => {
  render(<Console level="avanzado" lines={[line(1, { ts: "2026-12-13T23:59:58+05:30" }), line(2, { ts: "no es fecha" })]} />);
  expect(screen.getByText(local("2026-12-13T23:59:58+05:30"))).toBeInTheDocument();
  expect(screen.getByText("no es fecha")).toBeInTheDocument();
});

test("si exportar falla se guarda un error visible", async () => {
  render(<Console level="avanzado" lines={three} />);
  vi.mocked(save).mockResolvedValueOnce("C:\\x\\a.zip");
  vi.mocked(api.exportSession).mockRejectedValueOnce("disco lleno");
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros" }));
  await waitFor(() =>
    expect(useStore.getState().error).toBe("No se pudieron exportar los registros: disco lleno"),
  );
  vi.mocked(save).mockRejectedValueOnce(new Error("sin diálogo"));
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros" }));
  await waitFor(() => expect(useStore.getState().error).toContain("sin diálogo"));
});

test("los registros más nuevos salen arriba y el botón invierte el orden, que se recuerda", () => {
  const commands = () => screen.getAllByText(/adb devices/).map((el) => el.textContent);
  const { unmount } = render(<Console level="avanzado" lines={three} />);
  expect(commands()).toEqual(["adb devices -l3", "adb devices -l2", "adb devices -l1"]);

  fireEvent.click(screen.getByRole("button", { name: "Más recientes arriba" }));
  expect(commands()).toEqual(["adb devices -l1", "adb devices -l2", "adb devices -l3"]);
  expect(screen.getByRole("button", { name: "Más antiguos arriba" })).toHaveAttribute(
    "aria-pressed",
    "false",
  );

  unmount();
  render(<Console level="avanzado" lines={three} />);
  expect(commands()).toEqual(["adb devices -l1", "adb devices -l2", "adb devices -l3"]);
});
