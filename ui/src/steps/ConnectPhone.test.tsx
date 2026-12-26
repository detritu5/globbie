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
      illustration: "wifi-misma.svg",
      title: "Conecta el móvil a la misma Wi-Fi",
      body: ["El PC y el móvil tienen que estar en la misma red Wi-Fi."],
      highlight: null,
      only_novato: false,
      open: null,
      check: null,
      wait_minutes: null,
      svg: "<svg/>",
    },
  ],
};

async function openWireless() {
  fireEvent.click(screen.getByRole("button", { name: "Conectar sin cable" }));
  await tick();
}

test("conectar sin cable abre la guía y el formulario de emparejamiento", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockImplementation(async (_profile, id) =>
    id === "connect-wireless" ? wirelessGuide : guide,
  );
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  expect(api.getGuide).toHaveBeenCalledWith("_common", "connect-wireless");
  expect(screen.getByRole("heading", { name: "Conecta el móvil a la misma Wi-Fi" })).toBeInTheDocument();
  expect(screen.getByLabelText("Dirección IP y puerto")).toBeInTheDocument();
  expect(screen.getByLabelText("Código de 6 dígitos")).toBeInTheDocument();
  expect(screen.queryByLabelText("Dirección IP y puerto de conexión")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Emparejar y conectar" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Volver a conectar con cable" })).toBeInTheDocument();
});

test("una dirección con letras o un código corto no llama a emparejar", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), { target: { value: "abc:37123" } });
  fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "123456" } });
  expect(screen.getByRole("button", { name: "Emparejar y conectar" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), {
    target: { value: "192.168.1.20:37123" },
  });
  fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "12" } });
  expect(screen.getByRole("button", { name: "Emparejar y conectar" })).toBeDisabled();
  expect(api.wirelessPair).not.toHaveBeenCalled();
});

test("emparejar y conectar deja el móvil listo y borra el código", async () => {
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
  await openWireless();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), {
    target: { value: "192.168.1.20:37123" },
  });
  fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "123456" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(api.wirelessPair).toHaveBeenCalledWith("192.168.1.20:37123", "123456");
  expect(screen.getByText("Conectado sin cable: V2602A")).toBeInTheDocument();
  expect(screen.getByLabelText("Código de 6 dígitos")).toHaveValue("");
});

test("código incorrecto, tiempo agotado e inalcanzable dan su mensaje", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  const fill = () => {
    fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), {
      target: { value: "192.168.1.20:37123" },
    });
    fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "000000" } });
  };
  vi.mocked(api.wirelessPair).mockRejectedValueOnce({ kind: "bad_code" });
  fill();
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent(/código no es correcto o ha caducado/);

  vi.mocked(api.wirelessPair).mockRejectedValueOnce({ kind: "timeout" });
  fill();
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent(/no ha respondido a tiempo/);

  vi.mocked(api.wirelessPair).mockRejectedValueOnce({ kind: "unreachable" });
  fill();
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent(/No llego al móvil/);

  vi.mocked(api.wirelessPair).mockRejectedValueOnce({ kind: "unknown_phone" });
  fill();
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByRole("alert")).toHaveTextContent(/no he podido saber cuál es.*con el cable/);
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
});

test("si empareja pero no conecta aparece la dirección de conexión", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.wirelessPair).mockRejectedValue({ kind: "paired_not_connected" });
  vi.mocked(api.wirelessConnect).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), {
    target: { value: "192.168.1.20:37123" },
  });
  fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "123456" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  expect(screen.getByLabelText("Dirección IP y puerto de conexión")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto de conexión"), {
    target: { value: "192.168.1.20:41234" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Conectar" }));
  await tick();
  expect(api.wirelessConnect).toHaveBeenCalledWith("192.168.1.20:41234");
  expect(screen.getByText("Conectado sin cable: V2602A")).toBeInTheDocument();
});

test("si se pierde la Wi-Fi se ofrece volver a conectar sin el código", async () => {
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  vi.mocked(api.wirelessPair).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
  });
  vi.mocked(api.wirelessReconnect).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  fireEvent.change(screen.getByLabelText("Dirección IP y puerto"), {
    target: { value: "192.168.1.20:37123" },
  });
  fireEvent.change(screen.getByLabelText("Código de 6 dígitos"), { target: { value: "123456" } });
  fireEvent.click(screen.getByRole("button", { name: "Emparejar y conectar" }));
  await tick();
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
  });
  await tick(1500);
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  await tick(1500);
  expect(screen.getByText(/Se ha perdido la conexión sin cable/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Continuar" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Volver a conectar" }));
  await tick();
  expect(api.wirelessReconnect).toHaveBeenCalled();
  expect(screen.getByText("Conectado sin cable: V2602A")).toBeInTheDocument();
});

test("si ya hay USB, al entrar sin cable se avisa", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "ABC",
    model: "V2602A",
    transport: "usb",
  });
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  await openWireless();
  expect(screen.getByRole("alert")).toHaveTextContent(/Ya hay un móvil conectado por cable/);
});

test("el mismo móvil por cable y sin cable avisa y usa el cable", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "ABC",
    model: "V2602A",
    transport: "usb",
    hardware_serial: "R5CT9XK2QA",
    also_wireless: true,
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(screen.getByText("Conectado: V2602A")).toBeInTheDocument();
  expect(screen.getByText("El móvil está conectado por cable y sin cable. Uso el cable.")).toBeInTheDocument();
});

test("sin cable, el móvil se recuerda por su número de serie y no por la dirección", async () => {
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
    hardware_serial: "R5CT9XK2QA",
  });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  expect(useStore.getState().device?.serial).toBe("R5CT9XK2QA");
});

test("Continuar olvida el reintento sin cable", async () => {
  useStore.getState().setResumeWireless(true);
  vi.mocked(api.getGuide).mockResolvedValue(wirelessGuide);
  vi.mocked(api.deviceState).mockResolvedValue({
    kind: "ready",
    serial: "192.168.1.20:41234",
    model: "V2602A",
    transport: "tcp",
  });
  const onDone = vi.fn();
  render(<ConnectPhone onDone={onDone} />);
  await tick();
  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  expect(onDone).toHaveBeenCalledTimes(1);
  expect(useStore.getState().resumeWireless).toBe(false);
});

test("la edición testers también puede conectar sin cable", async () => {
  useStore.setState({ ...initialState(), edition: "testers" });
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  expect(screen.getByRole("button", { name: "Conectar sin cable" })).toBeEnabled();
});
