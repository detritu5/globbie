import type { Language } from "../api";
import en from "./en.json";
import es from "./es.json";

const DICTS: Record<Language, Record<string, string>> = { es, en };

export const LANGUAGES: Language[] = ["es", "en"];

let current: Language = "es";

/** Idioma de los textos desde ahora. Quien llama vuelve a pintar la interfaz. */
export function setLanguage(lang: Language) {
  current = lang;
  if (typeof document !== "undefined") document.documentElement.lang = lang;
}

export function getLanguage(): Language {
  return current;
}

/**
 * Idioma de Windows si la app lo tiene. Catalán, gallego y euskera van a español; cualquier
 * otro idioma, a inglés.
 */
export function systemLanguage(tag: string = typeof navigator === "undefined" ? "" : navigator.language): Language {
  const base = tag.toLowerCase().split(/[-_]/)[0];
  return ["es", "ca", "gl", "eu"].includes(base) ? "es" : "en";
}

/**
 * Texto de la interfaz en el idioma actual (si falta, el español). Falta también en español:
 * lanza en desarrollo y en pruebas; en producción devuelve la clave.
 */
export function t(key: string, vars?: Record<string, string | number>): string {
  const raw = DICTS[current][key] ?? DICTS.es[key];
  if (raw === undefined) {
    if (import.meta.env.DEV || import.meta.env.MODE === "test") {
      throw new Error(`Falta la clave de traducción: ${key}`);
    }
    return key;
  }
  if (!vars) return raw;
  return raw.replace(/\{(\w+)\}/g, (m, name) => (name in vars ? String(vars[name]) : m));
}

/** Texto con plural: `<key>_one` si `n` es 1, si no `<key>_other`. Recibe `{n}` y el resto de `vars`. */
export function plural(key: string, n: number, vars: Record<string, string | number> = {}): string {
  return t(`${key}_${n === 1 ? "one" : "other"}`, { n, ...vars });
}
