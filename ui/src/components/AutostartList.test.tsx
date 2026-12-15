import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import AutostartList from "./AutostartList";
import * as api from "../api";

vi.mock("../api");

const apps = [
  { package: "com.whatsapp", name: "WhatsApp" },
  { package: "org.telegram.messenger", name: "Telegram" },
] as unknown as api.ManualRules[];

beforeEach(() => {
  vi.clearAllMocks();
});

test("si el perfil no sabe leer el inicio automático, solo enseña los nombres", async () => {
  vi.mocked(api.autostartStates).mockResolvedValue(null);
  render(<AutostartList apps={apps} />);
  await waitFor(() => expect(api.autostartStates).toHaveBeenCalledWith(["com.whatsapp", "org.telegram.messenger"]));
  expect(screen.getByText("WhatsApp")).toBeInTheDocument();
  await waitFor(() => expect(screen.queryByRole("button")).not.toBeInTheDocument());
  expect(screen.queryByText(/Inicio automático/)).not.toBeInTheDocument();
});

test("enseña lo que falta y cuenta las apps a las que les falta algo", async () => {
  vi.mocked(api.autostartStates).mockResolvedValue([
    { package: "com.whatsapp", autostart: true, associated: true },
    { package: "org.telegram.messenger", autostart: false, associated: null },
  ]);
  render(<AutostartList apps={apps} />);
  expect(await screen.findByText("A 1 app le falta algo: actívalo con la guía de las 4 reglas en el paso «Ajustes en el móvil».")).toBeInTheDocument();
  expect(screen.getByText("falta")).toHaveClass("warn");
  expect(screen.getByText("no se pudo leer")).toBeInTheDocument();
  expect(screen.getAllByText("activado")).toHaveLength(2);
});

test("todo activado lo dice, y «Volver a mirar» vuelve a leer el móvil", async () => {
  vi.mocked(api.autostartStates).mockResolvedValue([
    { package: "com.whatsapp", autostart: true, associated: true },
    { package: "org.telegram.messenger", autostart: true, associated: true },
  ]);
  render(<AutostartList apps={apps} />);
  expect(await screen.findByText("Todas tienen el inicio automático y el asociado activados.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Volver a mirar" }));
  await waitFor(() => expect(api.autostartStates).toHaveBeenCalledTimes(2));
});

test("si falla la lectura lo avisa y deja volver a probar", async () => {
  vi.mocked(api.autostartStates).mockRejectedValue("sin permiso");
  render(<AutostartList apps={apps} />);
  expect(await screen.findByRole("alert")).toHaveTextContent("No se pudo leer el inicio automático: sin permiso");
  expect(screen.getByRole("button", { name: "Volver a mirar" })).toBeEnabled();
});
