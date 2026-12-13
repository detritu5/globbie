import { useEffect, useRef, useState } from "react";
import {
  applyDebloat,
  BUSY_ERROR,
  debloatPlan,
  DEVICE_LOST_PREFIX,
  NOT_IN_PLAN_ERROR,
  NOTHING_TO_RESTORE_ERROR,
  onDebloatProgress,
  restoreChanges,
  type ApplyOutcome,
  type DebloatPlan,
  type DebloatProgress,
  type ItemResult,
  type Level,
  type PlanItem,
  type Problem,
  type RestoreOutcome,
  type RestoreTarget,
  type StopReason,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

type Phase =
  | { kind: "loading" }
  | { kind: "plan_failed"; detail: string }
  /** Se perdió el móvil o no es el de la copia: hay que volver a «Conectar el móvil». */
  | { kind: "lost"; message: string }
  | { kind: "review"; plan: DebloatPlan; notice?: string }
  | { kind: "confirm"; plan: DebloatPlan }
  | { kind: "applying"; plan: DebloatPlan; progress?: DebloatProgress }
  | { kind: "done"; plan: DebloatPlan; outcome: ApplyOutcome };

type Restore =
  | { kind: "idle" }
  | { kind: "working" }
  | { kind: "done"; outcome: RestoreOutcome }
  | { kind: "error"; message: string };

const TIERS = [1, 2, 3] as const;

/** Clave con plural: `<key>_one` o `<key>_other`. */
const plural = (key: string, n: number, vars: Record<string, string | number> = {}) =>
  t(`${key}_${n === 1 ? "one" : "other"}`, { n, ...vars });

const nameOf = (it: PlanItem) => it.name ?? it.package;

/** Novato no ve el Tier 3. */
const visible = (items: PlanItem[], level: Level) =>
  items.filter((it) => it.tier >= 1 && it.tier <= 3 && (level !== "novato" || it.tier < 3));

function initialSelection(plan: DebloatPlan): Set<string> {
  return new Set(
    plan.items
      .filter((it) => it.status.kind === "proposed" && it.status.detail.selected)
      .map((it) => it.package),
  );
}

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

function resultText(r: ItemResult, level: Level): string {
  switch (r.kind) {
    case "rejected":
      return `${t("result.rejected")}: ${t(`rejection.${r.detail}`)}`;
    case "failed":
      return level === "novato" ? t("result.failed") : `${t("result.failed")}: ${r.detail}`;
    default:
      return t(`result.${r.kind}`);
  }
}

function LockIcon() {
  return (
    <svg className="lock" width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
      <path
        fill="currentColor"
        d="M4 7V5a4 4 0 1 1 8 0v2h1a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1h1Zm2 0h4V5a2 2 0 1 0-4 0v2Z"
      />
    </svg>
  );
}

function Row({
  it,
  level,
  selected,
  onToggle,
}: {
  it: PlanItem;
  level: Level;
  selected: boolean;
  onToggle: () => void;
}) {
  const name = nameOf(it);
  const blocked = it.status.kind === "blocked" ? it.status.detail : undefined;
  return (
    <li className={`plan-row${blocked ? " blocked" : ""}`}>
      <div className="plan-main">
        <strong>{name}</strong>
        {it.notes && <p className="muted">{t("debloat.what", { notes: it.notes })}</p>}
        {blocked && (
          <p className="blocked-msg">
            <LockIcon /> {t(`rejection.${blocked}`)}
          </p>
        )}
        {level !== "novato" && (
          <dl className="plan-tech">
            <dd>
              <code>{it.package}</code>
            </dd>
            <dd>
              <code>{it.command}</code>
            </dd>
            <dd>
              {t("debloat.undo")} <code>{it.undo}</code>
            </dd>
          </dl>
        )}
      </div>
      <span className={`tag ${it.action}`}>{t(`debloat.action.${it.action}`)}</span>
      {it.status.kind === "proposed" &&
        (it.tier === 3 ? (
          <label className="toggle">
            <input
              type="checkbox"
              aria-label={t("debloat.remove_aria", { name })}
              checked={selected}
              onChange={onToggle}
            />
            {t("debloat.remove")}
          </label>
        ) : (
          <label className="toggle">
            <input
              type="checkbox"
              aria-label={t("debloat.keep_aria", { name })}
              checked={!selected}
              onChange={onToggle}
            />
            {t("debloat.keep")}
          </label>
        ))}
    </li>
  );
}

function Group({ title, items }: { title: string; items: PlanItem[] }) {
  if (items.length === 0) return null;
  return (
    <details className="plan-group">
      <summary>{title}</summary>
      <ul>
        {items.map((it) => (
          <li key={it.package}>{nameOf(it)}</li>
        ))}
      </ul>
    </details>
  );
}

function Review({
  plan,
  level,
  selected,
  toggle,
}: {
  plan: DebloatPlan;
  level: Level;
  selected: Set<string>;
  toggle: (pkg: string) => void;
}) {
  const items = visible(plan.items, level);
  return (
    <>
      {TIERS.filter((tier) => level !== "novato" || tier < 3).map((tier) => {
        const all = items.filter((it) => it.tier === tier);
        if (all.length === 0) return null;
        const rows = all.filter((it) => it.status.kind === "proposed" || it.status.kind === "blocked");
        return (
          <section key={tier} className="tier-card">
            <h3>{t(`debloat.tier.${tier}`)}</h3>
            {rows.length > 0 && (
              <ul className="plan-rows">
                {rows.map((it) => (
                  <Row
                    key={it.package}
                    it={it}
                    level={level}
                    selected={selected.has(it.package)}
                    onToggle={() => toggle(it.package)}
                  />
                ))}
              </ul>
            )}
            <Group
              title={t("debloat.not_present", { n: all.filter((it) => it.status.kind === "not_present").length })}
              items={all.filter((it) => it.status.kind === "not_present")}
            />
            <Group
              title={t("debloat.already_done", { n: all.filter((it) => it.status.kind === "already_done").length })}
              items={all.filter((it) => it.status.kind === "already_done")}
            />
          </section>
        );
      })}
      {plan.kept.length > 0 && (
        <section className="tier-card kept">
          <h3>{t("debloat.kept")}</h3>
          <p className="muted">{t("debloat.kept_hint")}</p>
          <ul>
            {plan.kept.map((it) => (
              <li key={it.package}>{nameOf(it)}</li>
            ))}
          </ul>
        </section>
      )}
      <section className="tier-card protected">
        <h3>
          <LockIcon /> {plural("debloat.protected", plan.protected_count)}
        </h3>
        <p className="muted">{t("debloat.protected_hint")}</p>
      </section>
    </>
  );
}

function Results({ plan, outcome, level }: { plan: DebloatPlan; outcome: ApplyOutcome; level: Level }) {
  if (outcome.results.length === 0) return null;
  const names = new Map(plan.items.map((it) => [it.package, nameOf(it)]));
  return (
    <ul className="results" aria-label={t("debloat.results")}>
      {outcome.results.map(([pkg, r]) => (
        <li key={pkg} data-result={r.kind}>
          <span>{names.get(pkg) ?? pkg}</span>
          <span className="muted">{resultText(r, level)}</span>
        </li>
      ))}
    </ul>
  );
}

function Problems({ problems }: { problems: Problem[] }) {
  return (
    <ul className="problems">
      {problems.map((p, i) => (
        <li key={i}>{problemText(p)}</li>
      ))}
    </ul>
  );
}

function LostPanel({ message }: { message: string }) {
  return (
    <div role="alert" className="debloat-lost">
      <p>{message}</p>
      <button type="button" className="primary" onClick={() => useStore.getState().backToConnect()}>
        {t("debloat.reconnect")}
      </button>
      <ExportLogsButton />
    </div>
  );
}

/** Mensaje del motivo de parada, o `undefined` si no hay que volver a conectar. */
function lostMessage(stop: StopReason | null): string | undefined {
  if (stop?.kind === "device_lost") return t("debloat.lost_applying");
  if (stop?.kind === "wrong_device") return t("debloat.wrong_device");
  return undefined;
}

export default function Debloat() {
  const level = useStore((s) => s.level);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  /** Cierra el paso a una segunda orden mientras corre la primera (doble clic). */
  const busy = useRef(false);
  const loadId = useRef(0);

  const load = async (notice?: string) => {
    const id = ++loadId.current;
    setPhase({ kind: "loading" });
    try {
      const plan = await debloatPlan();
      if (id !== loadId.current) return;
      setSelected(initialSelection(plan));
      setPhase({ kind: "review", plan, notice });
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("debloat.lost") });
      else setPhase({ kind: "plan_failed", detail: msg });
    }
  };

  useEffect(() => {
    void load();
    return () => {
      loadId.current++;
    };
  }, []);

  const toggle = (pkg: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(pkg)) next.delete(pkg);
      else next.add(pkg);
      return next;
    });

  const chosen = (plan: DebloatPlan) =>
    visible(plan.items, level)
      .filter((it) => it.status.kind === "proposed" && selected.has(it.package))
      .map((it) => it.package);

  const apply = async (plan: DebloatPlan) => {
    if (busy.current) return;
    busy.current = true;
    const packages = chosen(plan);
    setPhase({ kind: "applying", plan });
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onDebloatProgress((p) =>
        setPhase((ph) => (ph.kind === "applying" ? { ...ph, progress: p } : ph)),
      );
    } catch {
      // Sin barra de progreso se puede seguir: el resultado llega igual.
    }
    try {
      const outcome = await applyDebloat(packages);
      const lost = lostMessage(outcome.stopped);
      setRestore({ kind: "idle" });
      if (lost) setPhase({ kind: "lost", message: lost });
      else setPhase({ kind: "done", plan, outcome });
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("debloat.lost") });
      else if (msg === BUSY_ERROR) setPhase({ kind: "review", plan, notice: t("debloat.busy") });
      else if (msg === NOT_IN_PLAN_ERROR) void load(t("debloat.not_in_plan"));
      else setPhase({ kind: "review", plan, notice: t("debloat.apply_failed", { detail: msg }) });
    } finally {
      unlisten?.();
      busy.current = false;
    }
  };

  const runRestore = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    setRestore({ kind: "working" });
    try {
      const outcome = await restoreChanges(target);
      const lost = lostMessage(outcome.stopped);
      if (lost) setPhase({ kind: "lost", message: lost });
      else setRestore({ kind: "done", outcome });
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("debloat.lost") });
      else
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
    }
  };

  // En una parada por alerta roja o por el historial, el aviso fijo deja paso al panel.
  const stopped = phase.kind === "done" ? phase.outcome.stopped : null;
  const showNotice = !(stopped?.kind === "red_alert" || stopped?.kind === "journal_failed");

  return (
    <div className="debloat">
      {showNotice && <p className="debloat-notice">{t("debloat.notice")}</p>}

      {phase.kind === "loading" && (
        <>
          <div role="progressbar" aria-label={t("debloat.loading")} className="progress indeterminate" />
          <p className="muted">{t("debloat.loading")}</p>
        </>
      )}

      {phase.kind === "plan_failed" && (
        <div role="alert">
          <p>{t("debloat.plan_failed")}</p>
          {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("debloat.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}

      {(phase.kind === "review" || phase.kind === "confirm") && (
        <>
          {phase.kind === "review" && phase.notice && (
            <p role="alert" className="debloat-warn">
              {phase.notice}
            </p>
          )}
          <Review plan={phase.plan} level={level} selected={selected} toggle={toggle} />
          <div className="debloat-actions">
            {chosen(phase.plan).length === 0 && <p className="muted">{t("debloat.nothing")}</p>}
            {phase.kind === "review" ? (
              <button
                type="button"
                className="primary"
                disabled={chosen(phase.plan).length === 0}
                onClick={() => setPhase({ kind: "confirm", plan: phase.plan })}
              >
                {plural("debloat.apply", chosen(phase.plan).length)}
              </button>
            ) : (
              <div role="dialog" aria-modal="false" className="confirm">
                <p>{plural("debloat.confirm", chosen(phase.plan).length)}</p>
                <button type="button" className="primary" onClick={() => void apply(phase.plan)}>
                  {t("debloat.confirm_yes")}
                </button>
                <button type="button" onClick={() => setPhase({ kind: "review", plan: phase.plan })}>
                  {t("debloat.confirm_no")}
                </button>
              </div>
            )}
          </div>
        </>
      )}

      {phase.kind === "applying" && (
        <ApplyingView plan={phase.plan} progress={phase.progress} />
      )}

      {phase.kind === "done" && (
        <>
          {stopped?.kind === "red_alert" && (
            <div role="alert" className="red-alert">
              <h3>{t("debloat.alert_title")}</h3>
              <p>
                <strong>{t("debloat.alert_no_reboot")}</strong>
              </p>
              <Problems problems={stopped.detail.problems} />
              <p>{t("debloat.alert_hint")}</p>
              <RestoreButtons
                lastBatch={phase.outcome.batches.at(-1)}
                working={restore.kind === "working"}
                onRestore={(target) => void runRestore(target)}
              />
              <ExportLogsButton />
            </div>
          )}
          {stopped?.kind === "journal_failed" && (
            <div role="alert" className="stop-panel">
              <p>
                <strong>{t("debloat.journal_failed")}</strong>
              </p>
              {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: stopped.detail })}</p>}
              <RestoreButtons
                working={restore.kind === "working"}
                onRestore={(target) => void runRestore(target)}
              />
              <ExportLogsButton />
            </div>
          )}
          <RestoreResult restore={restore} />
          <Results plan={phase.plan} outcome={phase.outcome} level={level} />
          {(stopped === null || restoreLeftPhoneOk(restore)) && (
            <button type="button" className="primary" onClick={() => useStore.getState().completeDebloat()}>
              {t("debloat.report")}
            </button>
          )}
        </>
      )}
    </div>
  );
}

