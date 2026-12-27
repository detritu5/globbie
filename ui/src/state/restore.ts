// Restaurar desde la limpieza (paso 6) o desde «Restaurar e historial»: la misma orden, la misma
// forma de resolver la parada guardada y los mismos avisos.
import {
  BUSY_ERROR,
  DEVICE_LOST_PREFIX,
  history,
  NOTHING_TO_RESTORE_ERROR,
  restoreChanges,
  type RestoreOutcome,
  type RestoreTarget,
  type StopReason,
} from "../api";
import { t } from "../i18n/t";
import { detail } from "./errors";
import { isAlertStop, restoreClean, useStore } from "./store";

/** Cómo terminó una restauración, para la pantalla. */
export type RestoreRun =
  | { kind: "done"; outcome: RestoreOutcome }
  /** Sin móvil o con otro: hay que volver a «Conectar el móvil». */
  | { kind: "lost"; message: string }
  | { kind: "error"; message: string };

/** Lote de la alerta roja que el PC ve sin resolver (`null`: ninguna; `undefined`: no se pudo leer). */
async function unresolvedAlert(): Promise<number | null | undefined> {
  try {
    return (await history()).alert;
  } catch {
    return undefined;
  }
}

/** Mensaje si la orden se paró por perder el móvil (`lostText`) o por otro móvil; si no, `undefined`. */
export function lostMessage(stop: StopReason | null, lostText: string): string | undefined {
  if (stop?.kind === "device_lost") return lostText;
  if (stop?.kind === "wrong_device") return t("debloat.wrong_device");
  return undefined;
}

/**
 * Restaura `target` con `writing` puesto mientras dura. Solo una restauración limpia resuelve la
 * parada guardada; una alerta nueva la sustituye, con el lote de la anterior o `fallbackBatch`.
 * Perder el móvil la deja como estaba. `texts.lostStopped`: se perdió a mitad;
 * `texts.lost`: no se pudo ni empezar. `uninstallInstalled`: «todo» también desinstala las apps
 * que instaló Globbie.
 */
export async function runRestore(
  target: RestoreTarget,
  texts: { lostStopped: string; lost: string },
  fallbackBatch?: number,
  uninstallInstalled = false,
): Promise<RestoreRun> {
  useStore.getState().setWriting(true);
  try {
    const outcome = uninstallInstalled ? await restoreChanges(target, true) : await restoreChanges(target);
    const st = useStore.getState();
    if (restoreClean(outcome)) {
      // El PC decide si la alerta quedó resuelta: restaurar el último lote no basta si quedan
      // lotes de antes de la alerta. Sin poder leerlo, la parada se queda.
      const alert = await unresolvedAlert();
      if (alert === null) {
        st.setLastStop(null);
        // Todo volvió como en la copia (teclado e instalador incluidos): se empieza por el paso 4.
        if (target.kind === "all") st.startOver();
      } else if (alert !== undefined) {
        const kept = useStore.getState().lastStop;
        if (kept) useStore.getState().setLastStop({ ...kept, lastBatch: alert });
        else useStore.getState().raiseStop({ kind: "red_alert", detail: { problems: [] } }, alert);
      }
    } else if (isAlertStop(outcome.stopped)) st.raiseStop(outcome.stopped, st.lastStop?.lastBatch ?? fallbackBatch);
    const lost = lostMessage(outcome.stopped, texts.lostStopped);
    return lost ? { kind: "lost", message: lost } : { kind: "done", outcome };
  } catch (e) {
    const msg = detail(e);
    if (msg.startsWith(DEVICE_LOST_PREFIX)) return { kind: "lost", message: texts.lost };
    return {
      kind: "error",
      message:
        msg === NOTHING_TO_RESTORE_ERROR
          ? t("debloat.nothing_to_restore")
          : msg === BUSY_ERROR
            ? t("debloat.busy")
            : t("debloat.restore_error", { detail: msg }),
    };
  } finally {
    useStore.getState().setWriting(false);
  }
}
