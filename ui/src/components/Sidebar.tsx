import type { Soc } from "../api";
import { t } from "../i18n/t";
import { STEP_ORDER, useStore, type DeviceInfo } from "../state/store";
import LevelPicker from "./LevelPicker";
import logoUrl from "../assets/globbie-logo.png";

function socLabel(soc: Soc): string {
  return typeof soc === "string" ? t(`soc.${soc}`) : soc.other;
}

function PhoneCard({ device }: { device?: DeviceInfo }) {
  if (!device) {
    return (
      <div className="phone-card empty">
        <span className="muted">{t("phone.none")}</span>
      </div>
    );
  }
  if (!("profile_match" in device)) {
    return (
      <div className="phone-card">
        <strong>{device.model}</strong>
      </div>
    );
  }
  const m = device.profile_match;
  const [badge, tone] =
    m.kind === "supported"
      ? m.tested
        ? [t("phone.supported_tested"), "ok"]
        : [t("phone.supported_testing"), "warn"]
      : [t("phone.unsupported"), "bad"];
  return (
    <div className="phone-card">
      <strong>{device.market_name ?? device.model}</strong>
      <dl>
        {device.rom_version && (
          <>
            <dt>{t("phone.rom")}</dt>
            <dd>{device.rom_version}</dd>
          </>
        )}
        <dt>{t("phone.android")}</dt>
        <dd>{device.android_release}</dd>
        <dt>{t("phone.soc")}</dt>
        <dd>{socLabel(device.soc)}</dd>
      </dl>
      <span className={`badge ${tone}`}>{badge}</span>
    </div>
  );
}

export default function Sidebar() {
  const device = useStore((s) => s.device);
  const step = useStore((s) => s.step);
  const stepStatus = useStore((s) => s.stepStatus);
  const historyOpen = useStore((s) => s.historyOpen);
  // Mientras se aplican o se restauran cambios no se cambia de pantalla: se perdería el resultado.
  const writing = useStore((s) => s.writing);
  // El historial se puede abrir en cuanto hay copia de seguridad de este móvil.
  const hasBackup = stepStatus.backup === "done";

  return (
    <aside className="sidebar">
      <h1 className="logo">
        <img src={logoUrl} alt="" width={40} height={40} />
        {t("app.name")}
      </h1>
      <PhoneCard device={device} />
      <nav aria-label={t("steps.title")}>
        <ol className="steps">
          {STEP_ORDER.map((id, i) => {
            const status = stepStatus[id];
            const here = id === step && !historyOpen;
            // Tras la copia, «Instalar apps» se puede abrir siempre; y desde él (o el historial)
            // se vuelve al paso en el que ibas.
            const jump =
              hasBackup && !writing && !here
                ? id === "install_apps" && status !== "locked"
                  ? () => useStore.getState().openInstallApps()
                  : status === "active" && i > STEP_ORDER.indexOf("backup")
                    ? () => useStore.getState().resumeFlow()
                    : undefined
                : undefined;
            return (
              <li key={id} data-status={status} aria-current={here ? "step" : undefined}>
                <span className="num">{i + 1}</span>
                {jump ? (
                  <button type="button" className="label step-link" onClick={jump}>
                    {t(`step.${id}`)}
                  </button>
                ) : (
                  <span className="label">{t(`step.${id}`)}</span>
                )}
                {status === "locked" && <span className="soon">{t("step.locked")}</span>}
                {status === "skipped" && <span className="skip">{t("step.not_needed")}</span>}
              </li>
            );
          })}
        </ol>
      </nav>
      <LevelPicker />
      <button
        type="button"
        className="history-link"
        disabled={!hasBackup || writing}
        title={hasBackup && writing ? t("history.link_busy") : undefined}
        aria-current={historyOpen ? "page" : undefined}
        onClick={() => useStore.getState().setHistoryOpen(true)}
      >
        {t("history.link")}
      </button>
    </aside>
  );
}
