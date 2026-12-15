import { useEffect, useRef, useState } from "react";
import {
  DEVICE_LOST_PREFIX,
  JOURNAL_FAILED_PREFIX,
  phoneUninstallFinish,
  phoneUninstallPoll,
  phoneUninstallPostcheck,
  phoneUninstallStart,
  type ItemResult,
} from "../api";
import LostPanel from "../components/LostPanel";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { isAlertStop, useStore, type AlertStop } from "../state/store";

/** Cada cuánto se mira si el usuario ya aceptó, y cuánto se espera antes de darla por saltada. */
const POLL_MS = 2000;
const GIVE_UP_MS = 60_000;

export interface PhoneApp {
  package: string;
  name: string;
}

type Row = PhoneApp & { state: "uninstalled" | "skipped" | "failed"; detail?: string };

type Phase =
  | { kind: "idle" }
  | { kind: "starting"; index: number }
  | { kind: "waiting"; index: number; notice?: string; pollError?: string }
  | { kind: "checking" }
  | { kind: "done"; rows: Row[]; checkError?: string }
  | { kind: "lost"; message: string };

type Answer = "gone" | "gave_up" | "lost" | "cancelled";

/** Lo que la pantalla puede hacer con la espera en curso. */
interface Wait {
  pollNow: () => void;
  skip: () => void;
  cancel: () => void;
}

function rowOf(app: PhoneApp, r: ItemResult): Row {
  switch (r.kind) {
    case "uninstalled_on_phone":
      return { ...app, state: "uninstalled" };
    case "skipped_on_phone":
      return { ...app, state: "skipped" };
    case "failed":
      return { ...app, state: "failed", detail: r.detail };
    default:
      return { ...app, state: "failed", detail: r.kind };
  }
}

function Summary({ rows }: { rows: Row[] }) {
  const n = (s: Row["state"]) => rows.filter((r) => r.state === s).length;
  const parts = [
    n("uninstalled") > 0 && plural("phone.summary_uninstalled", n("uninstalled")),
    n("skipped") > 0 && plural("phone.summary_skipped", n("skipped")),
    n("failed") > 0 && plural("phone.summary_failed", n("failed")),
  ].filter(Boolean);
  return (
    <>
      <p role="status">{parts.join(", ")}</p>
      {rows
        .filter((r) => r.state === "failed")
        .map((r) => (
          <p key={r.package} role="alert" className="phone-error">
            {t("phone.error", { name: r.name, detail: r.detail ?? "" })}
          </p>
        ))}
    </>
  );
}

/**
 * Las apps de `/data/preload` no se dejan quitar desde el PC: Globbie abre en el móvil la
 * ventana de desinstalar de Android, el usuario la acepta y aquí se comprueba (cada 2 s, hasta
 * 60 s). Después de la última app llega el post-check; una alerta roja para todo.
 */
