import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { exportSession, type CommandRecord, type Level } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

function hms(ts: string): string {
  const d = new Date(ts);
  return Number.isNaN(d.getTime()) ? ts : d.toLocaleTimeString("es-ES", { hourCycle: "h23" });
}

function ConsoleLine({ rec }: { rec: CommandRecord }) {
  const exit = rec.timed_out
    ? t("console.timed_out")
    : rec.exit_code === null
      ? ""
      : t("console.exit", { code: rec.exit_code });
  return (
    <li className={rec.timed_out || (rec.exit_code ?? 0) !== 0 ? "fail" : ""}>
      <time>{hms(rec.ts)}</time>
      <span className="step">{t(`step.${rec.step}`)}</span>
      <code>{[rec.program, ...rec.args].join(" ")}</code>
      <span className="exit">{exit}</span>
    </li>
  );
}

const ORDER_KEY = "globbie.console.newestFirst";

function savedNewestFirst(): boolean {
  try {
    return localStorage.getItem(ORDER_KEY) !== "false";
  } catch {
    return true;
  }
}

export default function Console({ level, lines }: { level: Level; lines: CommandRecord[] }) {
  const [expanded, setExpanded] = useState(false);
  // Por defecto, los registros más nuevos arriba; la elección se recuerda.
  const [newestFirst, setNewestFirst] = useState(savedNewestFirst);
  const setError = useStore((s) => s.setError);
  if (level === "novato") return null;

  const open = level === "avanzado" || expanded;
  const header = t(lines.length === 1 ? "console.header_one" : "console.header_other", {
    n: lines.length,
  });

  const toggleOrder = () => {
    const next = !newestFirst;
    setNewestFirst(next);
    try {
      localStorage.setItem(ORDER_KEY, String(next));
    } catch {
      // Sin almacenamiento local, el orden vale solo para esta sesión.
    }
  };
  const ordered = lines.map((rec, i) => ({ rec, i }));
  if (newestFirst) ordered.reverse();

  const exportLogs = async () => {
    try {
      const dest = await save({ defaultPath: t("console.export_default_name") });
      if (!dest) return;
      await exportSession(dest);
    } catch (e) {
      setError(t("error.export", { detail: detail(e) }));
    }
  };

  return (
    <section className="console">
      <header>
        {level === "intermedio" ? (
          <button type="button" aria-expanded={open} onClick={() => setExpanded((v) => !v)}>
            {header}
          </button>
        ) : (
          <span>{header}</span>
        )}
        <div className="actions">
          <button type="button" aria-pressed={newestFirst} onClick={toggleOrder}>
            {t(newestFirst ? "console.order_newest" : "console.order_oldest")}
          </button>
          <button type="button" onClick={() => void exportLogs()}>
            {t("console.export")}
          </button>
        </div>
      </header>
      {open &&
        (lines.length === 0 ? (
          <p className="muted">{t("console.empty")}</p>
        ) : (
          <ul>
            {ordered.map(({ rec, i }) => (
              <ConsoleLine key={i} rec={rec} />
            ))}
          </ul>
        ))}
    </section>
  );
}
