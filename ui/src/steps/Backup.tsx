import { useState } from "react";
import {
  captureBackup,
  DEVICE_LOST_PREFIX,
  getProgress,
  history,
  NOT_READY_ERROR,
  type DeviceProgress,
  type MatchResult,
  type Soc,
  type SnapshotSummary,
} from "../api";
import ExportLogsButton, { exportFileName, exportSessionTo } from "../components/ExportLogsButton";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

type Phase =
  | { kind: "idle" }
  | { kind: "working" }
  /** `progress`: lo que el PC ya tenía guardado de este móvil (para reanudar), si se pudo leer. */
  | { kind: "done"; summary: SnapshotSummary; progress?: DeviceProgress }
  | { kind: "lost" }
  | { kind: "failed"; detail: string };

function socLabel(soc: Soc): string {
  return typeof soc === "string" ? t(`soc.${soc}`) : soc.other;
}

function profileLabel(m: MatchResult): string {
  switch (m.kind) {
    case "supported":
      return t(m.tested ? "backup.profile_supported_tested" : "backup.profile_supported_testing");
    case "unsupported_version":
      return t("backup.profile_unsupported_version", { reason: m.reason });
    case "no_profile":
      return t("backup.profile_none");
  }
}

export default function Backup() {
  const level = useStore((s) => s.level);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [exportedTo, setExportedTo] = useState<string | undefined>();

  const start = async () => {
    setPhase({ kind: "working" });
    setExportedTo(undefined);
    try {
      const summary = await captureBackup();
      const st = useStore.getState();
      st.setDevice(summary);
      st.completeBackup();
      // Un móvil que ya pasó por los pasos 4 a 8 se reanuda donde lo dejó. Si no se puede
      // leer, se empieza por el paso 4 y se avisa: el progreso guardado no se pierde.
      let progress: DeviceProgress | undefined;
      try {
        progress = await getProgress();
      } catch (e) {
        st.setError(t("error.progress", { detail: detail(e) }));
      }
      // Una alerta roja sin resolver de otra vez (el historial la guarda): vuelve la parada y
      // hasta restaurar no se ofrece nada que escriba. Si no se puede leer, el PC igualmente se
      // niega a escribir.
      try {
        const h = await history();
        if (h.alert !== null && !useStore.getState().lastStop)
          st.raiseStop({ kind: "red_alert", detail: { problems: [] } }, h.alert);
      } catch {
        // El PC lo comprueba en cada orden que escribe.
      }
      setPhase({ kind: "done", summary, progress });
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX) || msg === NOT_READY_ERROR) setPhase({ kind: "lost" });
      else setPhase({ kind: "failed", detail: msg });
    }
  };

  const exportZip = async (summary: SnapshotSummary) => {
    try {
      const dest = await exportSessionTo(exportFileName(summary.model));
      if (dest) setExportedTo(dest);
    } catch (e) {
      useStore.getState().setError(t("error.backup_export", { detail: detail(e) }));
    }
  };

  const working = phase.kind === "working";
  return (
    <div className="backup">
      <p>{t("backup.intro")}</p>
      {(phase.kind === "idle" || working) && (
        <button type="button" className="primary" disabled={working} onClick={() => void start()}>
          {t("backup.start")}
        </button>
      )}
      {working && (
        <>
          <div role="progressbar" aria-label={t("backup.progress_label")} className="progress indeterminate" />
          <p className="muted">{t("backup.working")}</p>
        </>
      )}
      {phase.kind === "lost" && (
        <div role="alert">
          <p>{t("backup.lost")}</p>
          <button type="button" className="primary" onClick={() => useStore.getState().backToConnect()}>
            {t("backup.reconnect")}
          </button>
          <ExportLogsButton />
        </div>
      )}
      {phase.kind === "failed" && (
        <div role="alert">
          <p>{t("backup.failed")}</p>
          {level !== "novato" && <p className="muted">{t("backup.failed_detail", { detail: phase.detail })}</p>}
          <button type="button" className="primary" onClick={() => void start()}>
            {t("backup.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}
      {phase.kind === "done" && (
        <>
          <dl className="summary" aria-label={t("backup.summary")}>
            <dt>{t("backup.model")}</dt>
            <dd>
              {phase.summary.market_name
                ? t("backup.model_with_market", { model: phase.summary.model, market: phase.summary.market_name })
                : phase.summary.model}
            </dd>
            {phase.summary.rom_version && (
              <>
                <dt>{t("backup.rom")}</dt>
                <dd>{phase.summary.rom_version}</dd>
              </>
            )}
            <dt>{t("backup.android")}</dt>
            <dd>{phase.summary.android_release}</dd>
            <dt>{t("backup.soc")}</dt>
            <dd>{socLabel(phase.summary.soc)}</dd>
            <dt>{t("backup.packages")}</dt>
            <dd>{phase.summary.package_count}</dd>
            <dt>{t("backup.disabled")}</dt>
            <dd>{phase.summary.disabled_count}</dd>
            <dt>{t("backup.third_party")}</dt>
            <dd>{phase.summary.third_party_count}</dd>
            <dt>{t("backup.untouchable")}</dt>
            <dd>{phase.summary.untouchable_present}</dd>
            <dt>{t("backup.profile")}</dt>
            <dd>
              {profileLabel(phase.summary.profile_match)}
              {level === "avanzado" && phase.summary.profile_match.kind !== "no_profile" && (
                <span className="muted">
                  {" "}
                  {t("backup.profile_id", { id: phase.summary.profile_match.profile_id })}
                </span>
              )}
            </dd>
          </dl>
          <p className="muted">{t("backup.export_hint")}</p>
          <button type="button" className="primary" onClick={() => void exportZip(phase.summary)}>
            {t("backup.export")}
          </button>
          {exportedTo && (
            <p role="status">{t("backup.exported", { path: exportedTo })}</p>
          )}
          {phase.summary.writes_allowed ? (
            <div className="backup-next">
              <button
                type="button"
                className="primary"
                onClick={() => {
                  const st = useStore.getState();
                  st.continueAfterBackup(phase.summary);
                  if (phase.progress) st.applyProgress(phase.progress);
                }}
              >
                {t("backup.continue")}
              </button>
            </div>
          ) : (
            <p className="muted">{t("backup.read_only")}</p>
          )}
        </>
      )}
    </div>
  );
}
