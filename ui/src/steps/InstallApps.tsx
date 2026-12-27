import { useCallback, useEffect, useRef, useState } from "react";
import {
  DEVICE_LOST_PREFIX,
  getGuide,
  installApps,
  installDropped,
  forceStep,
  installPlan,
  keyboardChoices,
  markAppInstalled,
  markStep,
  onAppInstallProgress,
  onFileDrop,
  openPlayStore,
  packageInstalled,
  setKeyboard,
  stepGate,
  type AppInstallProgress,
  type AppInstallResult,
  type AppRow,
  type Gate,
  type InstallPlan,
  type KeyboardChoice,
  type Level,
  type RestoreTarget,
  type StopReason,
} from "../api";
import ChoiceSwitch from "../components/ChoiceSwitch";
import LostPanel from "../components/LostPanel";
import { StopPanel } from "../components/RedAlertPanel";
import RestoreResult, { type Restore } from "../components/RestoreResult";
import SlideViewer from "../guides/SlideViewer";
import type { GuideDto } from "../guides/types";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";
import { lostMessage, runRestore } from "../state/restore";
import { isAlertStop, useStore } from "../state/store";

const RECORDERS = ["shizucallrecorder", "callvault"];
const GOOGLE_GUIDE = "servicios-google";
const POLL_MS = 3000;
/** 5 minutos de comprobaciones cada 3 s. */
const POLL_MAX = 100;

type Phase =
  | { kind: "loading" }
  | { kind: "failed"; detail: string }
  | { kind: "lost"; message: string }
  | { kind: "ready"; plan: InstallPlan };

/** Solo cuenta un avance con la forma del paso 4 (el de adb del paso 1 es `{downloaded,total}`). */
function isStepProgress(p: unknown): p is AppInstallProgress {
  return typeof p === "object" && p !== null && "id" in p && "phase" in p;
}

function progressText(p: AppInstallProgress): string {
  if (p.phase === "download") {
    const [got, total] = p.bytes ?? [0, null];
    return total ? t("install.phase.download", { pct: Math.round((got / total) * 100) }) : t("install.phase.download_wait");
  }
  if (p.phase === "install") return t("install.phase.install");
  return t("install.phase.generic");
}

/** Estado de la app en el móvil; `null` si falta. */
function rowStatus(r: AppRow): string | null {
  if (r.status === "installed") return t("install.already");
  if (r.marked) return t("install.marked");
  if (r.status === "disabled") return t("install.disabled");
  return null;
}

const succeeded = (res: AppInstallResult) => res.kind === "installed" || res.kind === "already_installed";

/**
 * Etiqueta de una fila de Herramientas u Opcionales: lo que hay o lo que va a pasar. Con una parada
 * sin resolver (`alerted`) no se puede instalar nada y la lista aún no se ha vuelto a leer.
 */
function rowTag(r: AppRow, chosen: boolean, res: AppInstallResult | undefined, alerted: boolean): { text: string; cls: string } {
  if (isDone(r)) return { text: rowStatus(r) ?? t("install.already"), cls: "" };
  if (alerted) {
    return res && succeeded(res)
      ? { text: t("install.already"), cls: "" }
      : { text: t("install.not_installed"), cls: " stays" };
  }
  if (res && !succeeded(res)) {
    return chosen ? { text: t("install.retry_tag"), cls: " install" } : { text: t("install.not_installed"), cls: " stays" };
  }
  return chosen ? { text: t("install.will"), cls: " install" } : { text: t("install.wont"), cls: " stays" };
}

/** Instalada en el móvil o marcada a mano por el usuario: no se vuelve a instalar. */
const isDone = (r: AppRow) => r.status === "installed" || r.marked;

type InstallFilter = "all" | "pending" | "installed";

function matchesInstallFilter(r: AppRow, needle: string, filter: InstallFilter): boolean {
  if (needle && !`${r.name} ${r.id} ${r.packages.join(" ")} ${r.warning ?? ""}`.toLowerCase().includes(needle)) {
    return false;
  }
  if (filter === "pending") return !isDone(r);
  if (filter === "installed") return isDone(r);
  return true;
}

type PlayState = "idle" | "polling" | "installed" | "timeout";

