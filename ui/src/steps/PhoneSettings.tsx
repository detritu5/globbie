import { useCallback, useEffect, useRef, useState } from "react";
import {
  confirmGuide,
  DEVICE_LOST_PREFIX,
  getGuide,
  getProgress,
  manualRules,
  markStep,
  notificationsPlan,
  phoneSettingsGuides,
  stepGate,
  type Gate,
  type GuideRef,
  type ManualRules,
} from "../api";
import AutostartList from "../components/AutostartList";
import ExportLogsButton from "../components/ExportLogsButton";
import ForceContinue from "../components/ForceContinue";
import LostPanel from "../components/LostPanel";
import SlideViewer from "../guides/SlideViewer";
import { guideListTitle } from "../guides/localize";
import type { GuideDto } from "../guides/types";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { mergeRules } from "../state/rules";
import { useStore } from "../state/store";

/** La guía que se repite por cada app de las «4 reglas manuales». */
const RULES_GUIDE = "reglas-notificaciones";

type Phase =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "lost" }
  | { kind: "ready"; guides: GuideRef[] };

/** Apps de las reglas manuales: `failed` si la lista puede estar incompleta. */
interface Rules {
  apps: ManualRules[];
  failed: boolean;
  /** Detalle del último reintento fallido. */
  retryError?: string;
  /** El usuario aceptó seguir con la lista parcial. */
  acceptPartial: boolean;
}

/** Guía abierta en el visor; `app` es la posición en la lista de apps de la guía de las 4 reglas. */
interface Viewer {
  guide: GuideDto;
  app: number;
}

/**
 * Paso 8. Guías en el móvil con «Abrir», «Comprobar» y cuenta atrás. La puerta se abre cuando
 * todas las guías del perfil están confirmadas.
 */
