import { vi } from "vitest";
import * as api from "../api";
import { lostMessage, runRestore } from "./restore";
import { initialState, useStore, type LastStop } from "./store";

vi.mock("../api", async (orig) => ({ ...(await orig<typeof api>()), restoreChanges: vi.fn(), history: vi.fn() }));

const view = (alert: number | null): api.HistoryView => ({ items: [], tweaks: [], skipped_lines: 0, alert });

const texts = { lostStopped: "perdido a mitad", lost: "perdido" };
const red: LastStop = {
  serial: "R5CT123",
  stop: { kind: "red_alert", detail: { problems: [{ kind: "system_ui_down" }] } },
  lastBatch: 4,
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.history).mockResolvedValue(view(null));
  useStore.setState({ ...initialState(), device: { serial: "R5CT123", model: "SM-A576B" }, lastStop: red });
});

test("lostMessage: móvil perdido, otro móvil o nada", () => {
  expect(lostMessage({ kind: "device_lost" }, "perdido")).toBe("perdido");
  expect(lostMessage({ kind: "wrong_device" }, "perdido")).toBe(
    "El móvil conectado no es el de la copia de seguridad. Globbie se ha parado sin tocarlo. Conecta el móvil de la copia.",
  );
  expect(lostMessage(null, "perdido")).toBeUndefined();
  expect(lostMessage({ kind: "journal_failed", detail: "x" }, "perdido")).toBeUndefined();
});

test("runRestore: una restauración limpia resuelve la parada", async () => {
  const outcome: api.RestoreOutcome = { restored: ["a"], failed: [], postcheck: { problems: [] }, stopped: null };
  vi.mocked(api.restoreChanges).mockResolvedValue(outcome);
  const p = runRestore({ kind: "all" }, texts);
  expect(useStore.getState().writing).toBe(true);
  expect(await p).toEqual({ kind: "done", outcome });
  expect(useStore.getState().writing).toBe(false);
  expect(useStore.getState().lastStop).toBeNull();
});

test("runRestore: si el PC sigue viendo una alerta sin resolver, la parada se queda", async () => {
  const outcome: api.RestoreOutcome = { restored: ["a"], failed: [], postcheck: { problems: [] }, stopped: null };
  vi.mocked(api.restoreChanges).mockResolvedValue(outcome);
  // Se restauró el último lote, pero quedan lotes de antes de la alerta sin restaurar.
  vi.mocked(api.history).mockResolvedValue(view(2));
  await runRestore({ kind: "batch", detail: 4 }, texts);
  expect(api.history).toHaveBeenCalled();
  expect(useStore.getState().lastStop).toEqual({ ...red, lastBatch: 2 });
});

test("runRestore: sin parada guardada, una alerta del PC la vuelve a poner", async () => {
  useStore.setState({ lastStop: null });
  vi.mocked(api.restoreChanges).mockResolvedValue({ restored: ["a"], failed: [], postcheck: { problems: [] }, stopped: null });
  vi.mocked(api.history).mockResolvedValue(view(3));
  await runRestore({ kind: "all" }, texts);
  expect(useStore.getState().lastStop).toEqual({
    serial: "R5CT123",
    stop: { kind: "red_alert", detail: { problems: [] } },
    lastBatch: 3,
  });
  // Con una alerta abierta no se empieza de nuevo.
  expect(useStore.getState().step).not.toBe("install_apps");
});

test("runRestore: sin poder leer el historial no se da la parada por resuelta", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({ restored: ["a"], failed: [], postcheck: { problems: [] }, stopped: null });
  vi.mocked(api.history).mockRejectedValue("disco roto");
  await runRestore({ kind: "batch", detail: 4 }, texts);
  expect(useStore.getState().lastStop).toEqual(red);
});

test("runRestore: otra alerta la sustituye y conserva el lote", async () => {
  const stop: api.StopReason = { kind: "red_alert", detail: { problems: [{ kind: "device_lost" }] } };
  vi.mocked(api.restoreChanges).mockResolvedValue({ restored: [], failed: [], postcheck: null, stopped: stop });
  await runRestore({ kind: "batch", detail: 4 }, texts, 9);
  expect(useStore.getState().lastStop).toEqual({ serial: "R5CT123", stop, lastBatch: 4 });
});

test("runRestore: perder el móvil deja la parada y lo dice", async () => {
  vi.mocked(api.restoreChanges).mockResolvedValue({
    restored: [], failed: [], postcheck: null, stopped: { kind: "device_lost" },
  });
  expect(await runRestore({ kind: "all" }, texts)).toEqual({ kind: "lost", message: "perdido a mitad" });
  vi.mocked(api.restoreChanges).mockRejectedValue(`${api.DEVICE_LOST_PREFIX}. Vuelve a conectarlo.`);
  expect(await runRestore({ kind: "all" }, texts)).toEqual({ kind: "lost", message: "perdido" });
  expect(useStore.getState().lastStop).toEqual(red);
});

test("runRestore: errores conocidos con su aviso", async () => {
  vi.mocked(api.restoreChanges).mockRejectedValueOnce(api.NOTHING_TO_RESTORE_ERROR);
  expect(await runRestore({ kind: "all" }, texts)).toEqual({ kind: "error", message: "No hay cambios que restaurar." });
  vi.mocked(api.restoreChanges).mockRejectedValueOnce(api.BUSY_ERROR);
  expect(await runRestore({ kind: "all" }, texts)).toEqual({
    kind: "error",
    message: "Ya hay cambios en marcha. Espera a que terminen.",
  });
  vi.mocked(api.restoreChanges).mockRejectedValueOnce("disco lleno");
  expect(await runRestore({ kind: "all" }, texts)).toEqual({
    kind: "error",
    message: "No se ha podido restaurar: disco lleno",
  });
});
