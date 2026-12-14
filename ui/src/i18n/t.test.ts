import { plural } from "./t";

test("plural elige _one o _other y pasa n y el resto de variables", () => {
  expect(plural("debloat.restored", 1)).toBe("Restaurado 1 cambio.");
  expect(plural("debloat.restored", 0)).toBe("Restaurados 0 cambios.");
  expect(plural("problem.new_crash", 3, { process: "system_server", count: 3 })).toBe(
    "system_server se ha cerrado de golpe 3 veces después de los cambios.",
  );
});