export default function PhoneSettings() {
  const level = useStore((s) => s.level);
  const profileId = useStore((s) =>
    s.device && "profile_match" in s.device && s.device.profile_match.kind !== "no_profile"
      ? s.device.profile_match.profile_id
      : undefined,
  );
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [done, setDone] = useState<Set<string>>(new Set());
  const [rules, setRules] = useState<Rules>({ apps: [], failed: false, acceptPartial: false });
  const [rulesLoaded, setRulesLoaded] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [viewer, setViewer] = useState<Viewer>();
  const [opening, setOpening] = useState<string>();
  const [guideError, setGuideError] = useState<string>();
  const [confirming, setConfirming] = useState(false);
  const [confirmError, setConfirmError] = useState<string>();
  const [gate, setGate] = useState<Gate>();
  const [gateError, setGateError] = useState(false);
  const [markError, setMarkError] = useState<string>();
  const loadId = useRef(0);
  const mounted = useRef(true);

  const refreshGate = useCallback(async () => {
    try {
      const g = await stepGate("phone_settings");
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

  /** Las apps de la guía de las 4 reglas: las del paso 7, igual que las enseña ese paso. */
  const loadRules = useCallback(async (): Promise<Rules & { error?: string }> => {
    const [fromJournal, plan] = await Promise.allSettled([manualRules(), notificationsPlan()]);
    const failure = fromJournal.status === "rejected" ? fromJournal : plan.status === "rejected" ? plan : undefined;
    const apps = mergeRules(
      fromJournal.status === "fulfilled" ? fromJournal.value : [],
      plan.status === "fulfilled" ? plan.value : { rows: [], user_apps: [], system_apps: [], refused_ops: [] },
    );
    return { apps, failed: failure !== undefined, error: failure ? detail(failure.reason) : undefined, acceptPartial: false };
  }, []);

  const load = useCallback(async () => {
    const id = ++loadId.current;
    setPhase({ kind: "loading" });
    setRulesLoaded(false);
    try {
      const [guides, progress] = await Promise.all([phoneSettingsGuides(), getProgress()]);
      if (id !== loadId.current) return;
      setDone(new Set(progress.guides_done));
      setPhase({ kind: "ready", guides });
      void refreshGate();
      if (guides.some((g) => g.id === RULES_GUIDE)) {
        const r = await loadRules();
        if (id !== loadId.current) return;
        setRules({ apps: r.apps, failed: r.failed, retryError: undefined, acceptPartial: false });
        setRulesLoaded(true);
      }
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      setPhase(msg.startsWith(DEVICE_LOST_PREFIX) ? { kind: "lost" } : { kind: "failed", detail: msg });
    }
  }, [loadRules, refreshGate]);

  useEffect(() => {
    mounted.current = true;
    void load();
    return () => {
      mounted.current = false;
      loadId.current++;
    };
  }, [load]);

  const retryRules = async () => {
    setRetrying(true);
    try {
      const r = await loadRules();
      if (!mounted.current) return;
      setRules({ apps: r.apps, failed: r.failed, retryError: r.error, acceptPartial: false });
    } finally {
      if (mounted.current) setRetrying(false);
    }
  };

  const openGuide = async (id: string) => {
    if (!profileId) {
      setGuideError(t("ps.no_profile"));
      return;
    }
    setGuideError(undefined);
    setConfirmError(undefined);
    setOpening(id);
    try {
      const guide = await getGuide(profileId, id);
      if (mounted.current) setViewer({ guide, app: 0 });
    } catch (e) {
      if (mounted.current) setGuideError(t("ps.guide_failed", { detail: detail(e) }));
    } finally {
      if (mounted.current) setOpening(undefined);
    }
  };

  /** Termina una guía: el PC la guarda como confirmada. */
  const confirm = async (id: string) => {
    setConfirming(true);
    setConfirmError(undefined);
    try {
      const p = await confirmGuide(id);
      if (!mounted.current) return;
      setDone(new Set(p.guides_done));
      setViewer(undefined);
      void refreshGate();
    } catch (e) {
      if (mounted.current) setConfirmError(t("ps.confirm_failed", { detail: detail(e) }));
    } finally {
      if (mounted.current) setConfirming(false);
    }
  };

  const finishSlides = (v: Viewer) => {
    if (v.guide.id === RULES_GUIDE && v.app < rules.apps.length - 1) {
      setViewer({ ...v, app: v.app + 1 });
      return;
    }
    void confirm(v.guide.id);
  };

  const proceed = async (guides: GuideRef[]) => {
    setMarkError(undefined);
    const mark = guides.length === 0 ? "skipped" : "done";
    try {
      await markStep("phone_settings", mark);
      useStore.getState().completePhoneSettings(mark);
    } catch (e) {
      if (mounted.current) setMarkError(t("ps.mark_failed", { detail: detail(e) }));
    }
  };

  const rulesBlocked = rules.failed && !rules.acceptPartial;
  const rulesApp = viewer?.guide.id === RULES_GUIDE ? rules.apps[viewer.app] : undefined;

  return (
    <div className="debloat phone-settings">
      <p className="muted">{t("ps.intro")}</p>

      {phase.kind === "loading" && (
        <>
          <div role="progressbar" aria-label={t("ps.loading")} className="progress indeterminate" />
          <p className="muted">{t("ps.loading")}</p>
        </>
      )}

      {phase.kind === "failed" && (
        <div role="alert">
          <p>{t("ps.failed")}</p>
          {level !== "novato" && <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("ps.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "lost" && <LostPanel message={t("ps.lost")} />}

      {phase.kind === "ready" && phase.guides.length === 0 && <p className="muted">{t("ps.none")}</p>}

      {phase.kind === "ready" && phase.guides.length > 0 && !viewer && (
        <section className="tier-card">
          <h3>{t("ps.list_title")}</h3>
          {rules.failed && (
            <div role="alert" className="debloat-warn">
              <p>{t("ps.rules_failed")}</p>
              {rules.retryError !== undefined && <p>{t("ps.rules_retry_failed", { detail: rules.retryError })}</p>}
              <button type="button" disabled={retrying} onClick={() => void retryRules()}>
                {retrying ? t("ps.checking") : t("ps.retry")}
              </button>
              {rules.retryError !== undefined && !rules.acceptPartial && (
                <button type="button" onClick={() => setRules((r) => ({ ...r, acceptPartial: true }))}>
                  {t("ps.rules_partial")}
                </button>
              )}
            </div>
          )}
          <ul className="plan-rows" aria-label={t("ps.list_title")}>
            {phase.guides.map((g) => {
              const isDone = done.has(g.id);
              const isRules = g.id === RULES_GUIDE;
              const noApps = isRules && rulesLoaded && rules.apps.length === 0 && !rules.failed;
              return (
                <li key={g.id} className="plan-row">
                  <div className="plan-main">
                    <strong>{guideListTitle(g)}</strong>
                    {isRules && noApps && <p className="muted">{t("ps.rules_none")}</p>}
                    {isRules && !noApps && rules.apps.length > 0 && (
                      <p className="muted">{plural("ps.rules_count", rules.apps.length)}</p>
                    )}
                  </div>
                  <span className="tag">{isDone ? t("ps.done") : t("ps.pending")}</span>
                  {noApps && !isDone ? (
                    <button type="button" disabled={confirming} onClick={() => void confirm(g.id)}>
                      {t("ps.rules_confirm")}
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={opening !== undefined || (isRules && (!rulesLoaded || rulesBlocked || retrying))}
                      onClick={() => void openGuide(g.id)}
                    >
                      {isDone ? t("ps.review") : t("ps.open")}
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {viewer && (
        <section>
          <button type="button" onClick={() => setViewer(undefined)}>
            {t("ps.back")}
          </button>
          {viewer.guide.id === RULES_GUIDE && rulesApp && (
            <h3>
              {t("ps.rules_app", {
                n: viewer.app + 1,
                total: rules.apps.length,
                name: rulesApp.name ?? rulesApp.package,
              })}
            </h3>
          )}
          {viewer.guide.id === RULES_GUIDE && rulesApp && <AutostartList key={rulesApp.package} apps={[rulesApp]} />}
          <SlideViewer
            key={`${viewer.guide.id}:${viewer.app}`}
            guide={viewer.guide}
            level={level}
            pkg={rulesApp?.package}
            onFinish={() => !confirming && finishSlides(viewer)}
          />
        </section>
      )}

      {guideError && (
        <p role="alert" className="blocked-msg">
          {guideError}
        </p>
      )}
      {confirmError && (
        <p role="alert" className="blocked-msg">
          {confirmError}
        </p>
      )}

      {phase.kind !== "lost" && phase.kind !== "loading" && phase.kind !== "failed" && (
        <div className="debloat-actions">
          {gateError && (
            <p role="alert" className="blocked-msg">
              {t("ps.gate_failed")}{" "}
              <button type="button" onClick={() => void refreshGate()}>
                {t("ps.retry")}
              </button>
            </p>
          )}
          {gate && !gate.open && (
            <div className="muted">
              <p>{t("ps.gate_closed")}</p>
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
            className="primary"
            disabled={!gate?.open || confirming || !!viewer}
            onClick={() => void proceed(phase.kind === "ready" ? phase.guides : [])}
          >
            {t("ps.continue")}
          </button>
          {gate && !gate.open && (
            <ForceContinue
              step="phone_settings"
              disabled={confirming || !!viewer}
              onDone={() => useStore.getState().completePhoneSettings()}
            />
          )}
        </div>
      )}
    </div>
  );
}