/** Tras restaurar, el móvil pasó la comprobación: se puede ir al informe (que decide). */
function restoreLeftPhoneOk(r: Restore): boolean {
  return (
    r.kind === "done" &&
    r.outcome.stopped === null &&
    r.outcome.failed.length === 0 &&
    r.outcome.postcheck !== null &&
    r.outcome.postcheck.problems.length === 0
  );
}

function ApplyingView({ plan, progress }: { plan: DebloatPlan; progress?: DebloatProgress }) {
  const name = progress && (plan.items.find((it) => it.package === progress.package)?.name ?? progress.package);
  return (
    <div className="applying">
      {progress ? (
        <>
          <div
            role="progressbar"
            aria-label={t("debloat.progress_label")}
            aria-valuemin={0}
            aria-valuemax={progress.total}
            aria-valuenow={progress.done}
            className="progress determinate"
          >
            <span style={{ width: `${progress.total ? (100 * progress.done) / progress.total : 0}%` }} />
          </div>
          <p>{t("debloat.progress", { batch: progress.batch, batches: progress.batches, package: name ?? "" })}</p>
        </>
      ) : (
        <>
          <div role="progressbar" aria-label={t("debloat.progress_label")} className="progress indeterminate" />
          <p className="muted">{t("debloat.starting")}</p>
        </>
      )}
    </div>
  );
}

function RestoreButtons({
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

function RestoreResult({ restore }: { restore: Restore }) {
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
      {stop?.kind === "red_alert" && (
        <>
          <p>
            <strong>{t("debloat.alert_no_reboot")}</strong>
          </p>
          <Problems problems={stop.detail.problems} />
        </>
      )}
      {stop?.kind === "journal_failed" && <p>{t("debloat.journal_failed")}</p>}
      {restoreLeftPhoneOk(restore) && <p>{t("debloat.restore_ok")}</p>}
    </div>
  );
}
