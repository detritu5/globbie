import en from "./en.json";
import es from "./es.json";
import { getLanguage, plural, setLanguage, systemLanguage, t } from "./t";

test("plural elige _one o _other y pasa n y el resto de variables", () => {
  expect(plural("debloat.restored", 1)).toBe("Restaurado 1 cambio.");
  expect(plural("debloat.restored", 0)).toBe("Restaurados 0 cambios.");
  expect(plural("problem.new_crash", 3, { process: "system_server", count: 3 })).toBe(
    "system_server se ha cerrado de golpe 3 veces después de los cambios.",
  );
});

const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

test("inglés y español tienen las mismas claves y las mismas variables en cada texto", () => {
  const esDict: Record<string, string> = es;
  const enDict: Record<string, string> = en;
  expect(Object.keys(enDict).sort()).toEqual(Object.keys(esDict).sort());
  for (const key of Object.keys(esDict)) {
    expect([key, placeholders(enDict[key])]).toEqual([key, placeholders(esDict[key])]);
    expect(enDict[key].trim()).not.toBe("");
  }
});

test("el idioma de Windows decide el idioma por defecto", () => {
  expect(systemLanguage("es-ES")).toBe("es");
  expect(systemLanguage("es-419")).toBe("es");
  expect(systemLanguage("ca")).toBe("es");
  expect(systemLanguage("eu-ES")).toBe("es");
  expect(systemLanguage("en-GB")).toBe("en");
  expect(systemLanguage("fr-FR")).toBe("en");
  expect(systemLanguage("")).toBe("en");
});

test("setLanguage cambia los textos y el idioma del documento", () => {
  setLanguage("en");
  expect(getLanguage()).toBe("en");
  expect(document.documentElement.lang).toBe("en");
  expect(t("settings.link")).toBe("Settings");
  expect(t("level.avanzado")).toBe("Advanced");
  setLanguage("es");
  expect(t("settings.link")).toBe("Ajustes");
});
