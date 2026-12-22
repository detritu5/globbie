import { render, screen, fireEvent, within, act, waitFor } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import Sidebar from "./Sidebar";
import { useStore, initialState } from "../state/store";
import * as api from "../api";

vi.mock("../api");

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
});

test("antes de la copia los pasos 4 a 9 están bloqueados", () => {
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
    expect(within(item).getByText("Después de la copia")).toBeInTheDocument();
  }
  expect(screen.getByText("Preparar el PC").closest("li")).toHaveAttribute("data-status", "active");
  expect(screen.getByText("Conectar el móvil").closest("li")).toHaveAttribute("data-status", "todo");
  expect(screen.getByText("Copia de seguridad").closest("li")).toHaveAttribute("data-status", "todo");
});

test("la ficha del móvil refleja el perfil", () => {
  render(<Sidebar />);
  expect(screen.getByText("Sin móvil conectado")).toBeInTheDocument();
  act(() => useStore.setState({
    device: {
      serial: "10AD5Z1", brand: "x", profile_name: null, model: "V2307A", market_name: null, rom_version: "OriginOS 7", android_release: "16",
      soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0,
      untouchable_present: 0, profile_match: { kind: "supported", profile_id: "p", tested: false },
      writes_allowed: false, installer_step: true,
    },
  }));
  expect(screen.getByText("Soportado · en pruebas")).toBeInTheDocument();
});

test("la barra lateral marca el paso 5 como 'No hace falta' en Samsung", () => {
  render(<Sidebar />);
  act(() =>
    useStore.getState().continueAfterBackup({
      serial: "R5CT123", brand: "x", profile_name: null, model: "SM-A576B", market_name: "Galaxy A57", rom_version: "One UI 8", android_release: "16",
      soc: "media_tek", package_count: 400, disabled_count: 3, third_party_count: 20,
      untouchable_present: 44, profile_match: { kind: "supported", profile_id: "samsung-oneui", tested: false },
      writes_allowed: true, installer_step: false,
    }),
  );
  const installer = screen.getByText("Quitar bloqueo del instalador").closest("li")!;
  expect(installer).toHaveAttribute("data-status", "skipped");
  expect(within(installer).getByText("No hace falta en este móvil")).toBeInTheDocument();
  expect(within(installer).queryByText("Próximamente")).not.toBeInTheDocument();
  expect(screen.getByText("Instalar apps").closest("li")).toHaveAttribute("data-status", "active");
  for (const label of ["Limpieza", "Notificaciones", "Ajustes en el móvil"]) {
    expect(screen.getByText(label).closest("li")).toHaveAttribute("data-status", "todo");
  }
});

test("sidebar_shows_steps_4_to_8_enabled", () => {
  act(() =>
    useStore.getState().continueAfterBackup({
      serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
      soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0,
      untouchable_present: 0, profile_match: { kind: "supported", profile_id: "p", tested: true },
      writes_allowed: true, installer_step: true,
    }),
  );
  render(<Sidebar />);
  expect(screen.getByText("Instalar apps").closest("li")).toHaveAttribute("data-status", "active");
  for (const label of ["Quitar bloqueo del instalador", "Limpieza", "Notificaciones", "Ajustes en el móvil", "Informe final"]) {
    const li = screen.getByText(label).closest("li")!;
    expect(li).toHaveAttribute("data-status", "todo");
    expect(within(li).queryByText("Después de la copia")).not.toBeInTheDocument();
    expect(within(li).queryByText("Próximamente")).not.toBeInTheDocument();
  }
  // Reanudar un móvil con el paso 8 hecho se refleja en la barra.
  act(() =>
    useStore.getState().applyProgress({
      steps: { install_apps: "done", installer_bypass: "done", notifications: "done", phone_settings: "done" },
      guides_done: [],
      keyboard_chosen: false,
      manual_installed: [],
      forced_steps: [],
      updated: "",
    }),
  );
  expect(screen.getByText("Instalar apps").closest("li")).toHaveAttribute("data-status", "done");
  expect(screen.getByText("Limpieza").closest("li")).toHaveAttribute("data-status", "active");
  expect(screen.getByText("Ajustes en el móvil").closest("li")).toHaveAttribute("data-status", "done");
});

test("el enlace a Restaurar e historial se activa en cuanto hay copia y abre el historial", () => {
  render(<Sidebar />);
  const link = screen.getByRole("button", { name: "Restaurar e historial" });
  expect(link).toBeDisabled();
  expect(screen.queryByText(/Restaurar e historial · Próximamente/)).not.toBeInTheDocument();
  act(() => useStore.getState().completeBackup());
  expect(link).toBeEnabled();
  fireEvent.click(link);
  expect(useStore.getState().historyOpen).toBe(true);
});

test("el enlace al historial se bloquea mientras hay cambios en marcha", () => {
  act(() => useStore.getState().completeBackup());
  render(<Sidebar />);
  const link = screen.getByRole("button", { name: "Restaurar e historial" });
  expect(link).toBeEnabled();
  act(() => useStore.getState().setWriting(true));
  expect(link).toBeDisabled();
  expect(link).toHaveAttribute("title", "Espera a que terminen los cambios en marcha.");
  act(() => useStore.getState().setWriting(false));
  expect(link).toBeEnabled();
});

