import { useState } from "react";
import { forceStep, type StepId } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

/**
 * «Continuar igualmente»: sigue al paso siguiente con la puerta cerrada, tras avisar. Queda
 * anotado como forzado; no toca el móvil. Con una alerta roja sin resolver el PC lo rechaza.
 */
export default function ForceContinue({
  step,
  onDone,
  disabled = false,
}: {
  step: StepId;
  onDone: () => void;
  disabled?: boolean;
}) {
  const [ask, setAsk] = useState(false);
  const [busy, setBusy] = useState(false);

  const go = async () => {
    setBusy(true);
    try {
      await forceStep(step);
      onDone();
    } catch (e) {
      setAsk(false);
      useStore.getState().setError(detail(e));
    } finally {
      setBusy(false);
    }
  };

  if (!ask) {
    return (
      <button type="button" disabled={disabled || busy} onClick={() => setAsk(true)}>
        {t("install.force")}
      </button>
    );
  }
  return (
    <div role="alertdialog" aria-label={t("install.force")} className="debloat-warn">
      <p>{t("force.warn")}</p>
      <button type="button" className="primary" disabled={disabled || busy} onClick={() => void go()}>
        {t("install.force_yes")}
      </button>{" "}
      <button type="button" onClick={() => setAsk(false)}>
        {t("install.force_cancel")}
      </button>
    </div>
  );
}