export default function PhoneUninstall({
  apps,
  onBlocking,
  onResult,
}: {
  apps: PhoneApp[];
  /** `true` mientras corre la tanda y si se perdió el móvil: no se puede seguir al siguiente paso. */
  onBlocking: (blocking: boolean) => void;
  onResult: (pkg: string, result: ItemResult) => void;
}) {
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const lastStop = useStore((s) => s.lastStop);
  const running = useRef(false);
  const dead = useRef(false);
  const wait = useRef<Wait | null>(null);
  const lostRef = useRef(false);

  // Al salir de la pantalla no queda ningún temporizador ni se manda nada más al móvil.
  useEffect(() => {
    dead.current = false;
    return () => {
      dead.current = true;
      wait.current?.cancel();
    };
  }, []);

  /** Espera a que el usuario acepte (`gone`), desista o pasen 60 s (`gave_up`). */
  const waitForAnswer = (pkg: string, index: number) =>
    new Promise<Answer>((resolve) => {
      let ticks = 0;
      let inFlight = false;
      let settled = false;
      const settle = (answer: Answer) => {
        if (settled) return;
        settled = true;
        clearInterval(timer);
        wait.current = null;
        resolve(answer);
      };
      const pollOnce = async (manual: boolean) => {
        if (inFlight || settled) return;
        inFlight = true;
        try {
          const state = await phoneUninstallPoll(pkg);
          if (settled) return;
          if (state === "gone") settle("gone");
          else
            setPhase({
              kind: "waiting",
              index,
              notice: manual ? t("phone.not_yet") : undefined,
            });
        } catch (e) {
          if (settled) return;
          const msg = detail(e);
          if (msg.startsWith(DEVICE_LOST_PREFIX)) settle("lost");
          else setPhase({ kind: "waiting", index, pollError: t("phone.poll_error", { detail: msg }) });
        } finally {
          inFlight = false;
        }
      };
      const timer = setInterval(() => {
        ticks++;
        if (ticks * POLL_MS >= GIVE_UP_MS) settle("gave_up");
        else void pollOnce(false);
      }, POLL_MS);
      wait.current = {
        pollNow: () => void pollOnce(true),
        skip: () => settle("gave_up"),
        cancel: () => settle("cancelled"),
      };
    });

  const lose = () => {
    lostRef.current = true;
    setPhase({ kind: "lost", message: t("phone.lost") });
  };

  const run = async () => {
    if (running.current) return;
    running.current = true;
    onBlocking(true);
    useStore.getState().setWriting(true);
    const rows: Row[] = [];
    // El historial no se pudo escribir: la tanda se para como la limpieza (parada de alerta).
    let journalStop = false;
    const journalFailed = (msg: string) => {
      journalStop = true;
      useStore.getState().raiseStop({ kind: "journal_failed", detail: msg });
    };
    const record = (app: PhoneApp, r: ItemResult) => {
      rows.push(rowOf(app, r));
      onResult(app.package, r);
    };
    try {
      for (let i = 0; i < apps.length; i++) {
        const app = apps[i];
        if (dead.current) return;
        setPhase({ kind: "starting", index: i });
        try {
          await phoneUninstallStart(app.package);
        } catch (e) {
          const msg = detail(e);
          if (dead.current) return;
          if (msg.startsWith(DEVICE_LOST_PREFIX)) return lose();
          if (msg.startsWith(JOURNAL_FAILED_PREFIX)) {
            journalFailed(msg);
            break;
          }
          record(app, { kind: "failed", detail: msg });
          continue;
        }
        if (dead.current) return;
        setPhase({ kind: "waiting", index: i });
        const answer = await waitForAnswer(app.package, i);
        if (answer === "cancelled" || dead.current) return;
        if (answer === "lost") return lose();
        try {
          record(app, await phoneUninstallFinish(app.package, answer === "gave_up"));
        } catch (e) {
          const msg = detail(e);
          if (dead.current) return;
          if (msg.startsWith(DEVICE_LOST_PREFIX)) return lose();
          if (msg.startsWith(JOURNAL_FAILED_PREFIX)) {
            journalFailed(msg);
            break;
          }
          record(app, { kind: "failed", detail: msg });
        }
      }
      if (dead.current) return;
      setPhase({ kind: "checking" });
      try {
        const check = await phoneUninstallPostcheck();
        if (dead.current) return;
        // Una alerta roja del móvil pesa más que el aviso del historial.
        if (isAlertStop(check.stopped)) useStore.getState().raiseStop(check.stopped, check.batch ?? undefined);
        else if (journalStop && check.batch !== null) {
          const st = useStore.getState().lastStop;
          if (st) useStore.getState().raiseStop(st.stop as AlertStop, check.batch);
        }
        if (check.stopped?.kind === "device_lost" || check.stopped?.kind === "wrong_device") return lose();
        setPhase({ kind: "done", rows });
      } catch (e) {
        const msg = detail(e);
        if (dead.current) return;
        if (msg.startsWith(DEVICE_LOST_PREFIX)) return lose();
        setPhase({ kind: "done", rows, checkError: t("phone.check_failed", { detail: msg }) });
      }
    } finally {
      running.current = false;
      useStore.getState().setWriting(false);
      if (!dead.current) onBlocking(lostRef.current);
    }
  };

  // Con una parada sin resolver no se ofrece empezar.
  if (phase.kind === "idle" && lastStop !== null) return null;

  const current = (index: number) => apps[index];
  return (
    <section className="tier-card phone-uninstall">
      <h3>{plural("phone.title", apps.length)}</h3>

      {phase.kind === "idle" && (
        <>
          <p className="muted">{t("phone.hint")}</p>
          <ul>
            {apps.map((a) => (
              <li key={a.package}>{a.name}</li>
            ))}
          </ul>
          <button type="button" className="primary" onClick={() => void run()}>
            {t("phone.start")}
          </button>
        </>
      )}

      {phase.kind === "starting" && (
        <>
          <p className="muted">{t("phone.count", { n: phase.index + 1, total: apps.length })}</p>
          <p>{t("phone.starting")}</p>
        </>
      )}

      {phase.kind === "waiting" && (
        <>
          <p className="muted">{t("phone.count", { n: phase.index + 1, total: apps.length })}</p>
          <p className="phone-current">{t("phone.accept", { name: current(phase.index).name })}</p>
          <p className="muted">{t("phone.timeout_hint")}</p>
          {phase.notice && <p role="status">{phase.notice}</p>}
          {phase.pollError && (
            <p role="alert" className="phone-error">
              {phase.pollError}
            </p>
          )}
          <div className="phone-actions">
            <button type="button" className="primary" onClick={() => wait.current?.pollNow()}>
              {t("phone.accepted")}
            </button>
            <button type="button" onClick={() => wait.current?.skip()}>
              {t("phone.skip")}
            </button>
          </div>
        </>
      )}

      {phase.kind === "checking" && (
        <>
          <div role="progressbar" aria-label={t("phone.checking")} className="progress indeterminate" />
          <p className="muted">{t("phone.checking")}</p>
        </>
      )}

      {phase.kind === "done" && (
        <>
          <Summary rows={phase.rows} />
          {phase.checkError && (
            <p role="alert" className="phone-error">
              {phase.checkError}
            </p>
          )}
        </>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}
    </section>
  );
}