test("tras la copia se abre a mano cualquier paso del 4 en adelante, sin seguir el orden", () => {
  act(() =>
    useStore.getState().continueAfterBackup({
      serial: "10AD5Z2", brand: "x", profile_name: null, model: "V2507A", market_name: null, rom_version: null, android_release: "16",
      soc: "media_tek", package_count: 1, disabled_count: 0, third_party_count: 0,
      untouchable_present: 0, profile_match: { kind: "supported", profile_id: "p", tested: true },
      writes_allowed: true, installer_step: true,
    }),
  );
  act(() =>
    useStore.getState().applyProgress({
      steps: { install_apps: "done", installer_bypass: "done" },
      guides_done: [], keyboard_chosen: false, manual_installed: [], forced_steps: [], updated: "",
    }),
  );
  render(<Sidebar />);
  expect(screen.getByText("Limpieza").closest("li")).toHaveAttribute("aria-current", "step");
  // Los pasos de antes de la copia no se abren; el resto sí, hechos o pendientes.
  expect(screen.queryByRole("button", { name: "Copia de seguridad" })).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Quitar bloqueo del instalador" })).toBeInTheDocument();

  // Saltar al 7 con la limpieza sin terminar: la limpieza queda pendiente, no se pierde.
  fireEvent.click(screen.getByRole("button", { name: "Notificaciones" }));
  expect(useStore.getState().step).toBe("notifications");
  expect(useStore.getState().stepStatus.notifications).toBe("active");
  expect(useStore.getState().stepStatus.debloat).toBe("todo");
  expect(screen.getByRole("button", { name: "Limpieza" })).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Instalar apps" }));
  expect(useStore.getState().step).toBe("install_apps");
  expect(screen.getByText("Instalar apps").closest("li")).toHaveAttribute("aria-current", "step");

  fireEvent.click(screen.getByRole("button", { name: "Limpieza" }));
  expect(useStore.getState().step).toBe("debloat");

  // Con cambios en marcha no se cambia de pantalla.
  act(() => useStore.getState().setWriting(true));
  expect(screen.queryByRole("button", { name: "Instalar apps" })).not.toBeInTheDocument();
});

test("tras la copia la tarjeta del móvil abre la ficha completa y se cierra con Escape", async () => {
  vi.mocked(api.phoneInfo).mockResolvedValue([
    {
      id: "security",
      title: "Seguridad y arranque",
      rows: [{ label: "Bootloader", value: "Bloqueado" }],
    },
  ]);
  act(() =>
    useStore.getState().setDevice({
      serial: "10AD5Z2", brand: "vivo", profile_name: "Vivo · OriginOS 7", model: "V2602A", market_name: null,
      rom_version: null, android_release: "17", soc: "media_tek", package_count: 1, disabled_count: 0,
      third_party_count: 0, untouchable_present: 0, profile_match: { kind: "supported", profile_id: "p", tested: true },
      writes_allowed: true, installer_step: true,
    }),
  );
  render(<Sidebar />);
  fireEvent.click(screen.getByRole("button", { name: "Ficha completa" }));
  const dialog = screen.getByRole("dialog", { name: "Ficha del móvil" });
  expect(await within(dialog).findByText("Seguridad y arranque")).toBeInTheDocument();
  expect(within(dialog).getByText("Bloqueado")).toBeInTheDocument();
  fireEvent.keyDown(window, { key: "Escape" });
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
});

test("el botón Ajustes abre la pantalla de ajustes y se bloquea con cambios en marcha", () => {
  render(<Sidebar />);
  const link = screen.getByRole("button", { name: "Ajustes" });
  expect(link).toBeEnabled();
  fireEvent.click(link);
  expect(useStore.getState().settingsOpen).toBe(true);
  expect(link).toHaveAttribute("aria-current", "page");
  // Abrir el historial cierra los ajustes.
  act(() => useStore.getState().completeBackup());
  fireEvent.click(screen.getByRole("button", { name: "Restaurar e historial" }));
  expect(useStore.getState().settingsOpen).toBe(false);
  act(() => useStore.getState().setWriting(true));
  expect(link).toBeDisabled();
  expect(link).toHaveAttribute("title", "Espera a que terminen los cambios en marcha.");
});

test("el nivel ya no se elige en la barra lateral", () => {
  render(<Sidebar />);
  expect(screen.queryByRole("radio")).not.toBeInTheDocument();
});

test("la tarjeta del móvil muestra la batería y avisa si baja del 30% sin cargar", async () => {
  vi.mocked(api.batteryStatus).mockResolvedValue({ level: 22, charging: false });
  act(() => useStore.getState().setDevice({ serial: "10AD5Z2", model: "V2602A" }));
  render(<Sidebar />);
  expect(await screen.findByText("22%")).toBeInTheDocument();
  expect(screen.getByRole("status")).toHaveTextContent(/Batería baja \(22%\)/);
  expect(screen.getByText(/Versión v0\.1\.0/)).toBeInTheDocument();
});

test("versión para testers: solo los pasos 1 a 3, su nombre y sin historial", () => {
  useStore.setState({ edition: "testers" });
  render(<Sidebar />);
  expect(screen.getByRole("heading", { name: "Globbie Testers" })).toBeInTheDocument();
  const steps = within(screen.getByRole("navigation", { name: "Pasos" })).getAllByRole("listitem");
  expect(steps.map((li) => li.textContent)).toEqual([
    "1Preparar el PC",
    "2Conectar el móvil",
    "3Copia de seguridad",
  ]);
  for (const label of ["Instalar apps", "Limpieza", "Informe final"]) {
    expect(screen.queryByText(label)).not.toBeInTheDocument();
  }
  expect(screen.queryByRole("button", { name: "Restaurar e historial" })).not.toBeInTheDocument();
  // Ajustes (tema, idioma, letra) sigue a mano.
  expect(screen.getByRole("button", { name: "Ajustes" })).toBeInTheDocument();
});
