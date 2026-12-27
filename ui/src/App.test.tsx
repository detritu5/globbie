import { render, screen, waitFor, act, fireEvent } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import App from "./App";
import * as api from "./api";
import { useStore, initialState } from "./state/store";

vi.mock("./api");

let emit: (rec: api.CommandRecord) => void;
const unlisten = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
  vi.mocked(api.getSettings).mockResolvedValue({ level: "avanzado", sdk_license_sha256: null });
  vi.mocked(api.toolchainStatus).mockReturnValue(new Promise(() => {}));
  vi.mocked(api.onInstallProgress).mockResolvedValue(vi.fn());
  vi.mocked(api.onConsoleLine).mockImplementation(async (cb) => {
    emit = cb;
    return unlisten;
  });
});

test("muestra el nombre de la app y el paso actual", () => {
  render(<App />);
  expect(screen.getByRole("heading", { name: "Globbie" })).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Preparar el PC" })).toBeInTheDocument();
});

test("lee el nivel al arrancar, recibe líneas de consola y se desuscribe", async () => {
  const { unmount } = render(<App />);
  await waitFor(() => expect(useStore.getState().level).toBe("avanzado"));
  act(() =>
    emit({ ts: "2026-12-13T10:00:00Z", step: "connect", program: "adb", args: ["devices"],
      exit_code: 0, stdout: "", stderr: "", duration_ms: 1, timed_out: false }),
  );
  expect(screen.getByText("adb devices")).toBeInTheDocument();
  unmount();
  await waitFor(() => expect(unlisten).toHaveBeenCalled());
});

test("si fallan los ajustes o la consola se avisa con un aviso que se puede cerrar", async () => {
  vi.mocked(api.getSettings).mockRejectedValueOnce(new Error("no hay archivo"));
  vi.mocked(api.onConsoleLine).mockRejectedValueOnce("evento caído");
  render(<App />);
  const alert = await screen.findByRole("alert");
  await waitFor(() => {
    expect(useStore.getState().error).toBeTruthy();
  });
  expect(alert.textContent).toMatch(/No se pudieron leer los ajustes: no hay archivo|No se pudo abrir la consola: evento caído/);
  fireEvent.click(screen.getByRole("button", { name: "Cerrar aviso" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("el enlace de la barra lateral abre Restaurar e historial y se puede cerrar", async () => {
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  useStore.setState({ ...initialState(), step: "debloat" });
  useStore.getState().completeBackup();
  vi.mocked(api.debloatPlan).mockReturnValue(new Promise(() => {}));
  render(<App />);
  fireEvent.click(screen.getByRole("button", { name: "Restaurar e historial" }));
  expect(await screen.findByRole("heading", { name: "Restaurar e historial" })).toBeInTheDocument();
  await waitFor(() => expect(api.history).toHaveBeenCalled());
  expect(await screen.findByText("Todavía no hay cambios en este móvil.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cerrar el historial" }));
  expect(screen.getByRole("heading", { name: "Limpieza" })).toBeInTheDocument();
});

test("una alerta roja del paso 6 sigue a la vista tras abrir y cerrar el historial, sin «Aplicar»", async () => {
  const plan: api.DebloatPlan = {
    items: [
      {
        package: "com.facebook.appmanager", name: "Facebook App Manager", notes: null, tier: 1,
        action: "uninstall", status: { kind: "proposed", detail: { selected: true } },
        command: "pm uninstall -k --user 0 com.facebook.appmanager",
        undo: "cmd package install-existing --user 0 com.facebook.appmanager",
        system: true,
      },
    ],
    kept: [],
    protected_count: 0,
  };
  vi.mocked(api.debloatPlan).mockResolvedValue(plan);
  vi.mocked(api.onDebloatProgress).mockResolvedValue(vi.fn());
  vi.mocked(api.applyDebloat).mockResolvedValue({
    results: [["com.facebook.appmanager", { kind: "uninstalled" }]],
    batches: [1],
    stopped: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
    last_postcheck: null,
    layer3: null,
  });
  vi.mocked(api.history).mockResolvedValue({ items: [], tweaks: [], skipped_lines: 0, alert: null });
  useStore.setState({ ...initialState(), step: "debloat" });
  useStore.getState().completeBackup();
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Quitar 1 app" }));
  fireEvent.click(screen.getByRole("button", { name: "Sí, quitar" }));
  expect(await screen.findByText("Algo no va bien.")).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Restaurar e historial" }));
  expect(await screen.findByRole("heading", { name: "Restaurar e historial" })).toBeInTheDocument();
  // El historial muestra el mismo panel rojo.
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cerrar el historial" }));

  expect(screen.getByRole("heading", { name: "Limpieza" })).toBeInTheDocument();
  expect(screen.getByText("Algo no va bien.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Restaurar todo" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Aplicar/ })).not.toBeInTheDocument();
  expect(api.debloatPlan).toHaveBeenCalledTimes(1);
});

test("si se conecta otro móvil distinto con la app abierta, avisa y vuelve a Conectar el móvil", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  try {
    useStore.setState({
      ...initialState(),
      step: "debloat",
      device: { serial: "VIVO111", model: "V2602A" },
    });
    useStore.getState().completeBackup();
    vi.mocked(api.debloatPlan).mockReturnValue(new Promise(() => {}));
    vi.mocked(api.getGuide).mockReturnValue(new Promise(() => {}));
    vi.mocked(api.deviceState).mockResolvedValue({
      kind: "ready",
      serial: "SAMSUNG222",
      model: "SM-A576B",
      transport: "usb",
    });

    render(<App />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });

    expect(useStore.getState().step).toBe("connect");
    expect(useStore.getState().device?.serial).not.toBe("VIVO111");
    expect(screen.getByRole("alert")).toHaveTextContent(/Has conectado otro móvil distinto \(SM-A576B\)/);
  } finally {
    vi.useRealTimers();
  }
});

test("pasar del cable a la Wi-Fi con el mismo móvil no lo saca del paso", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  try {
    useStore.setState({
      ...initialState(),
      step: "debloat",
      device: { serial: "R5CT9XK2QA", model: "V2602A" },
    });
    useStore.getState().completeBackup();
    vi.mocked(api.debloatPlan).mockReturnValue(new Promise(() => {}));
    vi.mocked(api.deviceState).mockResolvedValue({
      kind: "ready",
      serial: "192.168.1.20:41234",
      model: "V2602A",
      transport: "tcp",
      hardware_serial: "R5CT9XK2QA",
    });
    render(<App />);
    const before = useStore.getState().step;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(api.deviceState).toHaveBeenCalled();
    expect(useStore.getState().step).toBe(before);
    expect(useStore.getState().device?.serial).toBe("R5CT9XK2QA");
  } finally {
    vi.useRealTimers();
  }
});

