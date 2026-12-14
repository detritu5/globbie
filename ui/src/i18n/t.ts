import es from "./es.json";

const strings = es as Record<string, string>;

/** Texto de la interfaz. Falta la clave: lanza en desarrollo y en pruebas; en producción devuelve la clave. */
export function t(key: string, vars?: Record<string, string | number>): string {
  const raw = strings[key];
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
