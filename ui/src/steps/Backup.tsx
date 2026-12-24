import { useEffect, useState } from "react";
import pkg from "../../package.json";
import {
  applyOta,
  captureBackup,
  onBackupProgress,
  otaRecheck,
  previousBackup,
  quickBackup,
  type Action,
  type OtaApplyOutcome,
  type OtaRecheck,
  type PreviousBackup,
  type SnapshotDiff,
  DEVICE_LOST_PREFIX,
  getProgress,
  history,
  NOT_READY_ERROR,
  type DeviceProgress,
  type MatchResult,
  type Soc,
  type SnapshotSummary,
  type StepProgress,
  type RestoreTarget,
} from "../api";
import ExportLogsButton, { exportFileName, exportSessionTo } from "../components/ExportLogsButton";
import LostPanel from "../components/LostPanel";
import PhoneInfo from "../components/PhoneInfo";
import { StopPanel } from "../components/RedAlertPanel";
import RestoreResult, { type Restore } from "../components/RestoreResult";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { lostMessage, runRestore } from "../state/restore";
import { isAlertStop, useStore } from "../state/store";

type Phase =
  | { kind: "idle" }
  | { kind: "working"; progress?: StepProgress }
  /** `progress`: lo que el PC ya tenía guardado de este móvil (para reanudar), si se pudo leer. */
  | {
      kind: "done";
      summary: SnapshotSummary;
      progress?: DeviceProgress;
      diff?: SnapshotDiff;
      ota?: OtaRecheck;
      applying?: boolean;
      applied?: OtaApplyOutcome;
    }
  | { kind: "lost" }
  | { kind: "failed"; detail: string };

function socLabel(soc: Soc): string {
  return typeof soc === "string" ? t(`soc.${soc}`) : soc.other;
}

function profileLabel(m: MatchResult, brand: string): string {
  switch (m.kind) {
    case "supported":
      return t(m.tested ? "backup.profile_supported_tested" : "backup.profile_supported_testing");
    case "unsupported_version":
      return t("backup.profile_unsupported_version", { reason: m.reason });
    case "no_profile":
      return brand ? t("backup.profile_none_brand", { brand: capitalize(brand) }) : t("backup.profile_none");
  }
}

function capitalize(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** Ficha corta para testers: solo datos técnicos del modelo, nunca número de serie ni datos personales. */
export function testerCardText(summary: SnapshotSummary): string {
  const model = summary.market_name ? `${summary.model} (${summary.market_name})` : summary.model;
  const lines = [
    `Globbie v${pkg.version}`,
    summary.brand ? `Marca: ${capitalize(summary.brand)}` : null,
    `Modelo: ${model}`,
    summary.rom_version ? `ROM: ${summary.rom_version}` : null,
    `Android: ${summary.android_release}`,
    `SoC: ${socLabel(summary.soc)}`,
    `Apps: ${summary.package_count} (desactivadas: ${summary.disabled_count}, terceros: ${summary.third_party_count})`,
    `Perfil: ${summary.profile_name ?? "sin perfil"} (${summary.profile_match.kind})`,
  ].filter(Boolean);
  return lines.join("\n");
}

/** Fecha legible de una copia (RFC 3339). */
export function backupDate(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime())
    ? iso
    : d.toLocaleString("es-ES", { dateStyle: "medium", timeStyle: "short" });
}

function DiffList({ title, items }: { title: string; items: string[] }) {
  if (items.length === 0) return null;
  return (
    <details className="diff-list">
      <summary>{t(title, { n: items.length })}</summary>
      <ul>
        {items.map((p) => (
          <li key={p}>
            <code>{p}</code>
          </li>
        ))}
      </ul>
    </details>
  );
}

function appActionLabel(action: Action): string {
  if (action === "disable") return t("ota.app_was_disabled");
  if (action === "uninstall_on_phone") return t("ota.app_was_uninstalled_on_phone");
  return t("ota.app_was_uninstalled");
}

function offersOtaCard(ota: OtaRecheck): boolean {
  return ota.build_changed !== null || ota.apps.length > 0 || ota.tweaks.length > 0;
}

function DiffView({ diff }: { diff: SnapshotDiff }) {
  const none =
    !diff.build_changed &&
    diff.installed.length + diff.removed.length + diff.disabled.length + diff.enabled.length === 0;
  return (
    <div className="backup-diff" aria-label={t("backup.diff_title", { date: backupDate(diff.since) })}>
      <h3>{t("backup.diff_title", { date: backupDate(diff.since) })}</h3>
      {none && <p>{t("backup.diff_none")}</p>}
      {diff.build_changed && (
        <p>{t("backup.diff_build", { before: diff.build_changed[0], now: diff.build_changed[1] })}</p>
      )}
      <DiffList title="backup.diff_installed" items={diff.installed} />
      <DiffList title="backup.diff_removed" items={diff.removed} />
      <DiffList title="backup.diff_disabled" items={diff.disabled} />
      <DiffList title="backup.diff_enabled" items={diff.enabled} />
    </div>
  );
}

