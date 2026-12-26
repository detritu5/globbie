import { useEffect, useRef, useState } from "react";
import { openSlide, runSlideCheck, type Level } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { localizeGuide } from "./localize";
import type { GuideDto, SlideDto } from "./types";

interface Props {
  guide: GuideDto;
  level: Level;
  onFinish: () => void;
  /** App de la que trata la guía de las 4 reglas: se pasa a «Abrir en el móvil». */
  pkg?: string;
}

type Check = "idle" | "busy" | "ok" | "no" | { error: string };

/** «Abrir en el móvil» y «Comprobar» de una diapositiva. `index` es el del archivo de la guía. */
function SlideActions({ guideId, index, slide, pkg }: { guideId: string; index: number; slide: SlideDto; pkg?: string }) {
  const [opening, setOpening] = useState(false);
  const [openError, setOpenError] = useState<string>();
  const [check, setCheck] = useState<Check>("idle");
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const open = async () => {
    setOpening(true);
    setOpenError(undefined);
    try {
      await openSlide(guideId, index, pkg ?? null);
    } catch (e) {
      if (mounted.current) setOpenError(detail(e));
    } finally {
      if (mounted.current) setOpening(false);
    }
  };

  const run = async () => {
    setCheck("busy");
    try {
      const ok = await runSlideCheck(guideId, index);
      if (mounted.current) setCheck(ok ? "ok" : "no");
    } catch (e) {
      if (mounted.current) setCheck({ error: detail(e) });
    }
  };

  if (!slide.open && !slide.check) return null;
  return (
    <div className="slide-actions">
      {slide.open && (
        <button type="button" disabled={opening} onClick={() => void open()}>
          {t("guide.open")}
        </button>
      )}
      {slide.check && (
        <button type="button" disabled={check === "busy"} onClick={() => void run()}>
          {check === "busy" ? t("guide.checking") : t("guide.check")}
        </button>
      )}
      {openError !== undefined && (
        <p role="alert" className="blocked-msg">
          {t("guide.open_failed", { detail: openError })}
        </p>
      )}
      {check === "ok" && (
        <p role="status" className="check-ok">
          {t("guide.check_ok")}
        </p>
      )}
      {check === "no" && <p className="check-no">{t("guide.check_no")}</p>}
      {typeof check === "object" && (
        <p role="alert" className="blocked-msg">
          {t("guide.check_failed", { detail: check.error })}
        </p>
      )}
    </div>
  );
}

function clock(seconds: number): string {
  const mm = String(Math.floor(seconds / 60)).padStart(2, "0");
  const ss = String(seconds % 60).padStart(2, "0");
  return `${mm}:${ss}`;
}

/** Diapositivas de una guía: ilustración con la zona a tocar marcada, texto y navegación. */
export default function SlideViewer({ guide, level, onFinish, pkg }: Props) {
  const shown = localizeGuide(guide);
  // En Intermedio y Avanzado se omiten las diapositivas solo para novatos. `at` guarda el
  // número que cada una tiene en el archivo: el PC la busca por ese número.
  const slides = level === "novato" ? shown.slides : shown.slides.filter((s) => !s.only_novato);
  const at = (s: SlideDto) => shown.slides.indexOf(s);
  const [index, setIndex] = useState(0);
  /** Segundos que le quedan a la espera de cada diapositiva (por su número en el archivo). */
  const [left, setLeft] = useState<Record<number, number>>({});
  // El nivel puede cambiar a mitad de la guía y dejar menos diapositivas.
  const current = Math.min(index, Math.max(slides.length - 1, 0));
  const slide: SlideDto | undefined = slides[current];
  const key = slide ? at(slide) : -1;
  const waitSecs = slide?.wait_minutes ? Math.round(slide.wait_minutes * 60) : null;

  // Una sola cuenta atrás, la de la diapositiva que se ve; se para al cambiar de diapositiva y al salir.
  useEffect(() => {
    if (waitSecs === null) return;
    const id = setInterval(
      () =>
        setLeft((l) => {
          const now = l[key] ?? waitSecs;
          return now <= 0 ? l : { ...l, [key]: now - 1 };
        }),
      1000,
    );
    return () => clearInterval(id);
  }, [key, waitSecs]);

  if (!slide) return null;
  const remaining = waitSecs === null ? 0 : Math.max(left[key] ?? waitSecs, 0);
  const last = current === slides.length - 1;
  const h = slide.highlight;
  // Los puntos no pueden saltar por encima de una espera sin terminar (la de esta diapositiva
  // o la de una que aún no se ha visto).
  const waitLeft = (s: SlideDto) =>
    s.wait_minutes ? Math.max(left[at(s)] ?? Math.round(s.wait_minutes * 60), 0) : 0;
  const blocking = slides.findIndex((s, i) => i >= current && waitLeft(s) > 0);
  const reachable = (i: number) => blocking === -1 || i <= blocking;

  return (
    <section className="slides" aria-label={shown.title}>
      <div className="slide-frame" aria-label={t("guide.illustration_frame")} role="group">
        <img src={"data:image/svg+xml;utf8," + encodeURIComponent(slide.svg)} alt={slide.title} />
        {h && (
          <div
            className="slide-highlight"
            data-testid="slide-highlight"
            aria-hidden="true"
            style={{ left: `${h.x}%`, top: `${h.y}%`, width: `${h.w}%`, height: `${h.h}%` }}
          />
        )}
      </div>
      <div className="slide-text">
        <p className="muted slide-counter">
          {t("guide.counter", { n: current + 1, total: slides.length })}
        </p>
        <h3>{slide.title}</h3>
        {slide.body.map((line) => (
          <p key={line}>{line}</p>
        ))}
        <SlideActions key={`${key}:${pkg ?? ""}`} guideId={guide.id} index={key} slide={slide} pkg={pkg} />
        {waitSecs !== null &&
          (remaining > 0 ? (
            <div className="slide-wait">
              <p role="timer">{t("guide.wait", { time: clock(remaining) })}</p>
              {level === "avanzado" && (
                <button type="button" onClick={() => setLeft((l) => ({ ...l, [key]: 0 }))}>
                  {t("guide.skip_wait")}
                </button>
              )}
            </div>
          ) : (
            <p className="muted">{t("guide.wait_done")}</p>
          ))}
        <div className="slide-dots" role="group" aria-label={t("guide.progress")}>
          {slides.map((s, i) => (
            <button
              key={s.illustration + i}
              type="button"
              className={i === current ? "dot on" : "dot"}
              aria-label={t("guide.go_to", { n: i + 1 })}
              aria-current={i === current ? "step" : undefined}
              disabled={!reachable(i)}
              onClick={() => reachable(i) && setIndex(i)}
            />
          ))}
        </div>
        <div className="slide-nav">
          <button type="button" disabled={current === 0} onClick={() => setIndex(current - 1)}>
            {t("guide.prev")}
          </button>
          {last ? (
            <button type="button" className="primary" disabled={remaining > 0} onClick={onFinish}>
              {t("guide.done")}
            </button>
          ) : (
            <button type="button" className="primary" disabled={remaining > 0} onClick={() => setIndex(current + 1)}>
              {t("guide.next")}
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
