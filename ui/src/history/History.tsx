import { useEffect, useRef, useState } from "react";
import {
  DEVICE_LOST_PREFIX,
  history,
  type HistoryItem,
  type HistoryView,
  type RestoreTarget,
  type TweakItem,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import RestoreResult, { type Restore as RestoreShown } from "../components/RestoreResult";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { runRestore } from "../state/restore";
import { useStore, type AlertStop } from "../state/store";

type Phase =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "lost"; message: string }
  | { kind: "ready"; view: HistoryView };

/** Como en la limpieza, más la confirmación de «Restaurar todo». */
type Restore = RestoreShown | { kind: "confirm_all" };

type HistoryFilter = "all" | "active" | "restored" | "protected";

function matchesChangeFilter(it: HistoryItem, needle: string, filter: HistoryFilter): boolean {
  if (needle && !`${it.entry.name ?? ""} ${it.entry.package}`.toLowerCase().includes(needle)) return false;
  if (filter === "active") return restorable(it);
  if (filter === "restored") return it.restored;
  if (filter === "protected") return !it.restored && it.entry.status.kind === "protected";
  return true;
}

function matchesTweakFilter(it: TweakItem, needle: string, filter: HistoryFilter): boolean {
  if (needle && !it.label.toLowerCase().includes(needle)) return false;
  if (filter === "active") return tweakRestorable(it);
  if (filter === "restored") return it.restored;
  if (filter === "protected") return false;
  return true;
}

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
      if (it.entry.action === "uninstall_on_phone") return t("history.status.uninstalled_on_phone");
      return t(it.entry.action === "uninstall" ? "history.status.uninstalled" : "history.status.disabled");
  }
}

/** Un ajuste se puede deshacer mientras no se haya deshecho. */
const tweakRestorable = (it: TweakItem) => !it.restored;

function tweakStatusText(it: TweakItem): string {
  return it.restored ? t("history.status.restored") : t(`history.tweak_status.${it.entry.status.kind}`);
}

/** Fecha y hora local; si la marca no se puede leer, tal cual. */
function localTime(ts: string): string {
  const d = new Date(ts);
  if (Number.isNaN(d.getTime())) return ts;
  return d.toLocaleString("es-ES", { dateStyle: "short", timeStyle: "short" });
}

interface Batch {
  n: number;
  changes: HistoryItem[];
  tweaks: TweakItem[];
  /** Hora del primer cambio del lote (el más antiguo). */
  ts: string;
}

/**
 * Lotes de más reciente a más antiguo, con los cambios de paquetes y los ajustes juntos (los
 * dos comparten la numeración); dentro de cada lote, en el orden en que se hicieron.
 */
function batches(items: HistoryItem[], tweaks: TweakItem[]): Batch[] {
  const byBatch = new Map<number, Batch>();
  const get = (n: number, ts: string) => {
    let b = byBatch.get(n);
    if (!b) byBatch.set(n, (b = { n, changes: [], tweaks: [], ts }));
    return b;
  };
  for (const it of items) get(it.entry.batch, it.entry.ts).changes.push(it);
  for (const it of tweaks) get(it.entry.batch, it.entry.ts).tweaks.push(it);
  const all = [...byBatch.values()].sort((a, b) => b.n - a.n);
  for (const b of all) {
    b.changes.sort((x, y) => x.entry.id - y.entry.id);
    b.tweaks.sort((x, y) => x.entry.id - y.entry.id);
    const first = [...b.changes.map((c) => c.entry), ...b.tweaks.map((x) => x.entry)].sort((x, y) => x.id - y.id)[0];
    b.ts = first.ts;
  }
  return all;
}

