import { useCallback, useEffect, useRef, useState } from "react";
import { autostartStates, type AutostartState, type ManualRules } from "../api";
import { plural, t } from "../i18n/t";
import { detail } from "../state/errors";

type Load =
  | { kind: "loading" }
  | { kind: "unsupported" }
  | { kind: "failed"; message: string }
  | { kind: "ready"; states: Map<string, AutostartState> };

const mark = (v: boolean | null) =>
  v === true ? t("autostart.on") : v === false ? t("autostart.off") : t("autostart.unknown");

/**
 * Lista de las apps de las «4 reglas» con su inicio automático y su inicio asociado, leídos del
 * móvil (solo lectura). Si el perfil no sabe leerlos, enseña solo los nombres.
 */
export default function AutostartList({ apps }: { apps: ManualRules[] }) {
  const [load, setLoad] = useState<Load>({ kind: "loading" });
  const reqId = useRef(0);
  const key = apps.map((a) => a.package).join(",");

  const refresh = useCallback(async () => {
    const id = ++reqId.current;
    setLoad({ kind: "loading" });
    try {
      const out = await autostartStates(key ? key.split(",") : []);
      if (id !== reqId.current) return;
      setLoad(out == null ? { kind: "unsupported" } : { kind: "ready", states: new Map(out.map((s) => [s.package, s])) });
    } catch (e) {
      if (id === reqId.current) setLoad({ kind: "failed", message: detail(e) });
    }
  }, [key]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const states = load.kind === "ready" ? load.states : undefined;
  const missing = states
    ? apps.filter((a) => {
        const s = states.get(a.package);
        return s?.autostart === false || s?.associated === false;
      }).length
    : 0;

  return (
    <div className="autostart-list">
      <ul>
        {apps.map((a) => {
          const s = states?.get(a.package);
          return (
            <li key={a.package}>
              {a.name ?? a.package}
              {s && (
                <span className="muted autostart-meta">
                  <span>
                    {t("autostart.auto")}: <span className={s.autostart === false ? "warn" : undefined}>{mark(s.autostart)}</span>
                  </span>
                  <span>
                    {t("autostart.assoc")}: <span className={s.associated === false ? "warn" : undefined}>{mark(s.associated)}</span>
                  </span>
                </span>
              )}
            </li>
          );
        })}
      </ul>
      {load.kind === "failed" && <p role="alert" className="blocked-msg">{t("autostart.failed", { detail: load.message })}</p>}
      {states && apps.length > 0 && (
        <p className="muted">{missing > 0 ? plural("autostart.missing", missing) : t("autostart.all_on")}</p>
      )}
      {load.kind !== "unsupported" && apps.length > 0 && (
        <button type="button" disabled={load.kind === "loading"} onClick={() => void refresh()}>
          {load.kind === "loading" ? t("autostart.checking") : t("autostart.recheck")}
        </button>
      )}
    </div>
  );
}
