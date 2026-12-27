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
/** Apps como máximo entre dos comprobaciones del móvil (el `BATCH_SIZE` del PC). */
const BATCH_SIZE = 8;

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
  /**
   * `again`: apps que siguen instaladas, para «Empezar» otra vez (leídas del móvil). Con
   * `checkError` no se ofrece: primero tiene que salir bien una comprobación (`round` es la tanda,
   * para volver a leerlas entonces).
   */
  | { kind: "done"; rows: Row[]; checkError?: string; again: PhoneApp[]; round: PhoneApp[] }
  | { kind: "lost"; message: string };

/** `stop`: el usuario pulsó «Parar aquí». */
type Answer = "gone" | "gave_up" | "stop" | "lost" | "cancelled";

/** Lo que la pantalla puede hacer con la espera en curso. */
interface Wait {
  pollNow: () => void;
  skip: () => void;
  stop: () => void;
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
 * 60 s). Cada 8 apps, al «Parar aquí» y al final llega el post-check; una alerta roja para todo.
 * Al terminar, las que siguen instaladas se pueden volver a intentar con «Empezar».
 */
export default function PhoneUninstall({
  apps,
  disabled = false,
  onBlocking,
  onResult,
}: {
  apps: PhoneApp[];
  /** Hay otra cosa en marcha con el móvil: «Empezar» espera. */
  disabled?: boolean;
  /** `true` mientras corre la tanda y si se perdió el móvil: no se puede seguir al siguiente paso. */
  onBlocking: (blocking: boolean) => void;
  onResult: (pkg: string, result: ItemResult) => void;
}) {
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  /** Las apps de la tanda en curso (o de la última). */
  const [list, setList] = useState<PhoneApp[]>(apps);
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
        stop: () => settle("stop"),
        cancel: () => settle("cancelled"),
      };
    });

  const lose = () => {
    lostRef.current = true;
    setPhase({ kind: "lost", message: t("phone.lost") });
  };

  /** Las que no se desinstalaron y el móvil dice que siguen ahí (si no se puede leer, cuentan). */
  const stillInstalled = async (from: PhoneApp[], rows: Row[]): Promise<PhoneApp[] | "lost"> => {
    const left: PhoneApp[] = [];
    for (const app of from) {
      if (rows.some((r) => r.package === app.package && r.state === "uninstalled")) continue;
      try {
        if ((await phoneUninstallPoll(app.package)) === "still_installed") left.push(app);
      } catch (e) {
        if (detail(e).startsWith(DEVICE_LOST_PREFIX)) return "lost";
        left.push(app);
      }
    }
    return left;
  };

  const run = async (round: PhoneApp[]) => {
    if (running.current) return;
    running.current = true;
    setList(round);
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
    let checkError: string | undefined;
    /** Post-check de lo hecho desde el anterior. `ok`: se puede seguir; `stop`: alerta roja. */
    const check = async (): Promise<"ok" | "stop" | "lost" | "dead"> => {
      setPhase({ kind: "checking" });
      try {
        const c = await phoneUninstallPostcheck();
        if (dead.current) return "dead";
        // Una alerta roja del móvil pesa más que el aviso del historial.
        if (isAlertStop(c.stopped)) {
          useStore.getState().raiseStop(c.stopped, c.batch ?? undefined);
          return "stop";
        }
        if (journalStop && c.batch !== null) {
          const st = useStore.getState().lastStop;
          if (st) useStore.getState().raiseStop(st.stop as AlertStop, c.batch);
        }
        if (c.stopped?.kind === "device_lost" || c.stopped?.kind === "wrong_device") return "lost";
        return "ok";
      } catch (e) {
        const msg = detail(e);
        if (dead.current) return "dead";
        if (msg.startsWith(DEVICE_LOST_PREFIX)) return "lost";
        checkError = t("phone.check_failed", { detail: msg });
        // Sin poder comprobar el móvil no se sigue abriendo ventanas.
        return "stop";
      }
    };
    const finishRound = async () => {
      // Con una parada, o sin haber podido comprobar el móvil, no se ofrece volver a empezar.
      const again = useStore.getState().lastStop || checkError ? [] : await stillInstalled(round, rows);
      if (dead.current) return;
      if (again === "lost") return lose();
      setPhase({ kind: "done", rows, checkError, again, round });
    };
    try {
      let sinceCheck = 0;
      let stopped = false;
      for (let i = 0; i < round.length && !stopped; i++) {
        const app = round[i];
        if (dead.current) return;
        if (sinceCheck === BATCH_SIZE) {
          sinceCheck = 0;
          const r = await check();
          if (r === "dead") return;
          if (r === "lost") return lose();
          if (r === "stop") return await finishRound();
        }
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
        sinceCheck++;
        if (dead.current) return;
        setPhase({ kind: "waiting", index: i });
        const answer = await waitForAnswer(app.package, i);
        if (answer === "cancelled" || dead.current) return;
        if (answer === "lost") return lose();
        // «Parar aquí»: esta app se vuelve a desactivar y las que faltan se quedan como están.
        stopped = answer === "stop";
        try {
          record(app, await phoneUninstallFinish(app.package, answer !== "gone"));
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
      const r = await check();
      if (r === "dead") return;
      if (r === "lost") return lose();
      await finishRound();
    } finally {
      running.current = false;
      useStore.getState().setWriting(false);
      if (!dead.current) onBlocking(lostRef.current);
    }
  };

  /** «Comprobar otra vez» tras una comprobación fallida: solo si sale bien se ofrece seguir. */
  const recheck = async (rows: Row[], round: PhoneApp[]) => {
    if (running.current) return;
    running.current = true;
    onBlocking(true);
    useStore.getState().setWriting(true);
    setPhase({ kind: "checking" });
    try {
      let checkError: string | undefined;
      try {
        const c = await phoneUninstallPostcheck();
        if (dead.current) return;
        if (isAlertStop(c.stopped)) useStore.getState().raiseStop(c.stopped, c.batch ?? undefined);
        else if (c.stopped?.kind === "device_lost" || c.stopped?.kind === "wrong_device") return lose();
      } catch (e) {
        const msg = detail(e);
        if (dead.current) return;
        if (msg.startsWith(DEVICE_LOST_PREFIX)) return lose();
        checkError = t("phone.check_failed", { detail: msg });
      }
      const again = useStore.getState().lastStop || checkError ? [] : await stillInstalled(round, rows);
      if (dead.current) return;
      if (again === "lost") return lose();
      setPhase({ kind: "done", rows, checkError, again, round });
    } finally {
      running.current = false;
      useStore.getState().setWriting(false);
      if (!dead.current) onBlocking(lostRef.current);
    }
  };

  // Con una parada sin resolver no se ofrece empezar.
  if (phase.kind === "idle" && lastStop !== null) return null;

  const current = (index: number) => list[index];
  return (
    <section className="tier-card phone-uninstall">
      <h3>{plural("phone.title", list.length)}</h3>

      {phase.kind === "idle" && (
        <>
          <p className="muted">{t("phone.hint")}</p>
          <ul>
            {apps.map((a) => (
              <li key={a.package}>{a.name}</li>
            ))}
          </ul>
          <button type="button" className="primary" disabled={disabled} onClick={() => void run(apps)}>
            {t("phone.start")}
          </button>
        </>
      )}

      {phase.kind === "starting" && (
        <>
          <p className="muted">{t("phone.count", { n: phase.index + 1, total: list.length })}</p>
          <p>{t("phone.starting")}</p>
        </>
      )}

      {phase.kind === "waiting" && (
        <>
          <p className="muted">{t("phone.count", { n: phase.index + 1, total: list.length })}</p>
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
            <button type="button" onClick={() => wait.current?.stop()}>
              {t("phone.stop")}
            </button>
          </div>
          <p className="muted">{t("phone.stop_hint")}</p>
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
            <div role="alert" className="phone-error">
              <p>{phase.checkError}</p>
              {lastStop === null && (
                <button type="button" onClick={() => void recheck(phase.rows, phase.round)}>
                  {t("phone.recheck")}
                </button>
              )}
            </div>
          )}
          {phase.again.length > 0 && lastStop === null && (
            <>
              <p className="muted">{plural("phone.again", phase.again.length)}</p>
              <ul>
                {phase.again.map((a) => (
                  <li key={a.package}>{a.name}</li>
                ))}
              </ul>
              <button type="button" className="primary" disabled={disabled} onClick={() => void run(phase.again)}>
                {t("phone.start")}
              </button>
            </>
          )}
        </>
      )}

      {phase.kind === "lost" && <LostPanel message={phase.message} />}
    </section>
  );
}
