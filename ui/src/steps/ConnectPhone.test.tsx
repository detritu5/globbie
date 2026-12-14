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
  expect(api.getGuide).toHaveBeenCalledWith("vivo-originos7", "connect-usb");
  expect(screen.getByRole("heading", { name: "Conecta el cable de datos" })).toBeInTheDocument();
  expect(screen.getByText("Mira el móvil y pulsa Permitir (marca Permitir siempre)")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /Conectar sin cable/ })).toBeDisabled();
  expect(screen.getByText("Próximamente")).toBeInTheDocument();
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
    .mockResolvedValueOnce({ kind: "ready", serial: "10AE1B2C", model: "V2507A", transport: "usb" });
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
  expect(useStore.getState().device).toEqual({ serial: "10AE1B2C", model: "V2507A" });

  // Con el móvil listo se deja de preguntar.
  await tick(6000);
  expect(api.deviceState).toHaveBeenCalledTimes(3);

  fireEvent.click(screen.getByRole("button", { name: "Continuar" }));
  expect(onDone).toHaveBeenCalledTimes(1);
});

test("elegir Samsung carga la guía de Samsung", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  render(<ConnectPhone onDone={vi.fn()} />);
  await tick();
  const picker = screen.getByRole("radiogroup", { name: "¿Qué móvil tienes?" });
  expect(picker).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: "Vivo" })).toHaveAttribute("aria-checked", "true");
  expect(api.getGuide).toHaveBeenLastCalledWith("vivo-originos7", "connect-usb");

  fireEvent.click(screen.getByRole("radio", { name: "Samsung" }));
  await tick();
  expect(screen.getByRole("radio", { name: "Samsung" })).toHaveAttribute("aria-checked", "true");
  expect(api.getGuide).toHaveBeenLastCalledWith("samsung-oneui", "connect-usb");
  expect(screen.getByRole("heading", { name: "Conecta el cable de datos" })).toBeInTheDocument();
});

test("una guía lenta de otra marca no pisa la elegida", async () => {
  vi.mocked(api.deviceState).mockResolvedValue({ kind: "no_device" });
  let resolveVivo: (g: GuideDto) => void = () => {};
  const samsung: GuideDto = { ...guide, title: "Samsung", slides: [{ ...guide.slides[0], title: "Paso de Samsung" }] };
  vi.mocked(api.getGuide)
    .mockImplementationOnce(() => new Promise((r) => (resolveVivo = r)))
    .mockResolvedValueOnce(samsung);
  render(<ConnectPhone onDone={vi.fn()} />);
  fireEvent.click(screen.getByRole("radio", { name: "Samsung" }));
  await tick();
  resolveVivo(guide);
  await tick();
  expect(screen.getByRole("heading", { name: "Paso de Samsung" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Conecta el cable de datos" })).not.toBeInTheDocument();
});
