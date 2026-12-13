import type { Level, Problem, RestoreTarget } from "../api";
import { t } from "../i18n/t";
import type { AlertStop } from "../state/store";
import ExportLogsButton from "./ExportLogsButton";

/** Clave con plural: `<key>_one` o `<key>_other`. */
const plural = (key: string, n: number, vars: Record<string, string | number> = {}) =>
  t(`${key}_${n === 1 ? "one" : "other"}`, { n, ...vars });

export function problemText(p: Problem): string {
  switch (p.kind) {
    case "vital_missing":
    case "vital_disabled":
    case "keyboard_invalid":
      return t(`problem.${p.kind}`, { pkg: p.detail });
    case "new_crash":
      return plural("problem.new_crash", p.detail.count, {
        process: p.detail.process,
        count: p.detail.count,
      });
    case "system_ui_down":
    case "device_lost":
      return t(`problem.${p.kind}`);
  }
}

export function Problems({ problems }: { problems: Problem[] }) {
  return (
    <ul className="problems">
      {problems.map((p, i) => (
        <li key={i}>{problemText(p)}</li>
      ))}
    </ul>
  );
}

/** «Restaurar el último lote» (si hay lote) y «Restaurar todo», sin confirmación: es una urgencia. */
export function RestoreButtons({
  lastBatch,
  working,
  onRestore,
}: {
  lastBatch?: number;
  working: boolean;
  onRestore: (target: RestoreTarget) => void;
}) {
  return (
    <div className="restore-actions">
      {lastBatch !== undefined && (
        <button
          type="button"
          className="primary"
          disabled={working}
          onClick={() => onRestore({ kind: "batch", detail: lastBatch })}
        >
          {t("debloat.restore_batch")}
        </button>
      )}
      <button type="button" disabled={working} onClick={() => onRestore({ kind: "all" })}>
        {t("debloat.restore_all")}
      </button>
      {working && <p className="muted">{t("debloat.restoring")}</p>}
    </div>
  );
}

/**
 * Alerta roja (paso 6 y «Restaurar e historial»): se ha parado todo. Nunca ofrece reiniciar;
 * solo «No reinicies», los problemas, restaurar el último lote o todo, y exportar los registros.
 */
export default function RedAlertPanel({
  problems,
  lastBatch,
  working,
  onRestore,
}: {
  problems: Problem[];
  lastBatch?: number;
  working: boolean;
  onRestore: (target: RestoreTarget) => void;
}) {
  return (
    <div role="alert" className="red-alert">
      <h3>{t("debloat.alert_title")}</h3>
      <p>
        <strong>{t("debloat.alert_no_reboot")}</strong>
      </p>
      <Problems problems={problems} />
      <p>{t("debloat.alert_hint")}</p>
      <RestoreButtons lastBatch={lastBatch} working={working} onRestore={onRestore} />
      <ExportLogsButton />
    </div>
  );
}

/** El panel de la parada: alerta roja o fallo del historial, los dos con «Restaurar». */
export function StopPanel({
  stop,
  level,
  lastBatch,
  working,
  onRestore,
}: {
  stop: AlertStop;
  level: Level;
  lastBatch?: number;
  working: boolean;
  onRestore: (target: RestoreTarget) => void;
}) {
  if (stop.kind === "red_alert") {
    return (
      <RedAlertPanel problems={stop.detail.problems} lastBatch={lastBatch} working={working} onRestore={onRestore} />
    );
  }
  return (
    <div role="alert" className="stop-panel">
      <p>
        <strong>{t("debloat.journal_failed")}</strong>
      </p>
      {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: stop.detail })}</p>}
      <RestoreButtons working={working} onRestore={onRestore} />
      <ExportLogsButton />
    </div>
  );
}
