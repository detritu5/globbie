import { useEffect, useRef, useState } from "react";
import {
  applyDebloat,
  BUSY_ERROR,
  debloatPlan,
  DEVICE_LOST_PREFIX,
  markStep,
  NOT_IN_PLAN_ERROR,
  onDebloatProgress,
  safetyLabels,
  STEP_NOT_READY_ERROR,
  stepGate,
  type ApplyOutcome,
  type DebloatPlan,
  type DebloatProgress,
  type ItemResult,
  type Level,
  type PlanItem,
  type RestoreTarget,
  type SafetyLabels,
  type TweakOutcome,
} from "../api";
import ChoiceSwitch from "../components/ChoiceSwitch";
import ExportLogsButton from "../components/ExportLogsButton";
import ForceContinue from "../components/ForceContinue";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import { SafetyBadge, SafetyLegend } from "../components/SafetyBadge";
import RestoreResult, { type Restore } from "../components/RestoreResult";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { lostMessage, runRestore } from "../state/restore";
import { isAlertStop, restoreClean, useStore } from "../state/store";
import PhoneUninstall from "./PhoneUninstall";

type Phase =
  | { kind: "loading" }
  | { kind: "plan_failed"; detail: string }
  /** Se perdió el móvil o no es el de la copia: hay que volver a «Conectar el móvil». */
  | { kind: "lost"; message: string }
  | { kind: "review"; plan: DebloatPlan; notice?: string }
  | { kind: "confirm"; plan: DebloatPlan }
  | { kind: "applying"; plan: DebloatPlan; progress?: DebloatProgress }
  /** Hay una alerta roja o un fallo del historial sin resolver (de antes de entrar): sin plan. */
  | { kind: "stopped" }
  | { kind: "done"; plan: DebloatPlan; outcome: ApplyOutcome };

/** Etiquetas de UAD-ng: llegan aparte, para no retrasar la lista. */
type Safety = { kind: "loading" } | { kind: "ready"; labels: SafetyLabels["labels"] } | { kind: "unavailable" };

