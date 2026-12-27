import type { RestoreOutcome } from "../api";
import { plural, t } from "../i18n/t";
import { restoreClean } from "../state/store";
import { Problems } from "./RedAlertPanel";

/** Estado de la restauración en pantalla. */
export type Restore =
  | { kind: "idle" }
  | { kind: "working" }
  | { kind: "done"; outcome: RestoreOutcome }
  | { kind: "error"; message: string };

/**
 * Resultado de la última restauración. `alerted`: el panel de la parada está a la vista y ya
 * muestra «Restaurando…» y los problemas, así que aquí no se repiten.
 */
export default function RestoreResult({ restore, alerted }: { restore: Restore; alerted: boolean }) {
  if (restore.kind === "working") return alerted ? null : <p className="muted">{t("debloat.restoring")}</p>;
  if (restore.kind === "error") return <p role="alert" className="debloat-warn">{restore.message}</p>;
  if (restore.kind !== "done") return null;
  const o = restore.outcome;
  const stop = o.stopped;
  return (
    <div role="status" className="restore-result">
      <p>{plural("debloat.restored", o.restored.length)}</p>
      {o.failed.length > 0 && (
        <p>{t("debloat.restore_failed_items", { packages: o.failed.map(([p]) => p).join(", ") })}</p>
      )}
      {!alerted && stop?.kind === "red_alert" && (
        <>
          <p>
            <strong>{t("debloat.alert_no_reboot")}</strong>
          </p>
          <Problems problems={stop.detail.problems} />
        </>
      )}
      {!alerted && stop?.kind === "journal_failed" && <p>{t("debloat.journal_failed")}</p>}
      {restoreClean(o) && <p>{t("debloat.restore_ok")}</p>}
    </div>
  );
}
