import type { ManualRules, NotifPlan } from "../api";
import { appName } from "./appNames";

/**
 * Apps de las «4 reglas manuales»: las del diario, más las que ya estaban en Doze (sin diario).
 * La usan el paso 7 (que las enseña) y el paso 8 (que repite la guía por cada una).
 */
export function mergeRules(fromJournal: ManualRules[], plan: NotifPlan): ManualRules[] {
  const nameOfRow = new Map(
    [...plan.rows, ...plan.user_apps, ...plan.system_apps].map((r) => [r.package, r.name]),
  );
  const seen = new Set<string>();
  const out: ManualRules[] = [];
  const add = (pkg: string, name: string | null) => {
    if (seen.has(pkg)) return;
    seen.add(pkg);
    // El núcleo pone el paquete como nombre cuando no conoce la app: ahí se busca uno mejor.
    const known = name && name !== pkg ? name : nameOfRow.get(pkg);
    out.push({ package: pkg, name: appName(pkg, known) });
  };
  for (const r of fromJournal) add(r.package, r.name);
  for (const r of plan.rows) if (r.done) add(r.package, r.name);
  return out;
}
