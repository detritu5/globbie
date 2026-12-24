import { useCallback, useEffect, useRef, useState } from "react";
import { confirmGuide, getGuide, getProgress, type GuideDto, type GuideRef, type Level } from "../api";
import SlideViewer from "../guides/SlideViewer";
import { guideListTitle } from "../guides/localize";
import { t } from "../i18n/t";
import { detail } from "../state/errors";

/**
 * Guías de un paso que se hacen a mano en el móvil (hoy, las del paso 5). Cada guía se confirma
 * al terminar sus diapositivas; la puerta del paso las exige todas.
 */
export default function StepGuides({
  load,
  profileId,
  level,
  title,
  onConfirmed,
}: {
  /** Las guías del paso (del perfil del móvil). */
  load: () => Promise<GuideRef[]>;
  profileId?: string;
  level: Level;
  title: string;
  /** Tras confirmar una guía (para volver a mirar la puerta). */
  onConfirmed: () => void;
}) {
  const [guides, setGuides] = useState<GuideRef[]>();
  const [done, setDone] = useState<Set<string>>(new Set());
  const [loadError, setLoadError] = useState<string>();
  const [viewer, setViewer] = useState<GuideDto>();
  const [opening, setOpening] = useState<string>();
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string>();
  const mounted = useRef(true);

  const refresh = useCallback(async () => {
    setLoadError(undefined);
    try {
      const [list, progress] = await Promise.all([load(), getProgress()]);
      if (!mounted.current) return;
      setGuides(list);
      setDone(new Set(progress.guides_done));
    } catch (e) {
      if (mounted.current) setLoadError(detail(e));
    }
  }, [load]);

  useEffect(() => {
    mounted.current = true;
    void refresh();
    return () => {
      mounted.current = false;
    };
  }, [refresh]);

  const open = async (id: string) => {
    if (!profileId) {
      setError(t("ps.no_profile"));
      return;
    }
    setError(undefined);
    setOpening(id);
    try {
      const g = await getGuide(profileId, id);
      if (mounted.current) setViewer(g);
    } catch (e) {
      if (mounted.current) setError(t("ps.guide_failed", { detail: detail(e) }));
    } finally {
      if (mounted.current) setOpening(undefined);
    }
  };

  const confirm = async (id: string) => {
    if (confirming) return;
    setConfirming(true);
    setError(undefined);
    try {
      const p = await confirmGuide(id);
      if (!mounted.current) return;
      setDone(new Set(p.guides_done));
      setViewer(undefined);
      onConfirmed();
    } catch (e) {
      if (mounted.current) setError(t("ps.confirm_failed", { detail: detail(e) }));
    } finally {
      if (mounted.current) setConfirming(false);
    }
  };

  if (loadError !== undefined) {
    return (
      <p role="alert" className="blocked-msg">
        {t("guides.load_failed", { detail: loadError })}{" "}
        <button type="button" onClick={() => void refresh()}>
          {t("ps.retry")}
        </button>
      </p>
    );
  }
  if (!guides || guides.length === 0) return null;

  return (
    <section className="tier-card step-guides">
      <h3>{title}</h3>
      {viewer ? (
        <>
          <button type="button" onClick={() => setViewer(undefined)}>
            {t("ps.back")}
          </button>
          <SlideViewer key={viewer.id} guide={viewer} level={level} onFinish={() => void confirm(viewer.id)} />
        </>
      ) : (
        <ul className="plan-rows" aria-label={title}>
          {guides.map((g) => {
            const isDone = done.has(g.id);
            return (
              <li key={g.id} className="plan-row">
                <div className="plan-main">
                  <strong>{guideListTitle(g)}</strong>
                </div>
                <span className="tag">{isDone ? t("ps.done") : t("ps.pending")}</span>
                <button type="button" disabled={opening !== undefined} onClick={() => void open(g.id)}>
                  {isDone ? t("ps.review") : t("ps.open")}
                </button>
              </li>
            );
          })}
        </ul>
      )}
      {error && (
        <p role="alert" className="blocked-msg">
          {error}
        </p>
      )}
    </section>
  );
}
