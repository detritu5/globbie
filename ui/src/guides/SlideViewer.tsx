import { useState } from "react";
import type { Level } from "../api";
import { t } from "../i18n/t";
import type { GuideDto } from "./types";

interface Props {
  guide: GuideDto;
  level: Level;
  onFinish: () => void;
}

/** Diapositivas de una guía: ilustración con la zona a tocar marcada, texto y navegación. */
export default function SlideViewer({ guide, level, onFinish }: Props) {
  // En Intermedio y Avanzado se omiten las diapositivas solo para novatos.
  const slides = level === "novato" ? guide.slides : guide.slides.filter((s) => !s.only_novato);
  const [index, setIndex] = useState(0);
  if (slides.length === 0) return null;
  // El nivel puede cambiar a mitad de la guía y dejar menos diapositivas.
  const current = Math.min(index, slides.length - 1);
  const slide = slides[current];
  const last = current === slides.length - 1;
  const h = slide.highlight;

  return (
    <section className="slides" aria-label={guide.title}>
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
        <div className="slide-dots" role="group" aria-label={t("guide.progress")}>
          {slides.map((s, i) => (
            <button
              key={s.illustration + i}
              type="button"
              className={i === current ? "dot on" : "dot"}
              aria-label={t("guide.go_to", { n: i + 1 })}
              aria-current={i === current ? "step" : undefined}
              onClick={() => setIndex(i)}
            />
          ))}
        </div>
        <div className="slide-nav">
          <button type="button" disabled={current === 0} onClick={() => setIndex(current - 1)}>
            {t("guide.prev")}
          </button>
          {last ? (
            <button type="button" className="primary" onClick={onFinish}>
              {t("guide.done")}
            </button>
          ) : (
            <button type="button" className="primary" onClick={() => setIndex(current + 1)}>
              {t("guide.next")}
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