const TIERS = [1, 2, 3] as const;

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
  safety,
  selected,
  onToggle,
}: {
  it: PlanItem;
  level: Level;
  safety: Safety;
  selected: boolean;
  onToggle: () => void;
}) {
  const name = nameOf(it);
  const blocked = it.status.kind === "blocked" ? it.status.detail : undefined;
  // La etiqueta dice lo que va a pasar, no lo que Globbie podría hacer.
  const removing = it.status.kind === "proposed" && selected;
  return (
    <li className={`plan-row${blocked ? " blocked" : ""}`}>
      <div className="plan-main">
        <strong>{name}</strong>
        {(safety.kind === "ready" || it.system) && (
          <div className="safety-badges">
            {safety.kind === "ready" && <SafetyBadge kind={safety.labels[it.package] ?? (it.system === false ? "regular" : "unlisted")} />}
            {it.system && <SafetyBadge kind="system" />}
          </div>
        )}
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
      <span className={`tag ${removing ? it.action : "stays"}`}>
        {removing ? t(`debloat.action.${it.action}`) : blocked ? t("debloat.untouched") : t("debloat.stays")}
      </span>
      {it.status.kind === "proposed" && (
        <ChoiceSwitch
          checked={selected}
          onChange={onToggle}
          off={t("debloat.keep")}
          on={t("debloat.remove")}
          label={t("debloat.remove_aria", { name })}
        />
      )}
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

type DebloatFilter = "all" | "selected" | "blocked";

function matchesDebloatQuery(it: PlanItem, needle: string): boolean {
  if (!needle) return true;
  const hay = `${it.name ?? ""} ${it.package} ${it.notes ?? ""}`.toLowerCase();
  return hay.includes(needle);
}

function matchesDebloatFilter(
  it: PlanItem,
  needle: string,
  filter: DebloatFilter,
  selected: Set<string>,
): boolean {
  if (!matchesDebloatQuery(it, needle)) return false;
  if (filter === "selected") return it.status.kind === "proposed" && selected.has(it.package);
  if (filter === "blocked") return it.status.kind === "blocked";
  return true;
}

function Review({
  plan,
  level,
  safety,
  retrySafety,
  selected,
  toggle,
  query,
  setQuery,
  filter,
  setFilter,
}: {
  plan: DebloatPlan;
  level: Level;
  safety: Safety;
  retrySafety: () => void;
  selected: Set<string>;
  toggle: (pkg: string) => void;
  query: string;
  setQuery: (query: string) => void;
  filter: DebloatFilter;
  setFilter: (filter: DebloatFilter) => void;
}) {
  const items = visible(plan.items, level);
  const needle = query.trim().toLowerCase();
  const filtering = needle.length > 0 || filter !== "all";

  const matchesFilter = (it: PlanItem) => matchesDebloatFilter(it, needle, filter, selected);

  const tiers = TIERS.filter((tier) => level !== "novato" || tier < 3)
    .map((tier) => {
      const all = items.filter((it) => it.tier === tier);
      const rows = all.filter(
        (it) => (it.status.kind === "proposed" || it.status.kind === "blocked") && matchesFilter(it),
      );
      const notPresent = all.filter((it) => it.status.kind === "not_present");
      const alreadyDone = all.filter((it) => it.status.kind === "already_done");
      return { tier, all, rows, notPresent, alreadyDone };
    })
    .filter((g) => (filtering ? g.rows.length > 0 : g.all.length > 0));

  return (
    <>
      {items.length > 0 && (
        <div className="filter-bar">
          <input
            type="search"
            className="filter-input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("debloat.search_placeholder")}
            aria-label={t("debloat.search_aria")}
          />
          <div className="filter-chips" role="group" aria-label={t("debloat.search_aria")}>
            {(["all", "selected", "blocked"] as const).map((kind) => (
              <button
                key={kind}
                type="button"
                className="filter-chip"
                aria-pressed={filter === kind}
                onClick={() => setFilter(kind)}
              >
                {t(`debloat.filter_${kind}`)}
              </button>
            ))}
          </div>
        </div>
      )}

      {items.length > 0 && <SafetyLegend />}
      {items.length > 0 && safety.kind === "unavailable" && !plan.uad_missing && (
        <div role="status" className="filter-empty">
          <span className="muted">{t("safety.unavailable")}</span>
          <button type="button" onClick={retrySafety}>
            {t("debloat.retry")}
          </button>
        </div>
      )}

      {filtering && tiers.length === 0 && (
        <div className="filter-empty">
          <span className="muted">{t("debloat.filter_empty")}</span>
          <button
            type="button"
            onClick={() => {
              setQuery("");
              setFilter("all");
            }}
          >
            {t("debloat.filter_clear")}
          </button>
        </div>
      )}

      {tiers.map(({ tier, rows, notPresent, alreadyDone }) => (
        <section key={tier} className="tier-card">
          <h3>{t(`debloat.tier.${tier}`)}</h3>
          {rows.some((it) => it.status.kind === "proposed") && (
            <p className="muted tier-hint">{t(`debloat.tier_hint.${tier}`)}</p>
          )}
          {rows.length > 0 && (
            <ul className="plan-rows">
              {rows.map((it) => (
                <Row
                  key={it.package}
                  it={it}
                  level={level}
                  safety={safety}
                  selected={selected.has(it.package)}
                  onToggle={() => toggle(it.package)}
                />
              ))}
            </ul>
          )}
          {!filtering && (
            <>
              <Group title={t("debloat.not_present", { n: notPresent.length })} items={notPresent} />
              <Group title={t("debloat.already_done", { n: alreadyDone.length })} items={alreadyDone} />
            </>
          )}
        </section>
      ))}
      {!filtering && plan.kept.length > 0 && (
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
      {!filtering && (
        <section className="tier-card protected">
          <h3>
            <LockIcon /> {plural("debloat.protected", plan.protected_count)}
          </h3>
          <p className="muted">{t("debloat.protected_hint")}</p>
        </section>
      )}
    </>
  );
}

function Results({
  plan,
  outcome,
  level,
  phoneResults,
}: {
  plan: DebloatPlan;
  outcome: ApplyOutcome;
  level: Level;
  /** Lo que pasó después con las apps que esperaban al móvil, por paquete. */
  phoneResults: Map<string, ItemResult>;
}) {
  if (outcome.results.length === 0) return null;
  const names = new Map(plan.items.map((it) => [it.package, nameOf(it)]));
  return (
    <ul className="results" aria-label={t("debloat.results")}>
      {outcome.results.map(([pkg, first]) => {
        const r = phoneResults.get(pkg) ?? first;
        return (
          <li key={pkg} data-result={r.kind}>
            <span>{names.get(pkg) ?? pkg}</span>
            <span className="muted">{resultText(r, level)}</span>
          </li>
        );
      })}
    </ul>
  );
}

/** Paquetes de la capa 3 (segundo plano restringido) que quedaron limitados y los que no. */
function layer3Counts(l3: TweakOutcome): { limited: number; failed: number } {
  const state = new Map<string, boolean>();
  for (const [tw, r] of l3.results) {
    if (tw.kind !== "app_op") continue;
    const ok = r.kind === "applied" || r.kind === "already_done";
    state.set(tw.detail.package, (state.get(tw.detail.package) ?? true) && ok);
  }
  const all = [...state.values()];
  return { limited: all.filter(Boolean).length, failed: all.filter((v) => !v).length };
}

/** Resumen corto de la capa 3: apps protegidas a las que se limitó el segundo plano. */
function Layer3({ outcome }: { outcome: TweakOutcome | null }) {
  if (!outcome) return null;
  const { limited, failed } = layer3Counts(outcome);
  if (limited === 0 && failed === 0) return null;
  return (
    <section className="tier-card layer3">
      {limited > 0 && <p>{plural("debloat.layer3", limited)}</p>}
      {failed > 0 && <p className="blocked-msg">{plural("debloat.layer3_failed", failed)}</p>}
      <p className="muted">{t("debloat.layer3_hint")}</p>
    </section>
  );
}

export default function Debloat() {
  const level = useStore((s) => s.level);
  const lastStop = useStore((s) => s.lastStop);
  // Con una parada sin resolver no se prepara otro plan ni se ofrece «Aplicar».
  const [phase, setPhase] = useState<Phase>(() =>
    useStore.getState().lastStop ? { kind: "stopped" } : { kind: "loading" },
  );
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<DebloatFilter>("all");
  const [safety, setSafety] = useState<Safety>({ kind: "loading" });
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  const [phoneResults, setPhoneResults] = useState<Map<string, ItemResult>>(new Map());
  const [phoneRunning, setPhoneRunning] = useState(false);
  /** Por qué el PC no deja dar la limpieza por hecha (motivos de la puerta o el error). */
  const [notReady, setNotReady] = useState<string[]>([]);
  /** Cierra el paso a una segunda orden mientras corre la primera (doble clic). */
  const busy = useRef(false);
  const loadId = useRef(0);

  const clearFilter = () => {
    setQuery("");
    setFilter("all");
  };

  /** Solo informan: si no llegan, la limpieza funciona igual. */
  const loadSafety = async (plan: DebloatPlan) => {
    const id = loadId.current;
    setSafety({ kind: "loading" });
    let next: Safety = { kind: "unavailable" };
    try {
      const r = await safetyLabels(plan.items.map((it) => it.package));
      if (r?.available) next = { kind: "ready", labels: r.labels };
    } catch {
      // Se queda en «no disponible».
    }
    if (id === loadId.current) setSafety(next);
  };

  const load = async (notice?: string) => {
    const id = ++loadId.current;
    clearFilter();
    setPhase({ kind: "loading" });
    try {
      const plan = await debloatPlan();
      if (id !== loadId.current) return;
      setSelected(initialSelection(plan));
      setPhase({ kind: "review", plan, notice });
      void loadSafety(plan);
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost", message: t("debloat.lost") });
      else setPhase({ kind: "plan_failed", detail: msg });
    }
  };

  useEffect(() => {
    if (!useStore.getState().lastStop) void load();
    return () => {
      loadId.current++;
    };
  }, []);

  // El nivel cambió (y el PC ya lo guardó) mientras se revisa la lista: la lista es la del
  // nivel guardado, así que se vuelve a pedir. Aplicando, con el resultado o con una parada,
  // no se toca.
  const levelSaved = useStore((s) => s.levelSaved);
  const seenLevelSave = useRef(levelSaved);
  useEffect(() => {
    if (levelSaved === seenLevelSave.current) return;
    seenLevelSave.current = levelSaved;
    if (["loading", "review", "confirm", "plan_failed"].includes(phase.kind)) void load();
  }, [levelSaved]);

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

  /** Hay algo que quitar en este nivel, aunque el usuario lo mantenga todo. */
  const canRemove = (plan: DebloatPlan) => visible(plan.items, level).some((it) => it.status.kind === "proposed");

  /** En «Quitar» que el filtro no deja ver y que se quitarían igual al aplicar. */
  const hiddenChosen = (plan: DebloatPlan) => {
    const packages = new Set(chosen(plan));
    const needle = query.trim().toLowerCase();
    return plan.items.filter(
      (it) => packages.has(it.package) && !matchesDebloatFilter(it, needle, filter, selected),
    ).length;
  };

  const apply = async (plan: DebloatPlan) => {
    if (busy.current) return;
    busy.current = true;
    useStore.getState().setWriting(true);
    const packages = chosen(plan);
    setPhoneResults(new Map());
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
      const lost = lostMessage(outcome.stopped, t("debloat.lost_applying"));
      setRestore({ kind: "idle" });
      if (isAlertStop(outcome.stopped))
        useStore.getState().raiseStop(outcome.stopped, outcome.batches.at(-1));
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
      useStore.getState().setWriting(false);
    }
  };

  const restoreNow = async (target: RestoreTarget) => {
    if (busy.current) return;
    busy.current = true;
    setRestore({ kind: "working" });
    try {
      const run = await runRestore(target, { lostStopped: t("debloat.lost_applying"), lost: t("debloat.lost") });
      if (run.kind === "lost") {
        setRestore({ kind: "idle" });
        setPhase({ kind: "lost", message: run.message });
      } else setRestore(run);
    } finally {
      busy.current = false;
    }
  };

  /** El PC guarda la limpieza como hecha (para reanudar) y solo entonces se pasa al paso 7. */
  const proceed = async () => {
    if (busy.current) return;
    busy.current = true;
    setNotReady([]);
    try {
      await markStep("debloat", "done");
      useStore.getState().completeDebloat();
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) {
        setPhase({ kind: "lost", message: t("debloat.lost") });
        return;
      }
      let reasons = [t("bypass.mark_failed", { detail: msg })];
      if (msg === STEP_NOT_READY_ERROR) {
        try {
          const gate = await stepGate("debloat");
          if (gate.reasons.length > 0) reasons = gate.reasons;
        } catch {
          // Sin motivos detallados queda el error general.
        }
      }
      setNotReady(reasons);
    } finally {
      busy.current = false;
    }
  };

  const continueButton = (disabled = false) => (
    <>
      {notReady.length > 0 && (
        <div role="alert" className="blocked-msg">
          <p>{t("bypass.gate_closed")}</p>
          <ul>
            {notReady.map((r) => (
              <li key={r}>{r}</li>
            ))}
          </ul>
        </div>
      )}
      <button type="button" className="primary" disabled={disabled} onClick={() => void proceed()}>
        {t("debloat.report")}
      </button>
      {notReady.length > 0 && !lastStop && (
        <ForceContinue step="debloat" disabled={disabled} onDone={() => useStore.getState().completeDebloat()} />
      )}
    </>
  );

  const stopped = phase.kind === "done" ? phase.outcome.stopped : null;
  // Apps de /data/preload que esperan a que el usuario las desinstale en el móvil. Los nombres
  // salen del plan por paquete (el orden de los resultados no es el del plan).
  const waiting =
    phase.kind === "done" && stopped === null
      ? phase.outcome.results
          .filter(([, r]) => r.kind === "waiting_on_phone")
          .map(([pkg]) => ({
            package: pkg,
            name: phase.plan.items.find((it) => it.package === pkg)?.name ?? pkg,
          }))
      : [];
  // En una parada por alerta roja o por el historial, el aviso fijo deja paso al panel.
  const showNotice = lastStop === null;
  const showStop = lastStop !== null && (phase.kind === "done" || phase.kind === "stopped");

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
          {phase.plan.generic && <p className="muted">{t("debloat.generic")}</p>}
          {phase.plan.generic && phase.plan.uad_missing && (
            <div role="alert" className="debloat-warn">
              <p>{t("debloat.uad_missing")}</p>
              {phase.kind === "review" && (
                <button type="button" onClick={() => void load()}>
                  {t("debloat.retry")}
                </button>
              )}
            </div>
          )}
          <Review
            plan={phase.plan}
            level={level}
            safety={safety}
            retrySafety={() => void loadSafety(phase.plan)}
            selected={selected}
            toggle={toggle}
            query={query}
            setQuery={setQuery}
            filter={filter}
            setFilter={setFilter}
          />
          <div className="debloat-actions">
            {hiddenChosen(phase.plan) > 0 && (
              <div role="status" className="filter-hidden-warn">
                <span>{plural("debloat.hidden_selected", hiddenChosen(phase.plan))}</span>
                <button type="button" onClick={clearFilter}>
                  {t("debloat.filter_clear")}
                </button>
              </div>
            )}
            {chosen(phase.plan).length === 0 && (
              <p className="muted">{t(canRemove(phase.plan) ? "debloat.all_kept" : "debloat.nothing")}</p>
            )}
            {phase.kind === "review" ? (
              <>
                <button
                  type="button"
                  className="primary"
                  disabled={chosen(phase.plan).length === 0}
                  onClick={() => setPhase({ kind: "confirm", plan: phase.plan })}
                >
                  {plural("debloat.apply", chosen(phase.plan).length)}
                </button>
                {/* Nada que aplicar: el paso se puede dar por hecho sin tocar el móvil. */}
                {chosen(phase.plan).length === 0 && lastStop === null && continueButton()}
              </>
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

      {showStop && (
        <StopPanel
          stop={lastStop.stop}
          level={level}
          lastBatch={lastStop.stop.kind === "red_alert" ? lastStop.lastBatch : undefined}
          working={restore.kind === "working"}
          onRestore={(target) => void restoreNow(target)}
        />
      )}

      {phase.kind === "stopped" && (
        <>
          <RestoreResult restore={restore} alerted={showStop} />
          {lastStop === null && restoreLeftPhoneOk(restore) && continueButton()}
        </>
      )}

      {phase.kind === "done" && (
        <>
          <RestoreResult restore={restore} alerted={showStop} />
          <Results plan={phase.plan} outcome={phase.outcome} level={level} phoneResults={phoneResults} />
          <Layer3 outcome={phase.outcome.layer3} />
          {waiting.length > 0 && (
            <PhoneUninstall
              apps={waiting}
              onBlocking={setPhoneRunning}
              onResult={(pkg, r) => setPhoneResults((m) => new Map(m).set(pkg, r))}
            />
          )}
          {lastStop === null && (stopped === null || restoreLeftPhoneOk(restore)) && continueButton(phoneRunning)}
        </>
      )}
    </div>
  );
}

/** Tras restaurar, el móvil pasó la comprobación: se puede ir al informe (que decide). */
function restoreLeftPhoneOk(r: Restore): boolean {
  return r.kind === "done" && restoreClean(r.outcome);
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