test("si se pierde la Wi-Fi después de Continuar, vuelve al modo sin cable", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  try {
    useStore.setState({
      ...initialState(),
      step: "backup",
      device: {
        serial: "192.168.1.20:41234",
        model: "V2602A",
        transport: "tcp",
        hardwareSerial: "R5CT9XK2QA",
      },
    });
    vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
    vi.mocked(api.getGuide).mockResolvedValue({
      id: "connect-wireless",
      title: "Conectar el móvil sin cable",
      slides: [
        {
          illustration: "wifi-misma.svg",
          title: "Conecta el móvil a la misma Wi-Fi",
          body: ["Misma red."],
          highlight: null,
          only_novato: false,
          open: null,
          check: null,
          wait_minutes: null,
          svg: "<svg/>",
        },
      ],
    });
    vi.mocked(api.previousBackup).mockResolvedValue(null);

    render(<App />);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });

    expect(useStore.getState().step).toBe("connect");
    expect(useStore.getState().resumeWireless).toBe(true);
    expect(await screen.findByRole("button", { name: "Volver a conectar" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Volver a conectar con cable" })).toBeInTheDocument();
  } finally {
    vi.useRealTimers();
  }
});

test("versión para testers: lo dice arriba y en el nombre", async () => {
  vi.mocked(api.appEdition).mockResolvedValue("testers");
  render(<App />);
  expect(
    await screen.findByText(
      "Versión para testers: solo lee el móvil, no cambia nada. Haz los pasos 1 a 3 y envía la copia.",
    ),
  ).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Globbie Testers" })).toBeInTheDocument();
  expect(useStore.getState().edition).toBe("testers");
});

test("la versión principal no enseña el aviso de testers", async () => {
  vi.mocked(api.appEdition).mockResolvedValue("principal");
  render(<App />);
  await waitFor(() => expect(api.appEdition).toHaveBeenCalled());
  expect(screen.queryByText(/Versión para testers/)).not.toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Globbie" })).toBeInTheDocument();
});
