import { render, screen, fireEvent, within, act } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import Sidebar from "./Sidebar";
import { useStore, initialState } from "../state/store";
import * as api from "../api";

vi.mock("../api");

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
});

test("los pasos 4 a 9 están bloqueados con 'Próximamente'", () => {
  render(<Sidebar />);
  const labels = [
    "Instalar apps",
    "Quitar bloqueo del instalador",
    "Limpieza",
    "Notificaciones",
    "Ajustes en el móvil",
    "Informe final",
  ];
  for (const label of labels) {
    const item = screen.getByText(label).closest("li")!;
    expect(item).toHaveAttribute("data-status", "locked");
    expect(within(item).getByText("Próximamente")).toBeInTheDocument();
  }
  expect(screen.getByText("Preparar el PC").closest("li")).toHaveAttribute("data-status", "active");
  expect(screen.getByText("Conectar el móvil").closest("li")).toHaveAttribute("data-status", "todo");
  expect(screen.getByText("Copia de seguridad").closest("li")).toHaveAttribute("data-status", "todo");
});

test("cambiar de nivel llama a setLevel", () => {
  render(<Sidebar />);
  fireEvent.click(screen.getByRole("radio", { name: "Avanzado" }));
  expect(api.setLevel).toHaveBeenCalledWith("avanzado");
  expect(useStore.getState().level).toBe("avanzado");
});

test("la ficha del móvil refleja el perfil", () => {
  render(<Sidebar />);
  expect(screen.getByText("Sin móvil conectado")).toBeInTheDocument();
  act(() => useStore.setState({
    device: {
      model: "V2307A", market_name: null, rom_version: "OriginOS 7", android_release: "16",
      soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0,
      untouchable_present: 0, profile_match: { kind: "supported", profile_id: "p", tested: false },
    },
  }));
  expect(screen.getByText("Soportado · en pruebas")).toBeInTheDocument();
});
