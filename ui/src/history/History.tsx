import { useEffect, useRef, useState } from "react";
import {
  BUSY_ERROR,
  DEVICE_LOST_PREFIX,
  history,
  NOTHING_TO_RESTORE_ERROR,
  restoreChanges,
  type HistoryItem,
  type HistoryView,
  type RestoreOutcome,
  type RestoreTarget,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { isAlertStop, restoreClean, useStore } from "../state/store";

type Phase =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "lost"; message: string }
  | { kind: "ready"; view: HistoryView };

type Restore =
  | { kind: "idle" }
  | { kind: "confirm_all" }
  | { kind: "working" }
  | { kind: "done"; outcome: RestoreOutcome }
  | { kind: "error"; message: string };

/** Clave con plural: `<key>_one` o `<key>_other`. */
const plural = (key: string, n: number, vars: Record<string, string | number> = {}) =>
  t(`${key}_${n === 1 ? "one" : "other"}`, { n, ...vars });

const nameOf = (it: HistoryItem) => it.entry.name ?? it.entry.package;

/** Restaurar puede actuar: pendiente, hecho o fallido, y todavía sin restaurar. */
const restorable = (it: HistoryItem) => !it.restored && it.entry.status.kind !== "protected";

function statusText(it: HistoryItem): string {
  if (it.restored) return t("history.status.restored");
  const s = it.entry.status;
  switch (s.kind) {
    case "pending":
    case "protected":
    case "failed":
      return t(`history.status.${s.kind}`);
    case "done":
      if (s.detail.fallback) return t("history.status.disabled_fallback");
      return t(it.entry.action === "uninstall" ? "history.status.uninstalled" : "history.status.disabled");
  }
}

/** Fecha y hora local; si la marca no se puede leer, tal cual. */
function localTime(ts: string): string {
  const d = new Date(ts);
  if (Number.isNaN(d.getTime())) return ts;
  return d.toLocaleString("es-ES", { dateStyle: "short", timeStyle: "short" });
}

/** Lotes de más reciente a más antiguo; dentro de cada lote, en el orden en que se hicieron. */
function batches(items: HistoryItem[]): [number, HistoryItem[]][] {
  const byBatch = new Map<number, HistoryItem[]>();
  for (const it of items) {
    const list = byBatch.get(it.entry.batch) ?? [];
    list.push(it);
    byBatch.set(it.entry.batch, list);
  }
  return [...byBatch.entries()]
    .sort(([a], [b]) => b - a)
    .map(([n, list]) => [n, [...list].sort((a, b) => a.entry.id - b.entry.id)]);
}

/** El lote más reciente que todavía tiene algo que deshacer. */
function newestRestorableBatch(items: HistoryItem[]): number | undefined {
  return items
    .filter(restorable)
    .reduce<number | undefined>((max, it) => (max === undefined || it.entry.batch > max ? it.entry.batch : max), undefined);
}

/** Mensaje si la restauración se paró por perder el móvil o por otro móvil. */
function lostMessage(o: RestoreOutcome): string | undefined {
  if (o.stopped?.kind === "device_lost") return t("history.lost_restoring");
  if (o.stopped?.kind === "wrong_device") return t("debloat.wrong_device");
  return undefined;
}

