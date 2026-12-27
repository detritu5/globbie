import { useCallback, useEffect, useRef, useState } from "react";
import {
  acceptSdkLicense,
  installPlatformTools,
  openExternal,
  onInstallProgress,
  toolchainStatus,
  type CandidateDto,
  type InstallProgress,
  type ToolchainStatusDto,
} from "../api";
import ExportLogsButton from "../components/ExportLogsButton";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

const TERMS_URL = "https://developer.android.com/studio/terms";

type Phase =
  | { kind: "checking" }
  | { kind: "selecting"; status: ToolchainStatusDto }
  | { kind: "result"; status: ToolchainStatusDto }
  | { kind: "downloading"; status: ToolchainStatusDto }
  | { kind: "check_error"; message: string }
  | { kind: "download_error"; status: ToolchainStatusDto; message: string }
  // Ruta automática: `status` sigue siendo cierto. Tras descargar solo vale el adb instalado.
  | { kind: "done"; status?: ToolchainStatusDto; installed: CandidateDto };

/** Sin descarga: el adb que hay ya sirve (al día, o no se sabe la última pero hay uno con versión). */
function usableAsIs(s: ToolchainStatusDto): boolean {
  return s.state === "up_to_date" || (s.state === "latest_unknown" && !!s.current?.version);
}

function resultSentence(s: ToolchainStatusDto): string {
  const unknown = t("prepare.unknown_version");
  switch (s.state) {
    case "up_to_date":
      return t("prepare.up_to_date", { version: s.current?.version ?? s.latest ?? unknown });
    case "outdated":
      return t("prepare.outdated", {
        current: s.current?.version ?? unknown,
        latest: s.latest ?? unknown,
      });
    case "missing":
      return t("prepare.missing");
    case "latest_unknown":
      return s.current?.version ? t("prepare.latest_unknown") : t("prepare.latest_unknown_no_adb");
  }
}

