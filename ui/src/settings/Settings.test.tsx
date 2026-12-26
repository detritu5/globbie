import { render, screen, fireEvent, waitFor, act } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import App from "../App";
import Settings from "./Settings";
import * as api from "../api";
import { DEFAULT_PREFERENCES, useStore, initialState } from "../state/store";

vi.mock("../api");

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
  vi.mocked(api.setLevel).mockResolvedValue(undefined);
  vi.mocked(api.setPreferences).mockResolvedValue(undefined);
});

function openSection(name: string) {
  fireEvent.click(screen.getByRole("button", { name }));
}

test("el perfil de usuario está en Ajustes y cambiar de nivel lo guarda", async () => {
  render(<Settings />);
  expect(screen.getByRole("heading", { name: "Perfil de usuario" })).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: "Novato" })).toBeChecked();
  fireEvent.click(screen.getByRole("radio", { name: "Avanzado" }));
  expect(api.setLevel).toHaveBeenCalledWith("avanzado");
  expect(useStore.getState().level).toBe("avanzado");
  expect(screen.getByRole("radio", { name: "Avanzado" })).toBeChecked();
});

test("si guardar el nivel falla, se mantiene el nivel y se muestra el error", async () => {
  vi.mocked(api.setLevel).mockRejectedValueOnce(new Error("sin permisos"));
  render(<Settings />);
  fireEvent.click(screen.getByRole("radio", { name: "Intermedio" }));
  await waitFor(() =>
    expect(useStore.getState().error).toBe("No se pudo guardar el nivel: sin permisos"),
  );
  expect(useStore.getState().level).toBe("intermedio");
});

test("elegir un tema lo aplica y guarda todas las preferencias", () => {
  render(<Settings />);
  openSection("Tema");
  expect(screen.getByRole("radio", { name: "Tinta" })).toBeChecked();
  fireEvent.click(screen.getByRole("radio", { name: "Viñeta" }));
  expect(useStore.getState().preferences.theme).toBe("vineta");
  expect(api.setPreferences).toHaveBeenCalledWith({ ...DEFAULT_PREFERENCES, theme: "vineta" });
});

test("el tema Recreativa se puede elegir y se guarda", () => {
  render(<Settings />);
  openSection("Tema");
  expect(screen.getAllByRole("radio")).toHaveLength(5);
  fireEvent.click(screen.getByRole("radio", { name: "Recreativa" }));
  expect(useStore.getState().preferences.theme).toBe("recreativa");
  expect(api.setPreferences).toHaveBeenCalledWith({ ...DEFAULT_PREFERENCES, theme: "recreativa" });
});

test("el tema Grok se puede elegir y se guarda", () => {
  render(<Settings />);
  openSection("Tema");
  const radios = screen.getAllByRole("radio");
  expect(radios).toHaveLength(5);
  expect(radios[4]).toHaveAccessibleName("Grok");
  fireEvent.click(screen.getByRole("radio", { name: "Grok" }));
  expect(useStore.getState().preferences.theme).toBe("grok");
  expect(api.setPreferences).toHaveBeenCalledWith({ ...DEFAULT_PREFERENCES, theme: "grok" });
});

test("si guardar las preferencias falla, el cambio sigue y se avisa", async () => {
  vi.mocked(api.setPreferences).mockRejectedValueOnce(new Error("disco lleno"));
  render(<Settings />);
  openSection("Tema");
  fireEvent.click(screen.getByRole("radio", { name: "Globo" }));
  await waitFor(() => expect(useStore.getState().error).toMatch(/disco lleno/));
  expect(useStore.getState().preferences.theme).toBe("globo");
});

test("la fuente y el tamaño del texto se eligen en Accesibilidad", () => {
  render(<Settings />);
  openSection("Accesibilidad");
  fireEvent.click(screen.getByRole("radio", { name: "Lectura fácil" }));
  expect(useStore.getState().preferences.font).toBe("legible");
  fireEvent.click(screen.getByRole("radio", { name: "Muy grande" }));
  expect(api.setPreferences).toHaveBeenLastCalledWith({
    ...DEFAULT_PREFERENCES,
    font: "legible",
    text_size: "larger",
  });
});

test("Volver cierra los ajustes", () => {
  useStore.getState().setSettingsOpen(true);
  render(<Settings />);
  openSection("Volver");
  expect(useStore.getState().settingsOpen).toBe(false);
});

describe("en la app", () => {
  beforeEach(() => {
    vi.mocked(api.toolchainStatus).mockReturnValue(new Promise(() => {}));
    vi.mocked(api.onInstallProgress).mockResolvedValue(vi.fn());
    vi.mocked(api.onConsoleLine).mockResolvedValue(vi.fn());
  });

  test("las preferencias guardadas se aplican al arrancar", async () => {
    vi.mocked(api.getSettings).mockResolvedValue({
      level: "novato",
      sdk_license_sha256: null,
      theme: "globo",
      language: "en",
      font: "system",
      text_size: "large",
    });
    render(<App />);
    const root = document.documentElement;
    await waitFor(() => expect(root.dataset.theme).toBe("globo"));
    expect(root.dataset.font).toBe("system");
    expect(root.style.getPropertyValue("--text-scale")).toBe("1.15");
    expect(root.lang).toBe("en");
    expect(screen.getByRole("heading", { name: "Prepare the PC" })).toBeInTheDocument();
  });

  test("un archivo de ajustes antiguo arranca con Tinta y el idioma de Windows", async () => {
    vi.mocked(api.getSettings).mockResolvedValue({ level: "avanzado", sdk_license_sha256: null });
    render(<App />);
    await waitFor(() => expect(useStore.getState().level).toBe("avanzado"));
    expect(document.documentElement.dataset.theme).toBe("tinta");
    expect(document.documentElement.lang).toBe("es");
    expect(screen.getByRole("heading", { name: "Preparar el PC" })).toBeInTheDocument();
  });

  test("cambiar el idioma en Ajustes traduce la app al momento", async () => {
    vi.mocked(api.getSettings).mockResolvedValue({ level: "novato", sdk_license_sha256: null });
    render(<App />);
    await waitFor(() => expect(api.getSettings).toHaveBeenCalled());
    fireEvent.click(screen.getByRole("button", { name: "Ajustes" }));
    expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toBeInTheDocument();
    openSection("Idioma");
    fireEvent.click(screen.getByRole("radio", { name: "English" }));
    expect(screen.getByRole("heading", { level: 2, name: "Settings" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Back" })).toBeInTheDocument();
    expect(screen.getByText(/still only in Spanish/i)).toBeInTheDocument();
    expect(screen.getByText(/phone should stay in Spanish/i)).toBeInTheDocument();
    // «Igual que Windows» vuelve al español (el Windows de las pruebas está en español).
    fireEvent.click(screen.getByRole("radio", { name: "Same as Windows" }));
    expect(screen.getByRole("heading", { level: 2, name: "Ajustes" })).toBeInTheDocument();
    expect(api.setPreferences).toHaveBeenLastCalledWith({ ...DEFAULT_PREFERENCES, language: null });
    act(() => useStore.getState().setSettingsOpen(false));
    expect(screen.getByRole("heading", { level: 2, name: "Preparar el PC" })).toBeInTheDocument();
  });
});
