import { useCallback, useEffect, useRef, useState } from "react";
import {
  applyBypass,
  BUSY_ERROR,
  bypassPlan,
  DEVICE_LOST_PREFIX,
  installerBypassGuides,
  markStep,
  onTweakProgress,
  stepGate,
  type BypassItem,
  type BypassOutcome,
  type BypassPlan,
  type DebloatProgress,
  type Gate,
  type ItemResult,
  type ItemStatus,
  type Level,
  type RestoreTarget,
  type StopReason,
  type Tweak,
  type TweakResult,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import RestoreResult, { type Restore } from "../components/RestoreResult";
import StepGuides from "../components/StepGuides";
import ForceContinue from "../components/ForceContinue";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { lostMessage, runRestore } from "../state/restore";
import { resultFor, tweakResultText } from "../state/tweaks";
import { isAlertStop, restoreClean, useStore } from "../state/store";

/** Los dos permisos de segundo plano del blindaje, tras la fila de Doze. */
const SHIELD_OPS = ["RUN_IN_BACKGROUND", "RUN_ANY_IN_BACKGROUND"] as const;

type Phase =
  | { kind: "loading" }
  | { kind: "plan_failed"; detail: string }
  | { kind: "lost"; message: string }
  | { kind: "review"; plan: BypassPlan; notice?: string }
  | { kind: "applying"; plan: BypassPlan; progress?: DebloatProgress }
  /** Hay una alerta roja o un fallo del historial sin resolver (de antes de entrar): sin plan. */
  | { kind: "stopped" }
  | { kind: "done"; plan: BypassPlan; outcome: BypassOutcome };

/** Una fila de la pantalla: lo que se ve de cada elemento del plan, en el orden del plan. */
interface Row {
  key: string;
  title: string;
  what: string;
  /** Orden exacta y la de deshacer (solo desde Intermedio). */
  command: string;
  undo: string;
  status: ItemStatus;
  /** Cómo encontrar su resultado en la respuesta. */
  find: { tweak: Tweak } | { freeze: string };
}

function buildRows(plan: BypassPlan): Row[] {
  // `n`: orden dentro de su clase (los ajustes cuentan desde 1; las filas de InstallerX, desde 0).
  let flagN = 0;
  let shieldN = 0;
  return plan.items.map(([item, status], i) => {
    const n = item.kind === "flag" ? ++flagN : item.kind === "shield" ? shieldN++ : 0;
    return rowOf(item, status, i, n);
  });
}

function rowOf(item: BypassItem, status: ItemStatus, i: number, n: number): Row {
  switch (item.kind) {
    case "flag": {
      const f = item.detail;
      const base = `adb shell settings put ${f.namespace} ${f.key}`;
      return {
        key: `${i}`,
        title: t("bypass.flag", { n }),
        what: f.purpose,
        command: `${base} ${f.target_value}`,
        undo: `${base} ${f.default_rollback_value}`,
        status,
        find: { tweak: { kind: "setting", detail: { namespace: f.namespace, key: f.key, value: f.target_value } } },
      };
    }
    case "freeze": {
      const pkg = item.detail.package;
      const name = item.detail.name ?? t("bypass.freeze_default_name");
      return {
        key: `${i}`,
        title: t("bypass.freeze", { name }),
        what: t("bypass.freeze_what", { name }),
        command: `adb shell pm disable-user --user 0 ${pkg}`,
        undo: `adb shell pm enable --user 0 ${pkg}`,
        status,
        find: { freeze: pkg },
      };
    }
    case "firewall":
      return {
        key: `${i}`,
        title: t("bypass.firewall"),
        what: t("bypass.firewall_what"),
        command: "adb shell cmd connectivity set-chain3-enabled true",
        undo: `adb shell cmd connectivity set-chain3-enabled <${t("bypass.undo_original")}>`,
        status,
        find: { tweak: { kind: "firewall" } },
      };
    case "network_block": {
      const pkg = item.detail.package;
      return {
        key: `${i}`,
        title: t("bypass.network_block", { name: item.detail.name ?? pkg }),
        what: t("bypass.network_block_what"),
        command: `adb shell cmd connectivity set-package-networking-enabled false ${pkg}`,
        undo: `adb shell cmd connectivity set-package-networking-enabled true ${pkg}`,
        status,
        find: { tweak: { kind: "network_block", detail: { package: pkg } } },
      };
    }
    case "shield": {
      // Las tres filas de InstallerX apuntan al mismo paquete: solo las separa su orden en el plan
      // (Doze, RUN_IN_BACKGROUND, RUN_ANY_IN_BACKGROUND).
      const pkg = item.detail.package;
      const title = t(`bypass.shield.${n}`);
      const what = t(`bypass.shield.${n}_what`);
      if (n === 0) {
        return {
          key: `${i}`, title, what, status,
          command: `adb shell dumpsys deviceidle whitelist +${pkg}`,
          undo: `adb shell dumpsys deviceidle whitelist -${pkg}`,
          find: { tweak: { kind: "doze_allow", detail: { package: pkg } } },
        };
      }
      const op = SHIELD_OPS[n - 1];
      return {
        key: `${i}`, title, what, status,
        command: `adb shell cmd appops set ${pkg} ${op} allow`,
        undo: `adb shell cmd appops set ${pkg} ${op} <${t("bypass.undo_original")}>`,
        find: { tweak: { kind: "app_op", detail: { package: pkg, op, mode: "allow" } } },
      };
    }
  }
}

const isProposed = (s: ItemStatus) => s.kind === "proposed";
/** Lo que la capa del fabricante no deja cambiar sin root (visto en un móvil real). */
const isRefused = (s: ItemStatus) => s.kind === "blocked" && s.detail === "refused_by_rom";

function statusTag(s: ItemStatus): string {
  switch (s.kind) {
    case "proposed":
    case "already_done":
    case "not_present":
      return t(`tweak.status.${s.kind}`);
    case "blocked":
      return t(`rejection.${s.detail}`);
  }
}

function freezeResultText(r: ItemResult | undefined, level: Level): string {
  if (!r) return t("tweak.result.missing");
  switch (r.kind) {
    case "uninstalled":
    case "disabled":
    case "disabled_fallback":
      return t("tweak.result.applied");
    case "already_done":
      return t("tweak.result.already_done");
    case "rejected":
      return `${t("tweak.result.rejected")}: ${t(`rejection.${r.detail}`)}`;
    case "failed":
      return level === "novato" ? t("tweak.result.failed") : `${t("tweak.result.failed")}: ${r.detail}`;
    default:
      return t(`result.${r.kind}`);
  }
}

function rowResult(row: Row, outcome: BypassOutcome, level: Level): string {
  if ("freeze" in row.find) {
    const pkg = row.find.freeze;
    return freezeResultText(outcome.freeze?.results.find(([p]) => p === pkg)?.[1], level);
  }
  const r: TweakResult | undefined = resultFor(outcome.tweaks, row.find.tweak);
  return tweakResultText(r, level);
}

/** La parada del paso y el lote en que ocurrió (el congelado y los ajustes tienen lotes aparte). */
function stopOf(o: BypassOutcome): { stop: StopReason | null; lastBatch?: number } {
  if (o.freeze?.stopped) return { stop: o.freeze.stopped, lastBatch: o.freeze.batches.at(-1) };
  return { stop: o.tweaks.stopped, lastBatch: o.tweaks.batches.at(-1) };
}

export default function InstallerBypass() {
  const level = useStore((s) => s.level);
  const profileId = useStore((s) =>
    s.device && "profile_match" in s.device && s.device.profile_match.kind !== "no_profile"
      ? s.device.profile_match.profile_id
      : undefined,
  );
  const lastStop = useStore((s) => s.lastStop);
  const [phase, setPhase] = useState<Phase>(() =>
    useStore.getState().lastStop ? { kind: "stopped" } : { kind: "loading" },
  );
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  const [gate, setGate] = useState<Gate>();
  const [gateError, setGateError] = useState(false);
  const [markError, setMarkError] = useState<string>();
  const busy = useRef(false);
  const loadId = useRef(0);
  const mounted = useRef(true);

  const refreshGate = useCallback(async () => {
    try {
      const g = await stepGate("installer_bypass");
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
      const plan = await bypassPlan();
      if (id !== loadId.current) return;
      setPhase({ kind: "review", plan, notice });
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      setPhase(msg.startsWith(DEVICE_LOST_PREFIX) ? { kind: "lost", message: t("bypass.lost") } : { kind: "plan_failed", detail: msg });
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

  // Avance de los ajustes (el evento también lo usan los pasos 4 y 7): solo mientras esta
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

  const apply = async (plan: BypassPlan) => {
    if (busy.current) return;
    busy.current = true;
    useStore.getState().setWriting(true);
    setPhase({ kind: "applying", plan });
    try {
      const outcome = await applyBypass();
      if (!mounted.current) return;
      const { stop, lastBatch } = stopOf(outcome);
      const lost = lostMessage(stop, t("tweak.lost_applying"));
      setRestore({ kind: "idle" });
      if (isAlertStop(stop)) useStore.getState().raiseStop(stop, lastBatch);
      if (lost) setPhase({ kind: "lost", message: lost });
      else setPhase({ kind: "done", plan, outcome });
      void refreshGate();
    } catch (e) {
      if (!mounted.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("bypass.lost") });
      else if (msg === BUSY_ERROR) setPhase({ kind: "review", plan, notice: t("bypass.busy") });
      else setPhase({ kind: "review", plan, notice: t("bypass.apply_failed", { detail: msg }) });
    } finally {
      busy.current = false;
      useStore.getState().setWriting(false);
    }
  };

  const restoreNow = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    setRestore({ kind: "working" });
    try {
      const run = await runRestore(target, { lostStopped: t("tweak.lost_applying"), lost: t("bypass.lost") });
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
      await markStep("installer_bypass", "done");
      useStore.getState().completeInstallerBypass();
    } catch (e) {
      if (mounted.current) setMarkError(t("bypass.mark_failed", { detail: detail(e) }));
    }
  };

  const alerted = lastStop !== null;
  const showStop = alerted && (phase.kind === "done" || phase.kind === "stopped");
  const working = restore.kind === "working";
  const canContinue =
    !!gate?.open && !alerted && phase.kind !== "applying" && phase.kind !== "loading" && phase.kind !== "lost" && !working;
  const missingInstallerX =
    phase.kind === "review" &&
    (() => {
      const shields = phase.plan.items.filter(([it]) => it.kind === "shield");
      return shields.length > 0 && shields.every(([, s]) => s.kind === "not_present");
    })();
  const hasApplyPrimary =
    phase.kind === "review" &&
    !alerted &&
    !missingInstallerX &&
    phase.plan.items.some(([, s]) => isProposed(s));

  return (
    <div className="debloat installer-bypass">
      <p className="muted">{t("bypass.intro")}</p>

      {phase.kind === "loading" && (
        <>
          <div role="progressbar" aria-label={t("bypass.loading")} className="progress indeterminate" />
          <p className="muted">{t("bypass.loading")}</p>
        </>
      )}

      {phase.kind === "plan_failed" && (
        <div role="alert">
          <p>{t("bypass.plan_failed")}</p>
          {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("bypass.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}

      {phase.kind === "review" && (
        <Review
          plan={phase.plan}
          notice={phase.notice}
          level={level}
          disabled={alerted}
          onApply={() => void apply(phase.plan)}
        />
      )}

      {phase.kind === "applying" && <Applying progress={phase.progress} />}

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

      {phase.kind === "done" && <Results plan={phase.plan} outcome={phase.outcome} level={level} />}

      {(phase.kind === "review" || phase.kind === "done") && (
        <StepGuides
          load={installerBypassGuides}
          profileId={profileId}
          level={level}
          title={t("bypass.guides_title")}
          onConfirmed={() => void refreshGate()}
        />
      )}

      {phase.kind !== "lost" && phase.kind !== "loading" && (
        <div className="debloat-actions">
          {gateError && (
            <p role="alert" className="blocked-msg">
              {t("bypass.gate_failed")}{" "}
              <button type="button" onClick={() => void refreshGate()}>
                {t("bypass.retry")}
              </button>
            </p>
          )}
          {gate && !gate.open && (
            <div className="muted">
              <p>{t("bypass.gate_closed")}</p>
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
          <button
            type="button"
            className={canContinue && !hasApplyPrimary && !missingInstallerX && phase.kind !== "plan_failed" ? "primary" : undefined}
            disabled={!canContinue}
            onClick={() => void proceed()}
          >
            {t("bypass.continue")}
          </button>
          {gate && !gate.open && !alerted && (
            <ForceContinue
              step="installer_bypass"
              disabled={working || phase.kind === "applying"}
              onDone={() => useStore.getState().completeInstallerBypass()}
            />
          )}
        </div>
      )}
    </div>
  );
}

function Review({
  plan,
  notice,
  level,
  disabled,
  onApply,
}: {
  plan: BypassPlan;
  notice?: string;
  level: Level;
  disabled: boolean;
  onApply: () => void;
}) {
  const all = buildRows(plan);
  const rows = all.filter((r) => !isRefused(r.status));
  const refused = all.filter((r) => isRefused(r.status));
  const shields = plan.items.filter(([it]) => it.kind === "shield");
  // Sin InstallerX el paso no hace nada: la puerta lo explica y hay que volver al paso 4.
  const missingInstallerX = shields.length > 0 && shields.every(([, s]) => s.kind === "not_present");
  const todo = rows.filter((r) => isProposed(r.status)).length;
  return (
    <>
      {notice && (
        <p role="alert" className="debloat-warn">
          {notice}
        </p>
      )}
      {missingInstallerX && (
        <section className="tier-card" role="alert">
          <h3>{t("bypass.missing_title")}</h3>
          <p>{t("bypass.missing")}</p>
          <button type="button" className="primary" onClick={() => useStore.getState().backToInstallApps()}>
            {t("bypass.back_to_install")}
          </button>
        </section>
      )}
      {rows.length === 0 ? (
        <p className="muted">{t("bypass.nothing")}</p>
      ) : (
        <section className="tier-card">
          <h3>{t("bypass.title")}</h3>
          <ul className="plan-rows">
            {rows.map((r) => (
              <li key={r.key} className={`plan-row${r.status.kind === "blocked" ? " blocked" : ""}`}>
                <div className="plan-main">
                  <strong>{r.title}</strong>
                  <p className="muted">{t("tweak.what", { what: r.what })}</p>
                  {level !== "novato" && (
                    <dl className="plan-tech">
                      <dd>
                        <code>{r.command}</code>
                      </dd>
                      <dd>
                        {t("tweak.undo")} <code>{r.undo}</code>
                      </dd>
                    </dl>
                  )}
                </div>
                <span className="tag">{statusTag(r.status)}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {!missingInstallerX && todo > 0 && (
        <div className="debloat-actions">
          <button type="button" className={!disabled ? "primary" : undefined} disabled={disabled} onClick={onApply}>
            {t("bypass.apply")}
          </button>
        </div>
      )}
      {refused.length > 0 && (
        <section className="tier-card refused">
          <h3>{t("bypass.refused_title")}</h3>
          <p className="muted">{t("bypass.refused_intro")}</p>
          <ul className="plan-rows" aria-label={t("bypass.refused_title")}>
            {refused.map((r) => (
              <li key={r.key} className="plan-row blocked">
                <div className="plan-main">
                  <strong>{r.title}</strong>
                  <p className="muted">{t("tweak.what", { what: r.what })}</p>
                  {level !== "novato" && (
                    <dl className="plan-tech">
                      <dd>
                        <code>{r.command}</code>
                      </dd>
                    </dl>
                  )}
                </div>
                <span className="tag">{t("bypass.refused_tag")}</span>
              </li>
            ))}
          </ul>
          <p className="muted">{t("bypass.never_touched")}</p>
        </section>
      )}
    </>
  );
}

function Applying({ progress }: { progress?: DebloatProgress }) {
  return (
    <div className="applying">
      {progress ? (
        <>
          <div
            role="progressbar"
            aria-label={t("bypass.applying")}
            aria-valuemin={0}
            aria-valuemax={progress.total}
            aria-valuenow={progress.done}
            className="progress determinate"
          >
            <span style={{ width: `${progress.total ? (100 * progress.done) / progress.total : 0}%` }} />
          </div>
          <p>{t("tweak.progress", { batch: progress.batch, batches: progress.batches, name: progress.package })}</p>
        </>
      ) : (
        <>
          <div role="progressbar" aria-label={t("bypass.applying")} className="progress indeterminate" />
          <p className="muted">{t("bypass.starting")}</p>
        </>
      )}
    </div>
  );
}

function Results({ plan, outcome, level }: { plan: BypassPlan; outcome: BypassOutcome; level: Level }) {
  const rows = buildRows(plan).filter((r) => isProposed(r.status));
  if (rows.length === 0) return null;
  return (
    <ul className="results" aria-label={t("bypass.results")}>
      {rows.map((r) => (
        <li key={r.key}>
          <span>{r.title}</span>
          <span className="muted">{rowResult(r, outcome, level)}</span>
        </li>
      ))}
    </ul>
  );
}
