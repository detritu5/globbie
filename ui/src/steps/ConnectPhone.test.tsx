import { render, screen, fireEvent, act } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import ConnectPhone from "./ConnectPhone";
import * as api from "../api";
import type { GuideDto } from "../guides/types";
import { useStore, initialState } from "../state/store";

vi.mock("../api");

const guide: GuideDto = {
  id: "connect-usb",
  title: "Conectar por USB",
  slides: [
    {
      illustration: "cable.svg",
      title: "Conecta el cable de datos",
      body: ["Usa un cable de datos."],
      highlight: null,
      only_novato: false,
      open: null,
      check: null,
      wait_minutes: null,
      svg: "<svg/>",
    },
  ],
};

/** Deja correr las promesas pendientes y avanza el reloj falso. */
const tick = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  vi.clearAllMocks();
  vi.useFakeTimers();
  useStore.setState(initialState());
  vi.mocked(api.getGuide).mockResolvedValue(guide);
});

afterEach(() => {
  vi.useRealTimers();
});

test("unauthorized pide pulsar Permitir", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "unauthorized", serial: "ABC" });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(api.getGuide).toHaveBeenCalledWith("_common", "connect-usb");
  expect(screen.getByRole("heading", { name: "Conecta el cable de datos" })).toBeInTheDocument();
  expect(screen.getByText("Mira el móvil y pulsa Permitir (marca Permitir siempre)")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Conectar sin cable" })).toBeEnabled();
  expect(screen.queryByText("Próximamente")).not.toBeInTheDocument();
});

test("dos dispositivos bloquean Continuar y piden dejar uno", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "multiple", serials: ["A", "B"] });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(
    screen.getByText("Hay 2 dispositivos conectados. Deja solo el móvil que quieres globalizar"),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("ready muestra el modelo y Continuar llama a onDone", async () => {
  vi.mocked(api.deviceState)
    .mockResolvedValueOnce({ kind: "no_device" })
    .mockRejectedValueOnce("No se pudo consultar adb: se cerró")
    .mockResolvedValueOnce({ kind: "ready", serial: "10AE1B2C", model: "V2507A", transport: "usb" })
    .mockResolvedValue({ kind: "ready", serial: "10AE1B2C", model: "V2507A", transport: "usb" });
  const onDone = vi.fn();
  render(<ConnectPhone onDone={onDone} />);
  await tick();
  expect(screen.getByText("Conecta el móvil con un cable de datos")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();

  // Una llamada que falla no bloquea: se avisa y se sigue preguntando.
  await tick(1500);
  expect(api.deviceState).toHaveBeenCalledTimes(2);
  expect(screen.getByText(/No he podido comprobar el móvil/)).toBeInTheDocument();

  await tick(1500);
  expect(api.deviceState).toHaveBeenCalledTimes(3);
  expect(screen.getByText("Conectado: V2507A")).toBeInTheDocument();
  expect(screen.queryByText(/No he podido comprobar el móvil/)).not.toBeInTheDocument();
  expect(useStore.getState().device).toEqual({
    serial: "10AE1B2C",
    model: "V2507A",
    hardwareSerial: null,
    transport: "usb",
  });

  // Sigue preguntando por si se pierde la conexión (sobre todo sin cable).
  await tick(1500);
  expect(api.deviceState).toHaveBeenCalledTimes(4);

  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  expect(onDone).toHaveBeenCalledTimes(1);
});

test("no pregunta la marca: enseña la guía común y el perfil se elige solo", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "10AG9C04FN001L0",
    model: "V2602A",
    transport: "usb",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument();
  expect(screen.queryByRole("radio")).not.toBeInTheDocument();
  expect(api.getGuide).toHaveBeenCalledTimes(1);
  expect(api.getGuide).toHaveBeenCalledWith("_common", "connect-usb");
  expect(
    screen.getByText("En la copia, Globbie lee la marca y el modelo y elige solo el perfil de limpieza que le toca."),
  ).toBeInTheDocument();
});

const wirelessGuide: GuideDto = {
  id: "connect-wireless",
  title: "Conectar el móvil sin cable",
  slides: [
    {
      illustration: "wifi-comun.svg",
      title: "Pon el PC y el móvil en la misma Wi-Fi",
      body: ["Misma red."],
      highlight: null,
      only_novato: false,
      open: null,
      check: null,
      wait_minutes: null,
      svg: "<svg/>",
    },
  ],
};

test("conectar sin cable abre la guía y el formulario de emparejamiento", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockImplementation(async (_profile, id) =>
    id === "connect-wireless" ? wirelessGuide : guide,
  );
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
  expect(api.getGuide).toHaveBeenCalledWith("_common", "connect-wireless");
  expect(screen.getByRole("heading", { name: "Pon el PC y el móvil en la misma Wi-Fi" })).toBeInTheDocument();
  expect(screen.getByLabelText("Dirección IP")).toBeInTheDocument();
  expect(screen.getByLabelText("Puerto de emparejamiento")).toBeInTheDocument();
  expect(screen.getByLabelText("Código de 6 números")).toBeInTheDocument();
  expect(screen.getByLabelText("Puerto de conexión")).toBeInTheDocument();
  expect(screen.getByText(/código QR no se usa/)).toBeInTheDocument();
});