export default function History() {
  const level = useStore((s) => s.level);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  /** Alerta roja o fallo del historial sin resolver, venga del paso 6 o de aquí. */
  const lastStop = useStore((s) => s.lastStop);
  /** Cierra el paso a una segunda orden mientras corre la primera (doble clic). */
  const busy = useRef(false);
  const loadId = useRef(0);
  const items = phase.kind === "ready" ? phase.view.items : [];

  const load = async () => {
    const id = ++loadId.current;
    setPhase((p) => (p.kind === "ready" ? p : { kind: "loading" }));
    try {
      const view = await history();
      if (id === loadId.current) setPhase({ kind: "ready", view });
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("history.lost") });
      else setPhase({ kind: "failed", detail: msg });
    }
  };

  useEffect(() => {
    void load();
    return () => {
      loadId.current++;
    };
  }, []);

  const runRestore = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    useStore.getState().setWriting(true);
    setRestore({ kind: "working" });
    try {
      const outcome = await restoreChanges(target);
      const st = useStore.getState();
      // Solo una restauración limpia resuelve la parada; perder el móvil la deja pendiente.
      if (restoreClean(outcome)) st.setLastStop(null);
      else if (isAlertStop(outcome.stopped))
        st.setLastStop({ stop: outcome.stopped, lastBatch: st.lastStop?.lastBatch ?? newestRestorableBatch(items) });
      const lost = lostMessage(outcome);
      if (lost) {
        setRestore({ kind: "idle" });
        setPhase({ kind: "lost", message: lost });
        return;
      }
      setRestore({ kind: "done", outcome });
      await load();
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) {
        setRestore({ kind: "idle" });
        setPhase({ kind: "lost", message: t("history.lost") });
      } else
        setRestore({
          kind: "error",
          message:
            msg === NOTHING_TO_RESTORE_ERROR
              ? t("debloat.nothing_to_restore")
              : msg === BUSY_ERROR
                ? t("debloat.busy")
                : t("debloat.restore_error", { detail: msg }),
        });
    } finally {
      busy.current = false;
      useStore.getState().setWriting(false);
    }
  };

  const working = restore.kind === "working";
  // Con la alerta roja o el fallo del historial, el aviso fijo deja paso al panel.
  const showNotice = lastStop === null;
  // Sin móvil, el panel de volver a conectar va primero; la parada sigue pendiente.
  const showStop = lastStop !== null && phase.kind !== "lost";
  // Con el historial a la vista, el último lote es el más reciente que aún se puede deshacer.
  const lastBatch = phase.kind === "ready" ? newestRestorableBatch(items) : lastStop?.lastBatch;

  return (
    <div className="debloat history">
      {showNotice && <p className="debloat-notice">{t("history.notice")}</p>}

      {phase.kind === "loading" && (
        <>
          <div role="progressbar" aria-label={t("history.loading")} className="progress indeterminate" />
          <p className="muted">{t("history.loading")}</p>
        </>
      )}

      {phase.kind === "failed" && (
        <div role="alert">
          <p>{t("history.load_failed")}</p>
          {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("history.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}

      {showStop && (
        <StopPanel
          stop={lastStop.stop}
          level={level}
          lastBatch={lastStop.stop.kind === "red_alert" ? lastBatch : undefined}
          working={working}
          onRestore={(target) => void runRestore(target)}
        />
      )}
      <RestoreResult restore={restore} alerted={showStop} />

      {phase.kind === "ready" && (
        <>
          {phase.view.skipped_lines > 0 && (
            <div role="alert" className="debloat-warn">
              <p>{plural("history.skipped", phase.view.skipped_lines)}</p>
              <ExportLogsButton />
            </div>
          )}
          {items.length === 0 ? (
            <p className="muted">{t("history.empty")}</p>
          ) : (
            <>
              {items.some(restorable) && (
                <div className="debloat-actions">
                  {restore.kind === "confirm_all" ? (
                    <div role="dialog" aria-modal="false" className="confirm">
                      <p>{t("history.confirm_all")}</p>
                      <button type="button" className="primary" onClick={() => void runRestore({ kind: "all" })}>
                        {t("history.confirm_yes")}
                      </button>
                      <button type="button" onClick={() => setRestore({ kind: "idle" })}>
                        {t("history.confirm_no")}
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      disabled={working}
                      onClick={() => setRestore({ kind: "confirm_all" })}
                    >
                      {t("history.restore_all")}
                    </button>
                  )}
                </div>
              )}
              {batches(items).map(([n, list]) => (
                <section key={n} className="tier-card">
                  <h3>{t("history.batch", { n, date: localTime(list[0].entry.ts) })}</h3>
                  <ul className="plan-rows">
                    {list.map((it) => (
                      <li key={it.entry.id} className="plan-row" data-status={it.restored ? "restored" : it.entry.status.kind}>
                        <div className="plan-main">
                          <strong>{nameOf(it)}</strong>
                          {level !== "novato" && it.entry.name && (
                            <p className="muted">
                              <code>{it.entry.package}</code>
                            </p>
                          )}
                        </div>
                        <span className="tag">{statusText(it)}</span>
                        {restorable(it) && (
                          <button
                            type="button"
                            aria-label={t("history.undo_aria", { name: nameOf(it) })}
                            disabled={working}
                            onClick={() => void runRestore({ kind: "change", detail: it.entry.id })}
                          >
                            {t("history.undo")}
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                  {list.some(restorable) && (
                    <div className="restore-actions">
                      <button
                        type="button"
                        disabled={working}
                        onClick={() => void runRestore({ kind: "batch", detail: n })}
                      >
                        {t("history.undo_batch")}
                      </button>
                    </div>
                  )}
                </section>
              ))}
            </>
          )}
        </>
      )}

      <div className="debloat-actions">
        <button type="button" onClick={() => useStore.getState().setHistoryOpen(false)}>
          {t("history.close")}
        </button>
      </div>
    </div>
  );
}

function RestoreResult({ restore, alerted }: { restore: Restore; alerted: boolean }) {
  // Con el panel rojo a la vista, «Restaurando…» ya sale junto a sus botones.
  if (restore.kind === "working") return alerted ? null : <p className="muted">{t("debloat.restoring")}</p>;
  if (restore.kind === "error") return <p role="alert" className="debloat-warn">{restore.message}</p>;
  if (restore.kind !== "done") return null;
  const o = restore.outcome;
  const ok = o.stopped === null && o.failed.length === 0 && o.postcheck !== null && o.postcheck.problems.length === 0;
  return (
    <div role="status" className="restore-result">
      <p>{plural("debloat.restored", o.restored.length)}</p>
      {o.failed.length > 0 && (
        <p>{t("debloat.restore_failed_items", { packages: o.failed.map(([p]) => p).join(", ") })}</p>
      )}
      {ok && <p>{t("debloat.restore_ok")}</p>}
    </div>
  );
}
