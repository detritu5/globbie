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

export default function Console({ level, lines }: { level: Level; lines: CommandRecord[] }) {
  const [expanded, setExpanded] = useState(false);
  const setError = useStore((s) => s.setError);
  if (level === "novato") return null;

  const open = level === "avanzado" || expanded;
  const header = t(lines.length === 1 ? "console.header_one" : "console.header_other", {
    n: lines.length,
  });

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
        <button type="button" onClick={() => void exportLogs()}>
          {t("console.export")}
        </button>
      </header>
      {open &&
        (lines.length === 0 ? (
          <p className="muted">{t("console.empty")}</p>
        ) : (
          <ul>
            {lines.map((rec, i) => (
              <ConsoleLine key={i} rec={rec} />
            ))}
          </ul>
        ))}
    </section>
  );
}