/** El lote más reciente que todavía tiene algo que deshacer. */
function newestRestorableBatch(items: HistoryItem[], tweaks: TweakItem[]): number | undefined {
  return [...items.filter(restorable).map((it) => it.entry.batch), ...tweaks.filter(tweakRestorable).map((it) => it.entry.batch)]
    .reduce<number | undefined>((max, n) => (max === undefined || n > max ? n : max), undefined);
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
  const tweaks = phase.kind === "ready" ? phase.view.tweaks : [];
  /** «Restaurar todo» también desinstala las apps que instaló Globbie (si se marca). */
  const [uninstallInstalled, setUninstallInstalled] = useState(false);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<HistoryFilter>("all");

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

  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    void load();
    return () => {
      mounted.current = false;
      loadId.current++;
    };
  }, []);

  const restoreNow = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    setRestore({ kind: "working" });
    try {
      const run = await runRestore(
        target,
        { lostStopped: t("history.lost_restoring"), lost: t("history.lost") },
        newestRestorableBatch(items, tweaks),
        target.kind === "all" && uninstallInstalled,
      );
      if (!mounted.current) return;
      if (run.kind === "lost") {
        setRestore({ kind: "idle" });
        setPhase({ kind: "lost", message: run.message });
        return;
      }
      setRestore(run);
      if (run.kind === "done") await load();
    } finally {
      busy.current = false;
      if (mounted.current) setUninstallInstalled(false);
    }
  };

  const working = restore.kind === "working";
  // Una alerta roja que el PC ve sin resolver (también tras cerrar la app, o de una tanda de
  // instalaciones que no sale en la lista) se enseña aunque esta sesión no la haya visto.
  const pcAlert = phase.kind === "ready" ? phase.view.alert : null;
  const stop: AlertStop | null =
    lastStop?.stop ?? (pcAlert !== null ? { kind: "red_alert", detail: { problems: [] } } : null);
  // Con la alerta roja o el fallo del historial, el aviso fijo deja paso al panel.
  const showNotice = stop === null;
  // Sin móvil, el panel de volver a conectar va primero; la parada sigue pendiente.
  const showStop = stop !== null && phase.kind !== "lost";
  // Con el historial a la vista, el último lote es el más reciente que aún se puede deshacer
  // (o, si no sale ninguno, el de la alerta).
  const lastBatch =
    phase.kind === "ready" ? (newestRestorableBatch(items, tweaks) ?? pcAlert ?? undefined) : lastStop?.lastBatch;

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

      {showStop && stop && (
        <StopPanel
          stop={stop}
          level={level}
          lastBatch={stop.kind === "red_alert" ? lastBatch : undefined}
          working={working}
          onRestore={(target) => void restoreNow(target)}
        />
      )}
      {restore.kind !== "confirm_all" && <RestoreResult restore={restore} alerted={showStop} />}

      {phase.kind === "ready" && (
        <>
          {phase.view.skipped_lines > 0 && (
            <div role="alert" className="debloat-warn">
              <p>{plural("history.skipped", phase.view.skipped_lines)}</p>
              <ExportLogsButton />
            </div>
          )}
          {items.length === 0 && tweaks.length === 0 ? (
            <p className="muted">{t("history.empty")}</p>
          ) : (
            <>
              {(items.some(restorable) || tweaks.some(tweakRestorable)) && (
                <div className="debloat-actions">
                  {restore.kind === "confirm_all" ? (
                    <div role="dialog" aria-modal="false" className="confirm">
                      <p>{t("history.confirm_all")}</p>
                      <label className="toggle">
                        <input
                          type="checkbox"
                          checked={uninstallInstalled}
                          onChange={() => setUninstallInstalled(!uninstallInstalled)}
                        />
                        {t("history.uninstall_installed")}
                      </label>
                      <button type="button" className="primary" onClick={() => void restoreNow({ kind: "all" })}>
                        {t("history.confirm_yes")}
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setUninstallInstalled(false);
                          setRestore({ kind: "idle" });
                        }}
                      >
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
              {(() => {
                const needle = query.trim().toLowerCase();
                const filtering = needle.length > 0 || filter !== "all";
                const visibleBatches = batches(items, tweaks)
                  .map((b) => ({
                    ...b,
                    changes: b.changes.filter((it) => matchesChangeFilter(it, needle, filter)),
                    tweaks: b.tweaks.filter((it) => matchesTweakFilter(it, needle, filter)),
                  }))
                  .filter((b) => b.changes.length > 0 || b.tweaks.length > 0);
                return (
                  <>
                    <div className="filter-bar">
                      <input
                        type="search"
                        className="filter-input"
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder={t("history.search_placeholder")}
                        aria-label={t("history.search_aria")}
                      />
                      <div className="filter-chips" role="group" aria-label={t("history.search_aria")}>
                        {(["all", "active", "restored", "protected"] as const).map((kind) => (
                          <button
                            key={kind}
                            type="button"
                            className="filter-chip"
                            aria-pressed={filter === kind}
                            onClick={() => setFilter(kind)}
                          >
                            {t(`history.filter_${kind}`)}
                          </button>
                        ))}
                      </div>
                    </div>
                    {filtering && visibleBatches.length === 0 && (
                      <div className="filter-empty">
                        <span className="muted">{t("history.filter_empty")}</span>
                        <button
                          type="button"
                          onClick={() => {
                            setQuery("");
                            setFilter("all");
                          }}
                        >
                          {t("history.filter_clear")}
                        </button>
                      </div>
                    )}
                    {visibleBatches.map(({ n, changes: list, tweaks: tweakList, ts }) => (
                      <section key={n} className="tier-card">
                        <h3>{t("history.batch", { n, date: localTime(ts) })}</h3>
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
                                  onClick={() => void restoreNow({ kind: "change", detail: it.entry.id })}
                                >
                                  {t("history.undo")}
                                </button>
                              )}
                            </li>
                          ))}
                          {tweakList.map((it) => (
                            <li key={it.entry.id} className="plan-row" data-status={it.restored ? "restored" : it.entry.status.kind}>
                              <div className="plan-main">
                                <strong>{it.label}</strong>
                              </div>
                              <span className="tag">{tweakStatusText(it)}</span>
                              {tweakRestorable(it) && (
                                <button
                                  type="button"
                                  aria-label={t("history.undo_aria", { name: it.label })}
                                  disabled={working}
                                  onClick={() => void restoreNow({ kind: "change", detail: it.entry.id })}
                                >
                                  {t("history.undo")}
                                </button>
                              )}
                            </li>
                          ))}
                        </ul>
                        {(list.some(restorable) || tweakList.some(tweakRestorable)) && (
                          <div className="restore-actions">
                            <button
                              type="button"
                              disabled={working}
                              onClick={() => void restoreNow({ kind: "batch", detail: n })}
                            >
                              {t("history.undo_batch")}
                            </button>
                          </div>
                        )}
                      </section>
                    ))}
                  </>
                );
              })()}
            </>
          )}
        </>
      )}

      <div className="debloat-actions">
        <button type="button" disabled={working} onClick={() => useStore.getState().setHistoryOpen(false)}>
          {t("history.close")}
        </button>
      </div>
    </div>
  );
}
