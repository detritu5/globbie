import { useEffect, useState } from "react";
import pkg from "../../package.json";
import { batteryStatus, type BatteryStatus, type Soc } from "../api";
import { t } from "../i18n/t";
import { STEP_ORDER, useStore, visibleSteps, type DeviceInfo } from "../state/store";
import PhoneInfo from "./PhoneInfo";
import logoUrl from "../assets/globbie-logo.png";

function socLabel(soc: Soc): string {
  return typeof soc === "string" ? t(`soc.${soc}`) : soc.other;
}

function PhoneCard({ device }: { device?: DeviceInfo }) {
  const [battery, setBattery] = useState<BatteryStatus | null>(null);
  const serial = device?.serial;
  useEffect(() => {
    setBattery(null);
    if (!serial) return;
    let cancelled = false;
    Promise.resolve(batteryStatus())
      .then((b) => {
        if (!cancelled) setBattery(b ?? null);
      })
      .catch(() => {
        // Sin dato de batería se sigue igual.
      });
    return () => {
      cancelled = true;
    };
  }, [serial]);

  if (!device) {
    return (
      <div className="phone-card empty">
        <span className="muted">{t("phone.none")}</span>
      </div>
    );
  }
  const lowBattery = battery !== null && battery.level < 30 && !battery.charging;
  if (!("profile_match" in device)) {
    return (
      <div className="phone-card">
        <strong>{device.model}</strong>
        {battery && (
          <dl>
            <dt>{t("phone.battery")}</dt>
            <dd>
              {t(battery.charging ? "phone.battery_charging" : "phone.battery_value", {
                level: battery.level,
              })}
            </dd>
          </dl>
        )}
        {lowBattery && (
          <p role="status" className="battery-warn">
            {t("phone.battery_low", { level: battery.level })}
          </p>
        )}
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
        {battery && (
          <>
            <dt>{t("phone.battery")}</dt>
            <dd>
              {t(battery.charging ? "phone.battery_charging" : "phone.battery_value", {
                level: battery.level,
              })}
            </dd>
          </>
        )}
      </dl>
      {lowBattery && (
        <p role="status" className="battery-warn">
          {t("phone.battery_low", { level: battery.level })}
        </p>
      )}
      <span className={`badge ${tone}`}>{badge}</span>
      <InfoButton />
    </div>
  );
}

/** Abre la ficha completa del móvil (apartados desplegables) encima de la pantalla actual. */
function InfoButton() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open]);
  return (
    <>
      <button type="button" className="info-open" onClick={() => setOpen(true)}>
        {t("info.open")}
      </button>
      {open && (
        <div className="info-overlay" onClick={() => setOpen(false)}>
          <div
            role="dialog"
            aria-modal="true"
            aria-label={t("info.title")}
            className="info-dialog"
            onClick={(e) => e.stopPropagation()}
          >
            <button type="button" className="close" onClick={() => setOpen(false)}>
              {t("info.close")}
            </button>
            <PhoneInfo />
          </div>
        </div>
      )}
    </>
  );
}

export default function Sidebar() {
  const edition = useStore((s) => s.edition);
  const testers = edition === "testers";
  const device = useStore((s) => s.device);
  const step = useStore((s) => s.step);
  const stepStatus = useStore((s) => s.stepStatus);
  const historyOpen = useStore((s) => s.historyOpen);
  const settingsOpen = useStore((s) => s.settingsOpen);
  // Mientras se aplican o se restauran cambios no se cambia de pantalla: se perdería el resultado.
  const writing = useStore((s) => s.writing);
  // El historial se puede abrir en cuanto hay copia de seguridad de este móvil.
  const hasBackup = stepStatus.backup === "done";

  return (
    <aside className="sidebar">
      <h1 className="logo">
        <img src={logoUrl} alt="" width={40} height={40} />
        {t(testers ? "app.name_testers" : "app.name")}
      </h1>
      <PhoneCard device={device} />
      <nav aria-label={t("steps.title")}>
        <ol className="steps">
          {/* La versión para testers solo enseña los pasos 1 a 3. */}
          {visibleSteps(edition).map((id, i) => {
            const status = stepStatus[id];
            const here = id === step && !historyOpen && !settingsOpen;
            // Tras la copia se puede abrir a mano cualquier paso del 4 en adelante, sin seguir el
            // orden. Cada paso comprueba lo suyo antes de tocar el móvil.
            const jump =
              hasBackup && !writing && !here && i > STEP_ORDER.indexOf("backup") && status !== "locked"
                ? () => useStore.getState().openStep(id)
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
      <div className="sidebar-foot">
        {/* La versión para testers no cambia nada: no hay historial que restaurar. */}
        {!testers && (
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
        )}
        {/* Mientras se aplican cambios no se sale del paso: se perdería el resultado. */}
        <button
          type="button"
          className="settings-link"
          disabled={writing}
          title={writing ? t("settings.busy") : undefined}
          aria-current={settingsOpen ? "page" : undefined}
          onClick={() => useStore.getState().setSettingsOpen(true)}
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"
            strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
          </svg>
          {t("settings.link")}
        </button>
        <span className="app-version">{t("app.version", { version: `v${pkg.version}` })}</span>
      </div>
    </aside>
  );
}
