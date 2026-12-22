import type { ReactNode } from "react";
import type { Removal } from "../api";
import { t } from "../i18n/t";

export type BadgeKind = Removal | "regular" | "system" | "unlisted";

const KINDS: BadgeKind[] = ["recommended", "advanced", "expert", "unsafe", "regular", "unlisted", "system"];

/** Dibujo de cada etiqueta: el nivel no se distingue solo por el color. */
const ICONS: Record<BadgeKind, ReactNode> = {
  recommended: <path d="M3 8.5 6.5 12 13 4.5" />,
  advanced: (
    <>
      <circle cx="8" cy="8" r="3" />
      <path d="M8 1.5v2.6M8 11.9v2.6M1.5 8h2.6M11.9 8h2.6M3.4 3.4l1.8 1.8M10.8 10.8l1.8 1.8M12.6 3.4l-1.8 1.8M5.2 10.8l-1.8 1.8" />
    </>
  ),
  expert: <path d="M8 2 14.5 13.5h-13ZM8 6.5v3.2M8 11.6v.2" />,
  unsafe: <path d="m4 4 8 8M12 4l-8 8" />,
  unlisted: <path d="M5.5 6a2.5 2.5 0 1 1 3.6 2.2C8.3 8.7 8 9 8 10M8 12.4v.2" />,
  regular: <path d="M2.5 2.5h4v4h-4ZM9.5 2.5h4v4h-4ZM2.5 9.5h4v4h-4ZM9.5 9.5h4v4h-4Z" />,
  system: <path d="M4.5 1.5h7v13h-7ZM7.3 12.2h1.4" />,
};

export function SafetyBadge({ kind }: { kind: BadgeKind }) {
  return (
    <span className={`safety-badge ${kind}`} title={t(`safety.${kind}_hint`)}>
      <svg width="12" height="12" viewBox="0 0 16 16" aria-hidden="true">
        <g fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
          {ICONS[kind]}
        </g>
      </svg>
      {t(`safety.${kind}`)}
    </span>
  );
}

/** Leyenda desplegable: qué significa cada etiqueta y de dónde sale. */
export function SafetyLegend() {
  return (
    <details className="safety-legend">
      <summary>{t("safety.legend")}</summary>
      <dl>
        {KINDS.map((kind) => (
          <div key={kind}>
            <dt>
              <SafetyBadge kind={kind} />
            </dt>
            <dd>{t(`safety.${kind}_hint`)}</dd>
          </div>
        ))}
      </dl>
      <p className="muted">{t("safety.source")}</p>
    </details>
  );
}
