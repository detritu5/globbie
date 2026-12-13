import { useState } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { exportSession } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

const pad = (n: number) => String(n).padStart(2, "0");

/** `globbie-<nombre>-<YYYYMMDD-HHMM>.zip` con la hora local y el nombre solo con [A-Za-z0-9-]. */
export function exportFileName(name: string, now = new Date()): string {
  const safe = name.replace(/[^A-Za-z0-9-]/g, "-");
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}`;
  return `globbie-${safe}-${stamp}.zip`;
}

/** Pide dónde guardar el zip y exporta la sesión. Devuelve la ruta elegida, o `null` si se cancela. */
export async function exportSessionTo(defaultPath: string): Promise<string | null> {
  const dest = await save({
    defaultPath,
    filters: [{ name: t("backup.export_filter"), extensions: ["zip"] }],
  });
  if (!dest) return null;
  await exportSession(dest);
  return dest;
}

/**
 * Exportar los registros (la sesión entera, con `report.json` si ya hay informe). Por defecto,
 * para pedir ayuda cuando algo falla. Lo ven todos los niveles.
 */
export default function ExportLogsButton({
  label = t("export_logs.button"),
  hint = t("export_logs.hint"),
}: { label?: string; hint?: string } = {}) {
  const [exportedTo, setExportedTo] = useState<string | undefined>();

  const run = async () => {
    try {
      const dest = await exportSessionTo(exportFileName(t("export_logs.file_label")));
      if (dest) setExportedTo(dest);
    } catch (e) {
      useStore.getState().setError(t("error.export", { detail: detail(e) }));
    }
  };

  return (
    <div className="export-logs">
      <p className="muted">{hint}</p>
      <button type="button" onClick={() => void run()}>
        {label}
      </button>
      {exportedTo && <p role="status">{t("export_logs.done", { path: exportedTo })}</p>}
    </div>
  );
}