test("un código que no tiene 6 números no llama a emparejar", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
  fireEvent.change(screen.getByLabelText("Dirección IP"), { target: { value: "192.168.1.20" } });
  fireEvent.change(screen.getByLabelText("Puerto de emparejamiento"), { target: { value: "37123" } });
  fireEvent.change(screen.getByLabelText("Código de 6 números"), { target: { value: "12" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  expect(screen.getByRole("alert")).toHaveTextContent("El código de emparejamiento son 6 números.");
  expect(api.wirelessPair).not.toHaveBeenCalled();
});

test("emparejar y conectar deja el móvil listo", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.wirelessPair).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
    hardware_serial: "R5CT9XK2QA",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
  fireEvent.change(screen.getByLabelText("Dirección IP"), { target: { value: "192.168.1.20" } });
  fireEvent.change(screen.getByLabelText("Puerto de emparejamiento"), { target: { value: "37123" } });
  fireEvent.change(screen.getByLabelText("Código de 6 números"), { target: { value: "123456" } });
  fireEvent.change(screen.getByLabelText("Puerto de conexión"), { target: { value: "41234" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(api.wirelessPair).toHaveBeenCalledWith("192.168.1.20", "37123", "123456", "41234");
  expect(screen.getByText("Conectado: V2602A")).toBeInTheDocument();
  expect(useStore.getState().device).toMatchObject({
    serial: "192.168.1.20:41234",
    hardwareSerial: "R5CT9XK2QA",
    transport: "tcp",
  });
});

test("si el código es incorrecto se explica y no se sigue", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.wirelessPair).mockRejectedValue({ kind: "pair_rejected" });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
  fireEvent.change(screen.getByLabelText("Dirección IP"), { target: { value: "192.168.1.20" } });
  fireEvent.change(screen.getByLabelText("Puerto de emparejamiento"), { target: { value: "37123" } });
  fireEvent.change(screen.getByLabelText("Código de 6 números"), { target: { value: "000000" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent(/código no es correcto/);
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("si se pierde la Wi-Fi se ofrece volver a conectar", async () => {
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.wirelessReconnect).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
    hardware_serial: "R5CT9XK2QA",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
    hardware_serial: "R5CT9XK2QA",
  });
  await tick(1500);
  expect(screen.getByText("Conectado: V2602A")).toBeInTheDocument();
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  await tick(1500);
  expect(screen.getByText(/Se perdió la conexión inalámbrica/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  await tick();
  expect(api.wirelessReconnect).toHaveBeenCalled();
  expect(screen.getByText("Conectado: V2602A")).toBeInTheDocument();
});

test("la edición testers también puede conectar sin cable", async () => {
  useStore.setState({ ...initialState(), edition: "testers" });
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(screen.getByRole("button", { name: "Conectar sin cable" })).toBeEnabled();
});
