import { useEffect, useRef, useState } from "react";
import pkg from "../../package.json";
import {
  BUSY_ERROR,
  DEVICE_LOST_PREFIX,
  finalReport,
  onReportProgress,
  type FinalReport,
  type StepId,
  type StepProgress,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

type Phase =
  | { kind: "loading"; progress?: StepProgress }
  | { kind: "failed"; message: string; detail?: string }
  | { kind: "lost" }
  | { kind: "ready"; report: FinalReport };

/** Pasos que se marcan como hechos u omitidos (los que tienen puerta: del 4 al 8). */
const MARKED_STEPS: StepId[] = ["install_apps", "installer_bypass", "debloat", "notifications", "phone_settings"];

/** Resumen legible en texto plano (sin número de serie ni datos personales). */
export function readableReportText(report: FinalReport): string {
  const verdict =
    report.verdict.kind === "PASS_READY_TO_REBOOT"
      ? t("report.pass")
      : `${t("report.not_ready")}\n${report.verdict.detail.reasons.map((r) => `- ${r}`).join("\n")}`;
  const lines = [
    `Globbie v${pkg.version}`,
    t("report.model", { model: report.model }),
    verdict,
    "",
    `- ${plural("report.uninstalled", report.uninstalled)}`,
    report.uninstalled_on_phone > 0
      ? `- ${plural("report.uninstalled_on_phone", report.uninstalled_on_phone)}`
      : null,
    `- ${plural("report.disabled", report.disabled)}`,
    `- ${plural("report.restored", report.restored)}`,
    "",
    t("report.steps_title"),
    ...MARKED_STEPS.map((id) => `- ${t(`report.step_${report.steps[id] ?? "none"}`, { step: t(`step.${id}`) })}`),
  ].filter((l): l is string => l !== null);
  if (report.protected.length > 0) {
    lines.push("", t("report.protected_title"), ...report.protected.map((p) => `- ${p}`));
  }
  return lines.join("\n");
}

/**
 * Paso 9. Es el único sitio de la app que dice que se puede reiniciar, y solo con el
 * veredicto `PASS_READY_TO_REBOOT`.
 */
export default function Report() {
  const level = useStore((s) => s.level);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const loadId = useRef(0);

  const load = async () => {
    const id = ++loadId.current;
    setPhase({ kind: "loading" });
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onReportProgress((p) => {
        if (id === loadId.current) {
          setPhase((ph) => (ph.kind === "loading" ? { ...ph, progress: p } : ph));
        }
      });
    } catch {
      // Sin barra determinada se sigue igual.
    }
    try {
      const report = await finalReport();
      if (id === loadId.current) setPhase({ kind: "ready", report });
    } catch (e) {
      if (id !== loadId.current) return;
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost" });
      else if (msg === BUSY_ERROR) setPhase({ kind: "failed", message: t("debloat.busy") });
      else setPhase({ kind: "failed", message: t("report.failed"), detail: msg });
    } finally {
      unlisten?.();
    }
  };

  useEffect(() => {
    void load();
    return () => {
      loadId.current++;
    };
  }, []);

  return (
    <div className="debloat report">
      {phase.kind === "loading" && (
        <>
          {phase.progress ? (
            <>
              <div
                role="progressbar"
                aria-label={t("report.loading")}
                aria-valuenow={phase.progress.done}
                aria-valuemin={0}
                aria-valuemax={phase.progress.total}
                className="progress determinate"
              >
                <span style={{ width: `${Math.round((phase.progress.done / phase.progress.total) * 100)}%` }} />
              </div>
              <p className="muted">
                {t("report.progress_step", {
                  stage: t(`report.stage.${phase.progress.stage}`),
                  done: phase.progress.done,
                  total: phase.progress.total,
                })}
              </p>
            </>
          ) : (
            <>
              <div role="progressbar" aria-label={t("report.loading")} className="progress indeterminate" />
              <p className="muted">{t("report.loading")}</p>
            </>
          )}
        </>
      )}

      {phase.kind === "lost" && <LostPanel message={t("report.lost")} />}

      {phase.kind === "failed" && (
        <div role="alert">
          <p>{phase.message}</p>
          {phase.detail && level !== "novato" && (
            <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>
          )}
          <button type="button" className="primary" onClick={() => void load()}>
            {t("report.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}

      {phase.kind === "ready" && <Ready report={phase.report} />}
    </div>
  );
}

function Ready({ report }: { report: FinalReport }) {
  const v = report.verdict;
  const [summaryStatus, setSummaryStatus] = useState<string | null>(null);

  const copySummary = async () => {
    try {
      await navigator.clipboard.writeText(readableReportText(report));
      setSummaryStatus(t("report.summary_copied"));
    } catch {
      setSummaryStatus(t("report.summary_copy_failed"));
    }
  };

  const downloadSummary = () => {
    const safeModel = report.model.replace(/[^a-zA-Z0-9_-]+/g, "-") || "movil";
    const file = `globbie-resumen-${safeModel}.txt`;
    const blob = new Blob([readableReportText(report)], { type: "text/plain;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = file;
    a.click();
    URL.revokeObjectURL(url);
    setSummaryStatus(t("report.summary_downloaded", { file }));
  };

  return (
    <>
      {v.kind === "PASS_READY_TO_REBOOT" ? (
        <section role="status" className="report-card pass">
          <h3>{t("report.pass")}</h3>
          <p className="muted">{t("report.model", { model: report.model })}</p>
          <ul>
            <li>{plural("report.uninstalled", report.uninstalled)}</li>
            {report.uninstalled_on_phone > 0 && (
              <li>{plural("report.uninstalled_on_phone", report.uninstalled_on_phone)}</li>
            )}
            <li>{plural("report.disabled", report.disabled)}</li>
            <li>{plural("report.restored", report.restored)}</li>
          </ul>
        </section>
      ) : (
        <section role="alert" className="report-card not-ready">
          <h3>{t("report.not_ready")}</h3>
          <p className="muted">{t("report.model", { model: report.model })}</p>
          <p>{t("report.not_ready_hint")}</p>
          <ul>
            {v.detail.reasons.map((r) => (
              <li key={r}>{r}</li>
            ))}
          </ul>
          <button type="button" className="primary" onClick={() => useStore.getState().setHistoryOpen(true)}>
            {t("report.open_history")}
          </button>
        </section>
      )}

      <section className="tier-card">
        <h3>{t("report.steps_title")}</h3>
        <ul aria-label={t("report.steps_aria")}>
          {MARKED_STEPS.map((id) => (
            <li key={id}>{t(`report.step_${report.steps[id] ?? "none"}`, { step: t(`step.${id}`) })}</li>
          ))}
        </ul>
      </section>

      {report.protected.length > 0 && (
        <section className="tier-card protected">
          <h3>{t("report.protected_title")}</h3>
          <p className="muted">{t("report.protected_hint")}</p>
          <ul>
            {report.protected.map((pkg) => (
              <li key={pkg}>
                <code>{pkg}</code>
              </li>
            ))}
          </ul>
        </section>
      )}

      <ExportLogsButton label={t("report.export")} hint={t("report.export_hint")} />

      <div className="report-summary-actions">
        <button type="button" onClick={() => void copySummary()}>
          {t("report.copy_summary")}
        </button>
        <button type="button" onClick={downloadSummary}>
          {t("report.download_summary")}
        </button>
        {summaryStatus && <span role="status">{summaryStatus}</span>}
      </div>
    </>
  );
}
