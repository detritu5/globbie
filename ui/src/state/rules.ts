import type { ManualRules, NotifPlan } from "../api";

/**
 * Apps de las «4 reglas manuales»: las del diario, más las que ya estaban en Doze (sin diario).
 * La usan el paso 7 (que las enseña) y el paso 8 (que repite la guía por cada una).
 */
export function mergeRules(fromJournal: ManualRules[], plan: NotifPlan): ManualRules[] {
  const nameOfRow = new Map(plan.rows.map((r) => [r.package, r.name]));
  const seen = new Set<string>();
  const out: ManualRules[] = [];
  const add = (pkg: string, name: string | null) => {
    if (seen.has(pkg)) return;
    seen.add(pkg);
    out.push({ package: pkg, name: name ?? nameOfRow.get(pkg) ?? null });
  };
  for (const r of fromJournal) add(r.package, r.name);
  for (const r of plan.rows) if (r.done) add(r.package, r.name);
  return out;
}