/** Una app de Google: abre Play Store en el móvil y pregunta cada 3 s hasta 5 minutos. */
function GoogleRow({ row, onInstalled }: { row: AppRow; onInstalled: () => void }) {
  const [state, setState] = useState<PlayState>(row.status === "installed" ? "installed" : "idle");
  const [error, setError] = useState<string>();
  const pkg = row.packages[0];
  // El padre pasa una función nueva en cada pintado: se guarda aparte para no reiniciar la cuenta.
  const installedRef = useRef(onInstalled);
  installedRef.current = onInstalled;

  useEffect(() => {
    if (row.status === "installed") {
      setState("installed");
    } else {
      setState((prev) => (prev === "installed" ? "idle" : prev));
    }
  }, [row.status]);

  useEffect(() => {
    if (state !== "polling") return;
    let ticks = 0;
    let alive = true;
    const timer = setInterval(() => {
      const last = ++ticks >= POLL_MAX;
      packageInstalled(pkg)
        .then((yes) => {
          if (!alive) return;
          if (yes) {
            alive = false;
            clearInterval(timer);
            setState("installed");
            installedRef.current();
          } else if (last) {
            setState("timeout");
          }
        })
        .catch((e) => {
          if (!alive) return;
          alive = false;
          clearInterval(timer);
          setError(t("install.play_error", { detail: detail(e) }));
          setState("idle");
        });
    }, POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [state, pkg]);

  const open = async () => {
    setError(undefined);
    try {
      await openPlayStore(pkg);
      setState("polling");
    } catch (e) {
      setError(detail(e));
    }
  };

  return (
    <li className="plan-row">
      <div className="plan-main">
        <strong>{row.name}</strong>
        {state === "polling" && <p className="muted">{t("install.play_waiting")}</p>}
        {state === "timeout" && <p className="muted">{t("install.play_timeout")}</p>}
        {error && <p className="blocked-msg">{error}</p>}
      </div>
      {state === "installed" ? (
        <span className="tag">{t("install.play_installed")}</span>
      ) : state === "timeout" ? (
        <button type="button" onClick={() => setState("polling")}>
          {t("install.play_recheck")}
        </button>
      ) : (
        <button type="button" disabled={state === "polling"} onClick={() => void open()}>
          {t("install.play_open")}
        </button>
      )}
    </li>
  );
}

export default function InstallApps() {
  const level: Level = useStore((s) => s.level);
  const device = useStore((s) => s.device);
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [gate, setGate] = useState<Gate>();
  const [gateError, setGateError] = useState(false);
  const [guideError, setGuideError] = useState(false);
  const [keyboardBusy, setKeyboardBusy] = useState(false);
  const seeded = useRef(false);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [recorder, setRecorder] = useState<string>("");
  const [ack, setAck] = useState(false);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<Record<string, AppInstallProgress>>({});
  const [results, setResults] = useState<Record<string, AppInstallResult>>({});
  const [installError, setInstallError] = useState<string>();
  const [guide, setGuide] = useState<GuideDto>();
  const [keyboards, setKeyboards] = useState<KeyboardChoice[]>([]);
  const [keyboardMsg, setKeyboardMsg] = useState<string>();
  const [dropped, setDropped] = useState<{ name: string; result: AppInstallResult }[]>([]);
  const [dropError, setDropError] = useState<string>();
  const [restore, setRestore] = useState<Restore>({ kind: "idle" });
  const [forceAsk, setForceAsk] = useState(false);
  const [marking, setMarking] = useState(false);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<InstallFilter>("all");
  const lastStop = useStore((s) => s.lastStop);
  const mounted = useRef(true);

  /**
   * Parada de una orden que escribe: alerta roja o fallo del historial → panel con «Restaurar»
   * (y nada más que escriba); móvil perdido u otro móvil → volver a conectar. `true` si paró.
   */
  const handleStop = useCallback((stop: StopReason | null, lastBatch?: number): boolean => {
    if (isAlertStop(stop)) {
      useStore.getState().raiseStop(stop, lastBatch);
      if (mounted.current) setRestore({ kind: "idle" });
      return true;
    }
    const lost = lostMessage(stop, t("tweak.lost_applying"));
    if (lost) {
      if (mounted.current) setPhase({ kind: "lost", message: lost });
      return true;
    }
    return false;
  }, []);

  /** Error de una orden: sin móvil se vuelve a conectar; si no, `false` y lo enseña quien llama. */
  const lostError = useCallback((msg: string): boolean => {
    if (!msg.startsWith(DEVICE_LOST_PREFIX)) return false;
    if (mounted.current) setPhase({ kind: "lost", message: t("debloat.lost") });
    return true;
  }, []);

  const refreshGate = useCallback(async () => {
    try {
      const g = await stepGate("install_apps");
      if (mounted.current) {
        setGate(g);
        setGateError(false);
      }
    } catch {
      if (mounted.current) {
        setGate(undefined);
        setGateError(true);
      }
    }
  }, []);

  const refreshKeyboards = useCallback(async () => {
    try {
      const k = await keyboardChoices();
      if (mounted.current) setKeyboards(k);
    } catch {
      if (mounted.current) setKeyboards([]);
    }
  }, []);

  const load = useCallback(async () => {
    try {
      const plan = await installPlan();
      if (!mounted.current) return;
      setPhase({ kind: "ready", plan });
      // Solo la primera lectura marca las apps de partida: después se respeta lo que el usuario quitó.
      const installed = new Set(plan.rows.filter((r) => r.status === "installed").map((r) => r.id));
      if (!seeded.current) {
        seeded.current = true;
        setChecked(new Set(plan.rows.filter((r) => r.source === "github" && r.preselected).map((r) => r.id)));
      } else {
        setChecked((prev) => new Set([...prev].filter((id) => !installed.has(id))));
      }
    } catch (e) {
      if (!mounted.current) return;
      const msg = detail(e);
      setPhase(msg.startsWith(DEVICE_LOST_PREFIX) ? { kind: "lost", message: msg } : { kind: "failed", detail: msg });
    }
  }, []);

  useEffect(() => {
    mounted.current = true;
    void load();
    void refreshGate();
    void refreshKeyboards();
    return () => {
      mounted.current = false;
    };
  }, [load, refreshGate, refreshKeyboards]);

  // Avance de la descarga e instalación (se suelta al salir de la pantalla).
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    onAppInstallProgress((p) => {
      if (isStepProgress(p)) setProgress((prev) => ({ ...prev, [p.id]: p }));
    })
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const gmsOff = phase.kind === "ready" && !phase.plan.gms_enabled;
  const profileId = device && "profile_match" in device && device.profile_match.kind !== "no_profile"
    ? device.profile_match.profile_id
    : undefined;

  // La guía de los servicios de Google solo hace falta con ellos apagados.
  useEffect(() => {
    if (!gmsOff || !profileId) return;
    let cancelled = false;
    getGuide(profileId, GOOGLE_GUIDE)
      .then((g) => {
        if (!cancelled) {
          setGuide(g);
          setGuideError(false);
        }
      })
      .catch(() => {
        if (!cancelled) setGuideError(true);
      });
    return () => {
      cancelled = true;
    };
  }, [gmsOff, profileId]);

  // Soltar un .apk/.apkm/.apks sobre la ventana.
  const dropping = useRef(false);
  const [droppingBusy, setDroppingBusy] = useState(false);
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    onFileDrop(async (paths) => {
      if (dropping.current || useStore.getState().writing) return;
      dropping.current = true;
      if (mounted.current) {
        setDroppingBusy(true);
        setDropError(undefined);
      }
      useStore.getState().setWriting(true);
      try {
        for (const path of paths) {
          // Con una parada sin resolver no se instala nada más.
          if (useStore.getState().lastStop) break;
          const out = await installDropped(path);
          const name = out.package ?? path.split(/[\\/]/).pop() ?? t("install.dropped_unknown");
          if (mounted.current) setDropped((d) => [...d, { name, result: out.result }]);
          if (handleStop(out.stopped, out.batch ?? undefined)) return;
        }
        if (mounted.current) {
          void load();
          void refreshGate();
          void refreshKeyboards();
        }
      } catch (e) {
        const msg = detail(e);
        if (!lostError(msg) && mounted.current) setDropError(msg);
      } finally {
        dropping.current = false;
        useStore.getState().setWriting(false);
        if (mounted.current) setDroppingBusy(false);
      }
    })
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [load, refreshGate, refreshKeyboards, handleStop, lostError]);

  if (phase.kind === "loading") return <p className="muted">{t("install.loading")}</p>;
  if (phase.kind === "lost") return <LostPanel message={phase.message} />;
  if (phase.kind === "failed") {
    return (
      <div role="alert">
        <p>{t("install.plan_failed")}</p>
        <p className="muted">{t("debloat.failed_detail", { detail: phase.detail })}</p>
        <button type="button" onClick={() => void load()}>
          {t("install.retry")}
        </button>
      </div>
    );
  }

  const { plan } = phase;
  const novato = level === "novato";
  const github = plan.rows.filter((r) => r.source === "github");
  const google = plan.rows.filter((r) => r.source === "google");
  // CallVault solo en Avanzado (el PC ya lo filtra; aquí se repite por seguridad).
  const optional = plan.rows.filter(
    (r) => r.source === "optional" && (r.id !== "callvault" || level === "avanzado"),
  );
  const recorders = optional.filter((r) => RECORDERS.includes(r.id));
  const otherOptional = optional.filter((r) => !RECORDERS.includes(r.id));
  const chosenRecorder = recorders.find((r) => r.id === recorder);
  const isCallVault = recorder === "callvault";

  const ids = [
    ...github.filter((r) => checked.has(r.id) && !isDone(r)).map((r) => r.id),
    ...otherOptional.filter((r) => checked.has(r.id) && !isDone(r)).map((r) => r.id),
    ...(chosenRecorder && !isDone(chosenRecorder) ? [chosenRecorder.id] : []),
  ];
  const alerted = lastStop !== null;
  const canInstall =
    !busy && !keyboardBusy && !droppingBusy && !alerted && ids.length > 0 && (!isCallVault || ack);

  const toggle = (id: string) =>
    setChecked((prev) => {
      const next = new Set(prev);
      if (!next.delete(id)) next.add(id);
      return next;
    });

  const install = async () => {
    setBusy(true);
    setInstallError(undefined);
    setProgress({});
    // Lo que se reintenta empieza de cero: el fallo anterior ya no cuenta.
    setResults((prev) => Object.fromEntries(Object.entries(prev).filter(([id]) => !ids.includes(id))));
    useStore.getState().setWriting(true);
    try {
      const out = await installApps(ids);
      if (!mounted.current) return;
      setResults((prev) => ({ ...prev, ...Object.fromEntries(out.results) }));
      if (handleStop(out.stopped, out.batch ?? undefined)) return;
      await load();
      await refreshGate();
      await refreshKeyboards();
    } catch (e) {
      const msg = detail(e);
      if (!lostError(msg) && mounted.current) setInstallError(msg);
    } finally {
      useStore.getState().setWriting(false);
      if (mounted.current) setBusy(false);
    }
  };

  const chooseKeyboard = async (id: string) => {
    setKeyboardMsg(undefined);
    setKeyboardBusy(true);
    useStore.getState().setWriting(true);
    try {
      const out = await setKeyboard(id);
      if (!mounted.current) return;
      const failed = out.stopped !== null || out.results.some(([, r]) => r.kind !== "applied" && r.kind !== "already_done");
      setKeyboardMsg(failed ? t("install.keyboard_failed") : t("install.keyboard_done"));
      if (handleStop(out.stopped, out.batches.at(-1))) return;
      await refreshKeyboards();
      await refreshGate();
    } catch (e) {
      const msg = detail(e);
      if (!lostError(msg) && mounted.current) setKeyboardMsg(`${t("install.keyboard_failed")} ${msg}`);
    } finally {
      useStore.getState().setWriting(false);
      if (mounted.current) setKeyboardBusy(false);
    }
  };

  const restoreNow = async (target: RestoreTarget) => {
    if (restore.kind === "working") return;
    setRestore({ kind: "working" });
    const run = await runRestore(target, { lostStopped: t("tweak.lost_applying"), lost: t("debloat.lost") });
    if (!mounted.current) return;
    if (run.kind === "lost") {
      setRestore({ kind: "idle" });
      setPhase({ kind: "lost", message: run.message });
      return;
    }
    setRestore(run);
    // Lo instalado puede haberse quitado: manda lo que diga el móvil.
    setResults({});
    void load();
    void refreshGate();
    void refreshKeyboards();
  };

  const proceed = async () => {
    try {
      await markStep("install_apps", "done");
      useStore.getState().completeInstallApps();
    } catch (e) {
      useStore.getState().setError(detail(e));
    }
  };

  /** «Continuar igualmente»: el usuario sigue con la puerta cerrada (queda anotado). */
  const forceProceed = async () => {
    try {
      await forceStep("install_apps");
      useStore.getState().completeInstallApps();
    } catch (e) {
      setForceAsk(false);
      useStore.getState().setError(detail(e));
    }
  };

  /** El usuario dice que la app está bien instalada aunque Globbie no la vea (o quita la marca). */
  const markApp = async (id: string, marked: boolean) => {
    setMarking(true);
    try {
      await markAppInstalled(id, marked);
      if (!mounted.current) return;
      await load();
      await refreshGate();
    } catch (e) {
      useStore.getState().setError(detail(e));
    } finally {
      if (mounted.current) setMarking(false);
    }
  };

  /** Fila de Herramientas u Opcionales: estado, deslizador (si se puede elegir) y marca a mano. */
  const appRow = (r: AppRow) => {
    const chosen = checked.has(r.id);
    const res = results[r.id];
    const prog = progress[r.id];
    const tag = rowTag(r, chosen, res, alerted);
    const justInstalled = alerted && res !== undefined && succeeded(res);
    const markText = r.marked ? t("install.unmark") : t("install.mark_installed");
    return (
      <li key={r.id} className="plan-row">
        <div className="plan-main">
          <strong>{r.name}</strong>
          {r.warning && <p className="muted">{r.warning}</p>}
          {r.status === "disabled" && !r.marked && <p className="muted">{t("install.disabled")}</p>}
          {busy && prog && !res && <p className="muted">{progressText(prog)}</p>}
          {res && <p className={succeeded(res) ? "muted" : "blocked-msg"}>{res.message}</p>}
          {r.status !== "installed" && !justInstalled && (
            <button
              type="button"
              className="link-btn"
              aria-label={`${markText}: ${r.name}`}
              disabled={busy || marking}
              onClick={() => void markApp(r.id, !r.marked)}
            >
              {markText}
            </button>
          )}
        </div>
        <span className={`tag${tag.cls}`}>{tag.text}</span>
        {!novato && !isDone(r) && !justInstalled && (
          <ChoiceSwitch
            checked={chosen}
            disabled={busy}
            onChange={() => toggle(r.id)}
            off={t("install.choose_off")}
            on={t("install.choose_on")}
            label={t("install.choose_aria", { name: r.name })}
          />
        )}
      </li>
    );
  };

  const official = keyboards.find((k) => k.official);
  const keyboardRows = novato && official ? [official] : keyboards;
  const needle = query.trim().toLowerCase();
  const filtering = needle.length > 0 || filter !== "all";
  const visibleGithub = github.filter((r) => matchesInstallFilter(r, needle, filter));
  const visibleOptional = otherOptional.filter((r) => matchesInstallFilter(r, needle, filter));
  const visibleRecorders = recorders.filter((r) => matchesInstallFilter(r, needle, filter));
  const showTools = !filtering || visibleGithub.length > 0;
  const showOptional =
    !novato && optional.length > 0 && (!filtering || visibleOptional.length > 0 || visibleRecorders.length > 0);
  const noMatches = filtering && !showTools && !showOptional;
  const visibleIds = new Set([
    ...visibleGithub.map((r) => r.id),
    ...visibleOptional.map((r) => r.id),
    ...visibleRecorders.map((r) => r.id),
  ]);
  const hiddenSelected = ids.filter((id) => !visibleIds.has(id)).length;
  const clearFilter = () => {
    setQuery("");
    setFilter("all");
  };
  const installLabel = busy
    ? t("install.installing")
    : ids.length > 0
      ? plural("install.button_count", ids.length)
      : t("install.button");
  // El aviso de CallVault y su casilla van con las grabadoras; si el filtro las esconde, junto al
  // botón de instalar, que sin aceptar queda bloqueado.
  const callVaultAck = isCallVault && (
    <label className="toggle">
      <input type="checkbox" checked={ack} onChange={() => setAck(!ack)} />
      {t("install.ack")}
    </label>
  );
  const installControls = (
    <>
      {hiddenSelected > 0 && (
        <div role="status" className="filter-hidden-warn">
          <span>{plural("install.hidden_selected", hiddenSelected)}</span>
          <button type="button" onClick={clearFilter}>
            {t("install.filter_clear")}
          </button>
        </div>
      )}
      {isCallVault && visibleRecorders.length === 0 && (
        <fieldset disabled={busy}>
          <legend>{chosenRecorder?.name}</legend>
          {chosenRecorder?.warning && <p className="blocked-msg">{chosenRecorder.warning}</p>}
          {callVaultAck}
        </fieldset>
      )}
      <p className="muted">{t("install.notice")}</p>
      <button
        type="button"
        className={!forceAsk && canInstall ? "primary" : undefined}
        disabled={!canInstall}
        onClick={() => void install()}
      >
        {installLabel}
      </button>
      {installError && <p role="alert" className="blocked-msg">{installError}</p>}
    </>
  );

  return (
    <div className="install-apps">
      {lastStop && (
        <StopPanel
          stop={lastStop.stop}
          level={level}
          lastBatch={lastStop.stop.kind === "red_alert" ? lastStop.lastBatch : undefined}
          working={restore.kind === "working"}
          onRestore={(target) => void restoreNow(target)}
        />
      )}
      <RestoreResult restore={restore} alerted={alerted} />
      {(github.length > 0 || (!novato && optional.length > 0)) && (
        <div className="filter-bar">
          <input
            type="search"
            className="filter-input"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("install.search_placeholder")}
            aria-label={t("install.search_aria")}
          />
          <div className="filter-chips" role="group" aria-label={t("install.search_aria")}>
            {(["all", "pending", "installed"] as const).map((kind) => (
              <button
                key={kind}
                type="button"
                className="filter-chip"
                aria-pressed={filter === kind}
                onClick={() => setFilter(kind)}
              >
                {t(`install.filter_${kind}`)}
              </button>
            ))}
          </div>
        </div>
      )}
      {noMatches && (
        <div className="filter-empty">
          <span className="muted">{t("install.filter_empty")}</span>
          <button type="button" onClick={clearFilter}>
            {t("install.filter_clear")}
          </button>
        </div>
      )}
      {showTools && (
        <section className="tier-card">
          <h3>{t("install.tools")}</h3>
          <p className="muted">{t("install.tools_intro")}</p>
          <ul className="plan-rows">
            {visibleGithub.map(appRow)}
          </ul>
          {installControls}
        </section>
      )}
      {!showTools && <div className="tier-card">{installControls}</div>}

      {showOptional && (
        <section className="tier-card">
          <h3>{t("install.optional")}</h3>
          <p className="muted">{t("install.optional_intro")}</p>
          {visibleOptional.length > 0 && (
            <ul className="plan-rows">{visibleOptional.map(appRow)}</ul>
          )}
          {visibleRecorders.length > 0 && (
            <fieldset disabled={busy}>
              <legend>{t("install.recorder")}</legend>
              <label className="toggle">
                <input
                  type="radio"
                  name="recorder"
                  aria-label={t("install.recorder_none")}
                  checked={recorder === ""}
                  onChange={() => {
                    setRecorder("");
                    setAck(false);
                  }}
                />
                {t("install.recorder_none")}
              </label>
              {visibleRecorders.map((r) => (
                <label key={r.id} className="toggle">
                  <input
                    type="radio"
                    name="recorder"
                    aria-label={r.name}
                    checked={recorder === r.id}
                    onChange={() => {
                      setRecorder(r.id);
                      setAck(false);
                    }}
                  />
                  {r.name}
                  {rowStatus(r) && <span className="tag">{rowStatus(r)}</span>}
                </label>
              ))}
              {chosenRecorder?.warning && <p className="blocked-msg">{chosenRecorder.warning}</p>}
              {callVaultAck}
              {chosenRecorder && results[chosenRecorder.id] && <p className="muted">{results[chosenRecorder.id].message}</p>}
            </fieldset>
          )}
        </section>
      )}

      <section className="tier-card">
        <h3>{t("install.google")}</h3>
        {gmsOff ? (
          <>
            <p className="muted">{t("install.google_off")}</p>
            {guide && <SlideViewer guide={guide} level={level} onFinish={() => {}} />}
            {guideError && !guide && <p role="alert" className="blocked-msg">{t("install.guide_failed")}</p>}
            <button
              type="button"
              className={!forceAsk && !canInstall && gmsOff ? "primary" : undefined}
              onClick={() => void load()}
            >
              {t("install.google_activated")}
            </button>
          </>
        ) : (
          <>
            <p className="muted">{t("install.google_intro")}</p>
            <ul className="plan-rows">
              {google.map((r) => (
                <GoogleRow
                  key={r.id}
                  row={r}
                  onInstalled={() => {
                    void refreshGate();
                    void refreshKeyboards();
                  }}
                />
              ))}
            </ul>
          </>
        )}
      </section>

      <section className="tier-card drop-zone">
        <h3>{t("install.drop_title")}</h3>
        <p className="muted">{t("install.drop")}</p>
        {droppingBusy && <p role="status" className="muted">{t("install.installing")}</p>}
        {dropped.map((d, i) => (
          <p key={`${d.name}${i}`} className={d.result.kind === "installed" || d.result.kind === "already_installed" ? "muted" : "blocked-msg"}>
            {d.result.message}
          </p>
        ))}
        {dropError && <p role="alert" className="blocked-msg">{dropError}</p>}
      </section>

      {keyboardRows.length > 0 && (
        <section className="tier-card">
          <h3>{t("install.keyboard")}</h3>
          <p className="muted">{t("install.keyboard_intro")}</p>
          <ul className="plan-rows">
            {keyboardRows.map((k) => (
              <li key={k.id} className="plan-row">
                <div className="plan-main">
                  <strong>{k.official ? k.label : t("install.keyboard_other")}</strong>
                  {!novato && (
                    <p className="muted">
                      <code>{k.id}</code>
                    </p>
                  )}
                </div>
                {k.is_default ? (
                  <span className="tag">{t("install.keyboard_default")}</span>
                ) : (
                  <button
                    type="button"
                    disabled={busy || keyboardBusy || droppingBusy || alerted}
                    onClick={() => void chooseKeyboard(k.id)}
                  >
                    {novato && k.official ? t("install.keyboard_set") : t("install.keyboard_use")}
                  </button>
                )}
              </li>
            ))}
          </ul>
          {keyboardMsg && <p role="status" className="muted">{keyboardMsg}</p>}
        </section>
      )}

      <div className="debloat-actions">
        {gateError && (
          <p role="alert" className="blocked-msg">
            {t("install.gate_failed")}{" "}
            <button type="button" onClick={() => void refreshGate()}>
              {t("install.retry")}
            </button>
          </p>
        )}
        {gate && !gate.open && (
          <div className="muted">
            <p>{t("install.gate_closed")}</p>
            <ul>
              {gate.reasons.map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
          </div>
        )}
        <button
          type="button"
          className={!forceAsk && !canInstall && !gmsOff && !!gate?.open && !alerted ? "primary" : undefined}
          disabled={!gate?.open || busy || keyboardBusy || droppingBusy || alerted}
          onClick={() => void proceed()}
        >
          {t("install.continue")}
        </button>
        {gate && !gate.open && !alerted && !forceAsk && (
          <button type="button" disabled={busy || keyboardBusy || droppingBusy} onClick={() => setForceAsk(true)}>
            {t("install.force")}
          </button>
        )}
        {gate && !gate.open && !alerted && forceAsk && (
          <div role="alertdialog" aria-label={t("install.force")} className="debloat-warn">
            <p>{t("install.force_warn")}</p>
            <button
              type="button"
              className="primary"
              disabled={busy || keyboardBusy || droppingBusy}
              onClick={() => void forceProceed()}
            >
              {t("install.force_yes")}
            </button>{" "}
            <button type="button" onClick={() => setForceAsk(false)}>
              {t("install.force_cancel")}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
