import { useCallback, useEffect, useRef, useState } from "react";
import {
  applyNotifications,
  BUSY_ERROR,
  DEVICE_LOST_PREFIX,
  manualRules,
  markStep,
  notificationsPlan,
  onTweakProgress,
  stepGate,
  type AppOp,
  type DebloatProgress,
  type Gate,
  type Level,
  type ManualRules,
  type NotifPlan,
  type RestoreTarget,
  type Tweak,
  type TweakOutcome,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import RestoreResult, { type Restore } from "../components/RestoreResult";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { lostMessage, runRestore } from "../state/restore";
import { resultFor } from "../state/tweaks";
import { isAlertStop, restoreClean, useStore } from "../state/store";

/** Un nombre de paquete de Android: al menos dos tramos separados por punto. */
const PACKAGE_RE = /^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$/;

const OPS: AppOp[] = ["RUN_IN_BACKGROUND", "RUN_ANY_IN_BACKGROUND", "WAKE_LOCK"];

type Phase =
  | { kind: "loading" }
  | { kind: "plan_failed"; detail: string }
  | { kind: "lost"; message: string }
  | { kind: "review"; plan: NotifPlan; notice?: string }
  | { kind: "applying"; plan: NotifPlan; packages: string[]; progress?: DebloatProgress }
  /** Hay una alerta roja o un fallo del historial sin resolver (de antes de entrar): sin plan. */
  | { kind: "stopped" }
  | {
      kind: "done";
      plan: NotifPlan;
      packages: string[];
      outcome: TweakOutcome;
      rules: ManualRules[];
      /** `manual_rules` falló: la lista es parcial (solo las que ya estaban en Doze). */
      rulesFailed: boolean;
    };

/** Los cuatro ajustes de una app, en el orden de `plan.md`. */
function fourTweaks(pkg: string): Tweak[] {
  return [
    { kind: "doze_allow", detail: { package: pkg } },
    ...OPS.map((op): Tweak => ({ kind: "app_op", detail: { package: pkg, op, mode: "allow" } })),
  ];
}

function commandsOf(pkg: string): string[] {
  return [
    `adb shell dumpsys deviceidle whitelist +${pkg}`,
    ...OPS.map((op) => `adb shell cmd appops set ${pkg} ${op} allow`),
  ];
}

/** Lo que pasó con los cuatro ajustes de una app, en una frase. */
function packageResult(pkg: string, outcome: TweakOutcome): string {
  const results = fourTweaks(pkg).map((tw) => resultFor(outcome, tw));
  const ok = results.filter((r) => r?.kind === "applied" || r?.kind === "already_done").length;
  if (ok === results.length) return t("notif.row_ok");
  if (ok > 0) return t("notif.row_partial", { n: ok, total: results.length });
  if (results.every((r) => r === undefined)) return t("tweak.result.missing");
  if (results.some((r) => r?.kind === "rejected")) return t("notif.row_rejected");
  return t("notif.row_failed");
}

/** Apps de las «4 reglas manuales»: las del diario, más las que ya estaban en Doze (sin diario). */
function mergeRules(fromJournal: ManualRules[], plan: NotifPlan): ManualRules[] {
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

export default function Notifications() {
  const level: Level = useStore((s) => s.level);
  const lastStop = useStore((s) => s.lastStop);
  const [phase, setPhase] = useState<Phase>(() =>
    useStore.getState().lastStop ? { kind: "stopped" } : { kind: "loading" },
  );
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [extras, setExtras] = useState<string[]>([]);
  const [extraInput, setExtraInput] = useState("");
  const [extraError, setExtraError] = useState(false);
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  const [gate, setGate] = useState<Gate>();
  const [gateError, setGateError] = useState(false);
  const [markError, setMarkError] = useState<string>();
  /** Reintento de `manual_rules` en marcha, y el detalle si el último reintento falló. */
  const [retrying, setRetrying] = useState(false);
  const [retryError, setRetryError] = useState<string>();
  const busy = useRef(false);
  const loadId = useRef(0);
  const mounted = useRef(true);

  const refreshGate = useCallback(async () => {
    try {
      const g = await stepGate("notifications");
      if (mounted.current) {
        setGate(g);
        setGateError(false);
      }
    } catch {
      if (mounted.current) {
        setGate(undefined);
        setGateError(true);
      }
    }
  }, []);

  const load = useCallback(async (notice?: string) => {
    const id = ++loadId.current;
    setPhase({ kind: "loading" });
    try {
      const plan = await notificationsPlan();
      if (id !== loadId.current) return;
      setSelected(new Set(plan.rows.filter((r) => r.preselected).map((r) => r.package)));
      setPhase({ kind: "review", plan, notice });
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      setPhase(msg.startsWith(DEVICE_LOST_PREFIX) ? { kind: "lost", message: t("notif.lost") } : { kind: "plan_failed", detail: msg });
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    if (!useStore.getState().lastStop) void load();
    void refreshGate();
    return () => {
      mounted.current = false;
      loadId.current++;
    };
  }, [load, refreshGate]);

  // Avance de los ajustes (el evento también lo usan los pasos 4 y 5): solo mientras esta
  // pantalla está montada.
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    onTweakProgress((p) => setPhase((ph) => (ph.kind === "applying" ? { ...ph, progress: p } : ph)))
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {
        // Sin barra de progreso se puede seguir: el resultado llega igual.
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const toggle = (pkg: string) =>
    setSelected((s) => {
      const next = new Set(s);
      if (!next.delete(pkg)) next.add(pkg);
      return next;
    });

  const addExtra = (plan: NotifPlan) => {
    const pkg = extraInput.trim();
    if (!PACKAGE_RE.test(pkg)) {
      setExtraError(true);
      return;
    }
    setExtraError(false);
    setExtraInput("");
    if (plan.rows.some((r) => r.package === pkg) || extras.includes(pkg)) {
      setSelected((s) => new Set(s).add(pkg));
      return;
    }
    setExtras((e) => [...e, pkg]);
    setSelected((s) => new Set(s).add(pkg));
  };

  const chosen = (plan: NotifPlan) =>
    [...plan.rows.map((r) => r.package), ...extras].filter((pkg) => selected.has(pkg));

  const apply = async (plan: NotifPlan) => {
    if (busy.current) return;
    busy.current = true;
    useStore.getState().setWriting(true);
    const packages = chosen(plan);
    setPhase({ kind: "applying", plan, packages });
    try {
      const outcome = await applyNotifications(packages);
      if (!mounted.current) return;
      const lost = lostMessage(outcome.stopped, t("tweak.lost_applying"));
      setRestore({ kind: "idle" });
      if (isAlertStop(outcome.stopped)) useStore.getState().raiseStop(outcome.stopped, outcome.batches.at(-1));
      if (lost) {
        setPhase({ kind: "lost", message: lost });
        return;
      }
      let rules: ManualRules[] = [];
      let rulesFailed = false;
      try {
        rules = await manualRules();
      } catch {
        rulesFailed = true;
      }
      if (!mounted.current) return;
      setPhase({ kind: "done", plan, packages, outcome, rules: mergeRules(rules, plan), rulesFailed });
      void refreshGate();
    } catch (e) {
      if (!mounted.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("notif.lost") });
      else if (msg === BUSY_ERROR) setPhase({ kind: "review", plan, notice: t("notif.busy") });
      else {
        const hint = extras.length > 0 ? ` ${t("notif.apply_failed_extra")}` : "";
        setPhase({ kind: "review", plan, notice: t("notif.apply_failed", { detail: msg }) + hint });
      }
    } finally {
      busy.current = false;
      useStore.getState().setWriting(false);
    }
  };

  const retryRules = async () => {
    setRetrying(true);
    setRetryError(undefined);
    try {
      const rules = await manualRules();
      if (!mounted.current) return;
      setPhase((ph) =>
        ph.kind === "done" ? { ...ph, rules: mergeRules(rules, ph.plan), rulesFailed: false } : ph,
      );
    } catch (e) {
      // Se queda el aviso: la lista sigue siendo parcial.
      if (mounted.current) setRetryError(detail(e));
    } finally {
      if (mounted.current) setRetrying(false);
    }
  };

  const removeExtra = (pkg: string) => {
    setExtras((e) => e.filter((x) => x !== pkg));
    setSelected((s) => {
      const next = new Set(s);
      next.delete(pkg);
      return next;
    });
  };

  const restoreNow = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    setRestore({ kind: "working" });
    try {
      const run = await runRestore(target, { lostStopped: t("tweak.lost_applying"), lost: t("notif.lost") });
      if (!mounted.current) return;
      if (run.kind === "lost") {
        setRestore({ kind: "idle" });
        setPhase({ kind: "lost", message: run.message });
        return;
      }
      setRestore(run);
      void refreshGate();
      // Sin plan (entró con una parada pendiente) y el móvil ya está bien: ahora sí se prepara.
      if (run.kind === "done" && restoreClean(run.outcome) && phase.kind === "stopped") void load();
    } finally {
      busy.current = false;
    }
  };

  const proceed = async () => {
    setMarkError(undefined);
    try {
      await markStep("notifications", "done");
      useStore.getState().completeNotifications();
    } catch (e) {
      if (mounted.current) setMarkError(t("notif.mark_failed", { detail: detail(e) }));
    }
  };

  const alerted = lastStop !== null;
  const showStop = alerted && (phase.kind === "done" || phase.kind === "stopped");
  const working = restore.kind === "working";
  const canContinue =
    !!gate?.open && !alerted && !(phase.kind === "done" && phase.rulesFailed) && phase.kind !== "applying" && phase.kind !== "loading" && phase.kind !== "lost" && !working;

  return (
    <div className="debloat notifications">
      <p className="muted">{t("notif.intro")}</p>

      {phase.kind === "loading" && (
        <>
          <div role="progressbar" aria-label={t("notif.loading")} className="progress indeterminate" />
          <p className="muted">{t("notif.loading")}</p>
        </>
      )}

      {phase.kind === "plan_failed" && (
        <div role="alert">
          <p>{t("notif.plan_failed")}</p>
          {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("notif.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}

      {phase.kind === "review" && (
        <>
          {phase.notice && (
            <p role="alert" className="debloat-warn">
              {phase.notice}
            </p>
          )}
          <section className="tier-card">
            <h3>{t("notif.title")}</h3>
            <ul className="plan-rows">
              {[...phase.plan.rows.map((r) => ({ pkg: r.package, name: r.name, done: r.done })), ...extras.map((pkg) => ({ pkg, name: null, done: false }))].map((r) => {
                const name = r.name ?? r.pkg;
                return (
                  <li key={r.pkg} className="plan-row">
                    <div className="plan-main">
                      <label className="toggle">
                        <input
                          type="checkbox"
                          aria-label={t("notif.select_aria", { name })}
                          checked={selected.has(r.pkg)}
                          onChange={() => toggle(r.pkg)}
                        />
                        <strong>{name}</strong>
                      </label>
                      <p className="muted">{t("notif.what")}</p>
                      {level !== "novato" && (
                        <dl className="plan-tech">
                          <dd>
                            <code>{r.pkg}</code>
                          </dd>
                          {commandsOf(r.pkg).map((c) => (
                            <dd key={c}>
                              <code>{c}</code>
                            </dd>
                          ))}
                          <dd className="muted">{t("notif.undo_all")}</dd>
                        </dl>
                      )}
                    </div>
                    {r.done && <span className="tag">{t("notif.already")}</span>}
                    {extras.includes(r.pkg) && (
                      <button
                        type="button"
                        aria-label={t("notif.remove_aria", { name: r.pkg })}
                        onClick={() => removeExtra(r.pkg)}
                      >
                        ×
                      </button>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
          {phase.plan.extra_allowed && level !== "novato" && (
            <section className="tier-card">
              <h3>{t("notif.add_title")}</h3>
              <p className="muted">{t("notif.add_hint")}</p>
              <input
                type="text"
                aria-label={t("notif.add_aria")}
                value={extraInput}
                onChange={(e) => {
                  setExtraInput(e.target.value);
                  setExtraError(false);
                }}
              />{" "}
              <button type="button" onClick={() => addExtra(phase.plan)}>
                {t("notif.add")}
              </button>
              {extraError && <p className="blocked-msg">{t("notif.add_invalid")}</p>}
            </section>
          )}
          <div className="debloat-actions">
            {chosen(phase.plan).length === 0 && <p className="muted">{t("notif.nothing")}</p>}
            <button
              type="button"
              className="primary"
              disabled={chosen(phase.plan).length === 0 || alerted}
              onClick={() => void apply(phase.plan)}
            >
              {plural("notif.apply", chosen(phase.plan).length)}
            </button>
          </div>
        </>
      )}

      {phase.kind === "applying" && (
        <div className="applying">
          {phase.progress ? (
            <>
              <div
                role="progressbar"
                aria-label={t("notif.applying")}
                aria-valuemin={0}
                aria-valuemax={phase.progress.total}
                aria-valuenow={phase.progress.done}
                className="progress determinate"
              >
                <span
                  style={{ width: `${phase.progress.total ? (100 * phase.progress.done) / phase.progress.total : 0}%` }}
                />
              </div>
              <p>
                {t("tweak.progress", {
                  batch: phase.progress.batch,
                  batches: phase.progress.batches,
                  name: phase.progress.package,
                })}
              </p>
            </>
          ) : (
            <>
              <div role="progressbar" aria-label={t("notif.applying")} className="progress indeterminate" />
              <p className="muted">{t("notif.starting")}</p>
            </>
          )}
        </div>
      )}

      {showStop && (
        <StopPanel
          stop={lastStop.stop}
          level={level}
          lastBatch={lastStop.stop.kind === "red_alert" ? lastStop.lastBatch : undefined}
          working={working}
          onRestore={(target) => void restoreNow(target)}
        />
      )}

      {(phase.kind === "done" || phase.kind === "stopped") && <RestoreResult restore={restore} alerted={showStop} />}

      {phase.kind === "done" && (
        <>
          {phase.packages.length > 0 && (
            <ul className="results" aria-label={t("notif.results")}>
              {phase.packages.map((pkg) => (
                <li key={pkg}>
                  <span>{phase.plan.rows.find((r) => r.package === pkg)?.name ?? pkg}</span>
                  <span className="muted">{packageResult(pkg, phase.outcome)}</span>
                </li>
              ))}
            </ul>
          )}
          {(phase.rules.length > 0 || phase.rulesFailed) && (
            <section className="tier-card">
              <h3>{t("notif.manual_title")}</h3>
              {phase.rulesFailed && (
                <div role="alert" className="debloat-warn">
                  <p>{t("notif.rules_failed")}</p>
                  {retryError !== undefined && <p>{t("notif.retry_failed", { detail: retryError })}</p>}
                  <button type="button" disabled={retrying} onClick={() => void retryRules()}>
                    {retrying ? t("notif.checking") : t("notif.retry")}
                  </button>
                  {retryError !== undefined && (
                    <button type="button" disabled={retrying || !gate?.open || alerted || working} onClick={() => void proceed()}>
                      {t("notif.continue_partial")}
                    </button>
                  )}
                </div>
              )}
              <p className="muted">
                {t(phase.rulesFailed ? (retryError !== undefined ? "notif.manual_partial_missing" : "notif.manual_partial") : "notif.manual_hint")}
              </p>
              <ul>
                {phase.rules.map((r) => (
                  <li key={r.package}>{r.name ?? r.package}</li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}

      {phase.kind !== "lost" && phase.kind !== "loading" && (
        <div className="debloat-actions">
          {gateError && (
            <p role="alert" className="blocked-msg">
              {t("notif.gate_failed")}{" "}
              <button type="button" onClick={() => void refreshGate()}>
                {t("notif.retry")}
              </button>
            </p>
          )}
          {gate && !gate.open && (
            <div className="muted">
              <p>{t("notif.gate_closed")}</p>
              <ul>
                {gate.reasons.map((r) => (
                  <li key={r}>{r}</li>
                ))}
              </ul>
            </div>
          )}
          {markError && (
            <p role="alert" className="blocked-msg">
              {markError}
            </p>
          )}
          <button type="button" className="primary" disabled={!canContinue} onClick={() => void proceed()}>
            {t("notif.continue")}
          </button>
        </div>
      )}
    </div>
  );
}
