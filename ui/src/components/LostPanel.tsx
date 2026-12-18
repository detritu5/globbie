import { t } from "../i18n/t";
import { useStore } from "../state/store";
import ExportLogsButton from "./ExportLogsButton";

/** Se perdió el móvil (o no es el de la copia): hay que volver a «Conectar el móvil». */
export default function LostPanel({ message }: { message: string }) {
  return (
    <div role="alert" className="debloat-lost">
      <p>{message}</p>
      <button type="button" className="primary" onClick={() => useStore.getState().backToConnect()}>
        {t("debloat.reconnect")}
      </button>
      <ExportLogsButton />
    </div>
  );
}
