import type { RestoreOutcome } from "../api";
import { restoreClean } from "./store";

const clean: RestoreOutcome = {
  restored: ["com.facebook.appmanager"],
  failed: [],
  postcheck: { problems: [] },
  stopped: null,
};

test("restoreClean: sin parada, sin fallos y con la comprobación limpia", () => {
  expect(restoreClean(clean)).toBe(true);
  // Un paquete que no volvió deja el móvil a medias aunque la comprobación salga limpia.
  expect(restoreClean({ ...clean, failed: [["com.samsung.android.ardrawing", "no volvió"]] })).toBe(false);
  expect(restoreClean({ ...clean, postcheck: null })).toBe(false);
  expect(restoreClean({ ...clean, postcheck: { problems: [{ kind: "system_ui_down" }] } })).toBe(false);
  expect(restoreClean({ ...clean, stopped: { kind: "device_lost" } })).toBe(false);
});