export default function Backup() {
  const level = useStore((s) => s.level);
  // La versión para testers termina aquí: exportar y enviar, nunca seguir al paso 4.
  const testers = useStore((s) => s.edition) === "testers";
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [exportedTo, setExportedTo] = useState<string | undefined>();
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  // Copia anterior de este móvil: con ella la copia completa es opcional.
  const [previous, setPrevious] = useState<PreviousBackup | null>(null);
  const [selectedApps, setSelectedApps] = useState<Set<string>>(new Set());
  const [selectedTweaks, setSelectedTweaks] = useState<Set<number>>(new Set());
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  const lastStop = useStore((s) => s.lastStop);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const p = await previousBackup();
        if (!cancelled) setPrevious(p ?? null);
      } catch {
        // Sin copia anterior legible se ofrece la completa, como la primera vez.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const start = async (quick = false) => {
    setPhase({ kind: "working" });
    setExportedTo(undefined);
    setCopyState("idle");
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onBackupProgress((p) =>
        setPhase((ph) => (ph.kind === "working" ? { ...ph, progress: p } : ph)),
      );
    } catch {
      // Sin barra determinada se sigue igual.
    }
    try {
      let summary: SnapshotSummary;
      let diff: SnapshotDiff | undefined;
      if (quick) {
        const r = await quickBackup();
        summary = r.summary;
        diff = r.diff;
      } else {
        summary = await captureBackup();
      }
      const st = useStore.getState();
      const prev = st.device;
      st.setDevice({
        ...summary,
        ...(prev?.transport ? { transport: prev.transport } : {}),
        ...(prev?.hardwareSerial != null ? { hardwareSerial: prev.hardwareSerial } : {}),
      });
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
      let ota: OtaRecheck | undefined;
      if (summary.writes_allowed && !testers) {
        try {
          ota = await otaRecheck();
          setSelectedApps(new Set(ota.apps.map((a) => a.package)));
          setSelectedTweaks(new Set(ota.tweaks.map((tw) => tw.id)));
        } catch {
          // Sin comprobación se sigue con el resumen de la copia.
        }
      }
      setPhase({ kind: "done", summary, progress, diff, ota });
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX) || msg === NOT_READY_ERROR) setPhase({ kind: "lost" });
      else setPhase({ kind: "failed", detail: msg });
    } finally {
      unlisten?.();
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

  const copyTesterCard = async (summary: SnapshotSummary) => {
    try {
      await navigator.clipboard.writeText(testerCardText(summary));
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  };

  const applySelected = async (current: Extract<Phase, { kind: "done" }>) => {
    if (!current.ota || current.applying) return;
    setPhase({ ...current, applying: true });
    try {
      const applied = await applyOta([...selectedApps], [...selectedTweaks]);
      if (isAlertStop(applied.stopped))
        useStore.getState().raiseStop(applied.stopped, applied.batches.at(-1));
      let ota = current.ota;
      // Con alerta roja se para todo: ni siquiera se vuelve a leer el móvil.
      if (!isAlertStop(applied.stopped)) {
        try {
          ota = await otaRecheck();
        } catch {
          // El resumen de aplicar ya dice qué pasó.
        }
      }
      setPhase({ ...current, applying: false, applied, ota });
    } catch (e) {
      const msg = detail(e);
      if (msg.startsWith(DEVICE_LOST_PREFIX)) setPhase({ kind: "lost" });
      else {
        useStore.getState().setError(msg);
        setPhase({ ...current, applying: false });
      }
    }
  };

  const restoreNow = async (target: RestoreTarget) => {
    setRestore({ kind: "working" });
    const run = await runRestore(target, {
      lostStopped: t("debloat.lost_applying"),
      lost: t("debloat.lost"),
    });
    if (run.kind === "lost") {
      setRestore({ kind: "idle" });
      setPhase({ kind: "lost" });
    } else setRestore(run);
  };

  const working = phase.kind === "working";
  return (
    <div className="backup">
      <p>{t("backup.intro")}</p>
      {(phase.kind === "idle" || working) &&
        (previous ? (
          <div className="backup-choice">
            <p>{t("backup.previous", { date: backupDate(previous.captured_at) })}</p>
            <button type="button" className="primary" disabled={working} onClick={() => void start(true)}>
              {t("backup.quick")}
            </button>
            <button type="button" disabled={working} onClick={() => void start()}>
              {t("backup.full_again")}
            </button>
          </div>
        ) : (
          <button type="button" className="primary" disabled={working} onClick={() => void start()}>
            {t("backup.start")}
          </button>
        ))}
      {phase.kind === "working" && (
        <>
          {phase.progress ? (
            <>
              <div
                role="progressbar"
                aria-label={t("backup.progress_label")}
                aria-valuenow={phase.progress.done}
                aria-valuemin={0}
                aria-valuemax={phase.progress.total}
                className="progress"
              >
                <span style={{ width: `${Math.round((phase.progress.done / phase.progress.total) * 100)}%` }} />
              </div>
              <p className="muted">
                {t("backup.progress_step", {
                  stage: t(`backup.stage.${phase.progress.stage}`),
                  done: phase.progress.done,
                  total: phase.progress.total,
                })}
              </p>
            </>
          ) : (
            <>
              <div role="progressbar" aria-label={t("backup.progress_label")} className="progress indeterminate" />
              <p className="muted">{t("backup.working")}</p>
            </>
          )}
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
          <button type="button" className="primary" onClick={() => void start(false)}>
            {t("backup.retry")}
          </button>
          <ExportLogsButton />
        </div>
      )}
      {phase.kind === "done" && (
        <>
          <dl className="summary" aria-label={t("backup.summary")}>
            {phase.summary.brand && (
              <>
                <dt>{t("backup.brand")}</dt>
                <dd>{capitalize(phase.summary.brand)}</dd>
              </>
            )}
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
              {phase.summary.profile_name && (
                <span className="profile-name">
                  {t("backup.profile_auto", { name: phase.summary.profile_name })}
                  {" · "}
                </span>
              )}
              {profileLabel(phase.summary.profile_match, phase.summary.brand)}
              {level === "avanzado" && phase.summary.profile_match.kind !== "no_profile" && (
                <span className="muted">
                  {" "}
                  {t("backup.profile_id", { id: phase.summary.profile_match.profile_id })}
                </span>
              )}
            </dd>
          </dl>
          {phase.diff && <DiffView diff={phase.diff} />}
          {phase.summary.writes_allowed && !testers && phase.ota && (offersOtaCard(phase.ota) || phase.applied) && (
            <OtaCard
              ota={phase.ota}
              summary={phase.summary}
              progress={phase.progress}
              selectedApps={selectedApps}
              selectedTweaks={selectedTweaks}
              applying={!!phase.applying}
              applied={phase.applied}
              alerted={lastStop !== null || phase.ota.alert !== null}
              onToggleApp={(pkg) =>
                setSelectedApps((s) => {
                  const next = new Set(s);
                  if (next.has(pkg)) next.delete(pkg);
                  else next.add(pkg);
                  return next;
                })
              }
              onToggleTweak={(id) =>
                setSelectedTweaks((s) => {
                  const next = new Set(s);
                  if (next.has(id)) next.delete(id);
                  else next.add(id);
                  return next;
                })
              }
              onApply={() => void applySelected(phase)}
            />
          )}
          {phase.kind === "done" && phase.applied?.stopped && lostMessage(phase.applied.stopped, t("debloat.lost_applying")) && (
            <LostPanel message={lostMessage(phase.applied.stopped, t("debloat.lost_applying"))!} />
          )}
          {lastStop && phase.kind === "done" && (
            <StopPanel
              stop={lastStop.stop}
              level={level}
              lastBatch={lastStop.stop.kind === "red_alert" ? lastStop.lastBatch : undefined}
              working={restore.kind === "working"}
              onRestore={(target) => void restoreNow(target)}
            />
          )}
          {restore.kind !== "idle" && restore.kind !== "working" && (
            <RestoreResult restore={restore} alerted={lastStop !== null} />
          )}
          <PhoneInfo />
          <p className="muted">{t("backup.export_hint")}</p>
          <button type="button" className="primary" onClick={() => void exportZip(phase.summary)}>
            {t("backup.export")}
          </button>
          {exportedTo && (
            <p role="status">{t("backup.exported", { path: exportedTo })}</p>
          )}
          {phase.summary.writes_allowed && !testers ? (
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
            <section className="tier-card tester-card">
              <h3>{t(testers ? "testers.done_title" : "backup.tester_title")}</h3>
              <p className="muted">{t(testers ? "testers.done_hint" : "backup.read_only")}</p>
              <p>{t("backup.tester_hint")}</p>
              <div className="tester-actions">
                <button type="button" onClick={() => void copyTesterCard(phase.summary)}>
                  {t("backup.tester_copy")}
                </button>
                {copyState === "copied" && <span role="status">{t("backup.tester_copied")}</span>}
                {copyState === "failed" && <span role="alert">{t("backup.tester_copy_failed")}</span>}
              </div>
            </section>
          )}
        </>
      )}
    </div>
  );
}

function OtaCard({
  ota,
  summary,
  progress,
  selectedApps,
  selectedTweaks,
  applying,
  applied,
  alerted,
  onToggleApp,
  onToggleTweak,
  onApply,
}: {
  ota: OtaRecheck;
  summary: SnapshotSummary;
  progress?: DeviceProgress;
  selectedApps: Set<string>;
  selectedTweaks: Set<number>;
  applying: boolean;
  applied?: OtaApplyOutcome;
  alerted: boolean;
  onToggleApp: (pkg: string) => void;
  onToggleTweak: (id: number) => void;
  onApply: () => void;
}) {
  const nothingLeft = ota.apps.length === 0 && ota.tweaks.length === 0;
  const title = ota.build_changed
    ? "backup.ota_title"
    : applied && nothingLeft
      ? "ota.title_reapplied"
      : "ota.title_undone";
  const canApply = !nothingLeft && !alerted && !applied;
  const goDebloat = () => {
    const st = useStore.getState();
    st.continueAfterBackup(summary);
    if (progress) st.applyProgress(progress);
    st.openStep("debloat");
  };
  return (
    <section className="tier-card ota-card">
      <h3>{t(title)}</h3>
      {ota.build_changed && (
        <p>{t("ota.build", { before: ota.build_changed[0], now: ota.build_changed[1] })}</p>
      )}
      {ota.build_changed && nothingLeft && (
        <p>{t("ota.nothing_returned")}</p>
      )}
      {ota.apps.length > 0 && (
        <div>
          <h4>{t("ota.apps_title", { n: ota.apps.length })}</h4>
          <ul>
            {ota.apps.map((app) => {
              const name = app.name ?? app.package;
              return (
                <li key={app.package}>
                  <label>
                    <input
                      type="checkbox"
                      checked={selectedApps.has(app.package)}
                      disabled={!!applied || alerted}
                      onChange={() => onToggleApp(app.package)}
                    />
                    <span>{name}</span>
                    {app.name && <code>{app.package}</code>}
                    <span className="muted">{appActionLabel(app.action)}</span>
                    {app.action === "uninstall_on_phone" && <span>{t("ota.on_phone")}</span>}
                  </label>
                </li>
              );
            })}
          </ul>
        </div>
      )}
      {ota.tweaks.length > 0 && (
        <div>
          <h4>{t("ota.tweaks_title", { n: ota.tweaks.length })}</h4>
          <ul>
            {ota.tweaks.map((tw) => (
              <li key={tw.id}>
                <label>
                  <input
                    type="checkbox"
                    checked={selectedTweaks.has(tw.id)}
                    disabled={!!applied || alerted}
                    onChange={() => onToggleTweak(tw.id)}
                  />
                  <span>{tw.label}</span>
                  <span className="muted">{t("ota.tweak_now_target", { now: tw.now, target: tw.target })}</span>
                </label>
              </li>
            ))}
          </ul>
        </div>
      )}
      {ota.reboot.length > 0 && (
        <details>
          <summary>{t("ota.reboot_title", { n: ota.reboot.length })}</summary>
          <ul>
            {ota.reboot.map((tw) => (
              <li key={tw.id}>
                {tw.label}
                {" · "}
                {t("ota.tweak_now_target", { now: tw.now, target: tw.target })}
              </li>
            ))}
          </ul>
        </details>
      )}
      {ota.unchecked.length > 0 && (
        <div>
          <h4>{t("ota.unchecked_title", { n: ota.unchecked.length })}</h4>
          <ul>
            {ota.unchecked.map((u) => (
              <li key={u.label}>
                {u.label}: {u.reason}
              </li>
            ))}
          </ul>
        </div>
      )}
      {alerted && !nothingLeft && <p role="alert">{t("ota.blocked_alert")}</p>}
      {applied && (
        <div role="status">
          <p>{t("ota.result_applied", { n: applied.applied.length })}</p>
          <p>{t("ota.result_already", { n: applied.already.length })}</p>
          <p>{t("ota.result_failed", { n: applied.failed.length })}</p>
          {applied.failed.map(([name, reason]) => (
            <p key={name} className="ota-failed">
              {name}: {reason}
            </p>
          ))}
          {applied.on_phone.map((name) => (
            <p key={name}>
              {name}: {t("ota.on_phone")}
            </p>
          ))}
        </div>
      )}
      <div className="ota-actions">
        {canApply && (
          <button type="button" className="primary" disabled={applying} onClick={onApply}>
            {t("ota.apply")}
          </button>
        )}
        <button type="button" onClick={goDebloat}>
          {t("ota.review_debloat")}
        </button>
      </div>
    </section>
  );
}
