import { render, screen, waitFor, act } from "@testing-library/react";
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
