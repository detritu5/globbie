// Ayudas para los pasos 5 y 7: casar los resultados con las filas y escribirlos en español.
import type { Level, Tweak, TweakOutcome, TweakResult } from "../api";
import { t } from "../i18n/t";

/** Mismo ajuste: igual tipo y mismos datos (el orden de las claves no cuenta). */
export function sameTweak(a: Tweak, b: Tweak): boolean {
  if (a.kind !== b.kind) return false;
  // `firewall` no lleva datos.
  const x = ("detail" in a ? a.detail : {}) as Record<string, string>;
  const y = ("detail" in b ? b.detail : {}) as Record<string, string>;
  const keys = new Set([...Object.keys(x), ...Object.keys(y)]);
  return [...keys].every((k) => x[k] === y[k]);
}

/**
 * Los resultados no vienen en el orden de la petición: se busca por valor, nunca por posición.
 */
export function resultFor(outcome: TweakOutcome | null | undefined, tweak: Tweak): TweakResult | undefined {
  return outcome?.results.find(([tw]) => sameTweak(tw, tweak))?.[1];
}

export function tweakResultText(r: TweakResult | undefined, level: Level): string {
  if (!r) return t("tweak.result.missing");
  switch (r.kind) {
    case "rejected":
      return `${t("tweak.result.rejected")}: ${t(`rejection.${r.detail}`)}`;
    case "failed":
      return level === "novato" ? t("tweak.result.failed") : `${t("tweak.result.failed")}: ${r.detail}`;
    default:
      return t(`tweak.result.${r.kind}`);
  }
}