function CandidateList({ candidates }: { candidates: CandidateDto[] }) {
  if (candidates.length === 0) return null;
  return (
    <section>
      <h3>{t("prepare.candidates")}</h3>
      <ul className="candidates">
        {candidates.map((c) => (
          <li key={`${c.source}:${c.path}`}>
            <code>{c.path}</code>
            <span className="muted">{t(`prepare.source.${c.source}`)}</span>
            <span className="muted">{c.version ?? t("prepare.unknown_version")}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

export default function PreparePc({ onDone }: { onDone: () => void }) {
  const level = useStore((s) => s.level);
  const [phase, setPhase] = useState<Phase>({ kind: "checking" });
  const [accepted, setAccepted] = useState(false);
  const [progress, setProgress] = useState<InstallProgress | undefined>();
  const mounted = useRef(true);
  const started = useRef(false);
  const onDoneRef = useRef(onDone);
  onDoneRef.current = onDone;

  const finish = useCallback((installed: CandidateDto, status?: ToolchainStatusDto) => {
    if (!mounted.current) return;
    setPhase({ kind: "done", status, installed });
    onDoneRef.current();
  }, []);

  const check = useCallback(async () => {
    setPhase({ kind: "checking" });
    try {
      const status = await toolchainStatus();
      if (!mounted.current) return;
      if (usableAsIs(status)) {
        // El backend elige el adb y para los servidores ajenos; en este estado no descarga nada.
        setPhase({ kind: "selecting", status });
        finish(await installPlatformTools(), status);
      } else {
        setPhase({ kind: "result", status });
      }
    } catch (e) {
      if (mounted.current) setPhase({ kind: "check_error", message: detail(e) });
    }
  }, [finish]);

  const download = useCallback(
    async (status: ToolchainStatusDto) => {
      setProgress(undefined);
      setPhase({ kind: "downloading", status });
      useStore.getState().setWriting(true);
      try {
        if (!status.license_accepted && status.license_sha256) {
          await acceptSdkLicense(status.license_sha256);
        }
        finish(await installPlatformTools());
      } catch (e) {
        if (mounted.current) setPhase({ kind: "download_error", status, message: detail(e) });
      } finally {
        useStore.getState().setWriting(false);
      }
    },
    [finish],
  );

  useEffect(() => {
    mounted.current = true;
    if (!started.current) {
      started.current = true;
      void check();
    }
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    onInstallProgress((p) => setProgress(p))
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      mounted.current = false;
      unlisten?.();
    };
  }, [check]);

  const showList = level !== "novato";

  switch (phase.kind) {
    case "checking":
      return <p className="muted">{t("prepare.checking")}</p>;
    case "selecting":
      return (
        <div>
          <p>{resultSentence(phase.status)}</p>
          {showList && <CandidateList candidates={phase.status.candidates} />}
          <p className="muted">{t("prepare.selecting")}</p>
        </div>
      );
    case "done":
      return (
        <div>
          {phase.status && <p>{resultSentence(phase.status)}</p>}
          {showList && <CandidateList candidates={phase.status ? phase.status.candidates : [phase.installed]} />}
          <p>{t("prepare.done")}</p>
        </div>
      );
    case "check_error":
      return (
        <div>
          <p role="alert">{t("prepare.check_failed", { detail: phase.message })}</p>
          <button type="button" onClick={() => void check()}>
            {t("prepare.retry")}
          </button>
          <ExportLogsButton />
        </div>
      );
    case "download_error":
      return (
        <div>
          <p role="alert">{t("prepare.download_failed")}</p>
          {showList && <pre className="muted">{phase.message}</pre>}
          <button type="button" onClick={() => void download(phase.status)}>
            {t("prepare.retry")}
          </button>
          <ExportLogsButton />
        </div>
      );
    case "downloading": {
      const total = progress?.total ?? null;
      const percent = total ? Math.min(100, Math.round((progress!.downloaded / total) * 100)) : undefined;
      return (
        <div>
          <p>{t("prepare.downloading")}</p>
          {percent !== undefined ? (
            <>
              <progress aria-label={t("prepare.progress_label")} value={percent} max={100} />
              <p>{t("prepare.progress", { percent })}</p>
            </>
          ) : (
            progress && (
              <p>{t("prepare.downloaded_mb", { mb: (progress.downloaded / 1_048_576).toFixed(1) })}</p>
            )
          )}
        </div>
      );
    }
    case "result": {
      const s = phase.status;
      const needsDownload = s.state === "missing" || s.state === "outdated";
      const hasLicense = !!s.license_text || s.license_accepted;
      return (
        <div>
          <p>{resultSentence(s)}</p>
          {showList && <CandidateList candidates={s.candidates} />}
          {!needsDownload && (
            <button type="button" onClick={() => void check()}>
              {t("prepare.retry")}
            </button>
          )}
          {needsDownload && s.license_accepted && (
            <button type="button" onClick={() => void download(s)}>
              {t("prepare.download")}
            </button>
          )}
          {needsDownload && !s.license_accepted && s.license_text && (
            <section>
              <h3>{t("prepare.license.title")}</h3>
              <div className="license" tabIndex={0} style={{ maxHeight: 240, overflow: "auto", whiteSpace: "pre-wrap" }}>
                {s.license_text}
              </div>
              <label>
                <input type="checkbox" checked={accepted} onChange={(e) => setAccepted(e.target.checked)} />
                {t("prepare.license.accept")}
              </label>
              <button type="button" disabled={!accepted} onClick={() => void download(s)}>
                {t("prepare.download")}
              </button>
            </section>
          )}
          {needsDownload && !hasLicense && (
            <section>
              <p>{t("prepare.license.unavailable")}</p>
              <a
                href={TERMS_URL}
                onClick={(e) => {
                  e.preventDefault();
                  void openExternal(TERMS_URL).catch((err) =>
                    useStore.getState().setError(t("error.open_link", { detail: detail(err) })),
                  );
                }}
              >
                {t("prepare.license.link")}
              </a>
              <button type="button" onClick={() => void check()}>
                {t("prepare.retry")}
              </button>
            </section>
          )}
        </div>
      );
    }
  }
}
