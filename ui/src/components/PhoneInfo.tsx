import { useEffect, useState } from "react";
import { phoneInfo, type InfoSection } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";

type Phase =
  | { kind: "loading" }
  | { kind: "ready"; sections: InfoSection[] }
  | { kind: "failed"; detail: string };

/**
 * Ficha del móvil por apartados desplegables (cerrados al empezar): se abre solo lo que
 * interesa. Los datos salen de la copia y de lecturas en directo que no cambian nada.
 */
export default function PhoneInfo() {
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [round, setRound] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setPhase({ kind: "loading" });
    (async () => {
      try {
        const sections = (await phoneInfo()) ?? [];
        if (!cancelled) setPhase({ kind: "ready", sections });
      } catch (e) {
        if (!cancelled) setPhase({ kind: "failed", detail: detail(e) });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [round]);

  return (
    <section className="phone-info" aria-label={t("info.title")}>
      <div className="phone-info-head">
        <h3>{t("info.title")}</h3>
        <button type="button" disabled={phase.kind === "loading"} onClick={() => setRound((r) => r + 1)}>
          {t("info.refresh")}
        </button>
      </div>
      {phase.kind === "loading" && <p className="muted">{t("info.loading")}</p>}
      {phase.kind === "failed" && <p role="alert">{t("info.failed", { detail: phase.detail })}</p>}
      {phase.kind === "ready" &&
        phase.sections.map((s) => (
          <details key={s.id} className="info-section">
            <summary>{s.title}</summary>
            <dl>
              {s.rows.map((r) => (
                <div key={r.label} className="info-row">
                  <dt>{r.label}</dt>
                  <dd>
                    {r.value}
                    {r.hint && <small className="muted info-hint">{r.hint}</small>}
                  </dd>
                </div>
              ))}
            </dl>
          </details>
        ))}
    </section>
  );
}
