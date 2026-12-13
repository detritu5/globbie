import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { exportSession, type CommandRecord, type Level } from "../api";
import { t } from "../i18n/t";

function hms(ts: string): string {
  return /T(\d{2}:\d{2}:\d{2})/.exec(ts)?.[1] ?? ts;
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
  if (level === "novato") return null;

  const open = level === "avanzado" || expanded;
  const header = t(lines.length === 1 ? "console.header_one" : "console.header_other", {
    n: lines.length,
  });

  const exportLogs = async () => {
    const dest = await save({ defaultPath: t("console.export_default_name") });
    if (!dest) return;
    await exportSession(dest);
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
