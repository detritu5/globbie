import { useEffect } from "react";
import { getSettings, onConsoleLine } from "./api";
import Console from "./components/Console";
import Sidebar from "./components/Sidebar";
import Backup from "./steps/Backup";
import ConnectPhone from "./steps/ConnectPhone";
import Debloat from "./steps/Debloat";
import InstallApps from "./steps/InstallApps";
import InstallerBypass from "./steps/InstallerBypass";
import Notifications from "./steps/Notifications";
import PhoneSettings from "./steps/PhoneSettings";
import PreparePc from "./steps/PreparePc";
import Report from "./steps/Report";
import History from "./history/History";
import { t } from "./i18n/t";
import { detail } from "./state/errors";
import { useStore } from "./state/store";
import "@fontsource/inter/400.css";
import "@fontsource/inter/600.css";
import "@fontsource/space-grotesk/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "./theme.css";

export default function App() {
  const level = useStore((s) => s.level);
  const step = useStore((s) => s.step);
  const lines = useStore((s) => s.console);
  const error = useStore((s) => s.error);
  const historyOpen = useStore((s) => s.historyOpen);
  const setError = useStore((s) => s.setError);
  const completePreparePc = useStore((s) => s.completePreparePc);
  const completeConnect = useStore((s) => s.completeConnect);

  useEffect(() => {
    const fail = useStore.getState().setError;
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    getSettings()
      .then((s) => {
        if (!cancelled) useStore.getState().setLevel(s.level);
      })
      .catch((e) => fail(t("error.settings", { detail: detail(e) })));
    onConsoleLine((rec) => useStore.getState().pushConsole(rec))
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch((e) => fail(t("error.console", { detail: detail(e) })));
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return (
    <div className="app">
      <Sidebar />
      <div className="main">
        {error && (
          <div role="alert" className="error-banner">
            <span>{error}</span>
            <button type="button" onClick={() => setError(undefined)}>
              {t("error.dismiss")}
            </button>
          </div>
        )}
        <main className="stage">
          <h2>{historyOpen ? t("history.link") : t(`step.${step}`)}</h2>
          {historyOpen ? (
            <History />
          ) : step === "prepare_pc" ? (
            <PreparePc onDone={completePreparePc} />
          ) : step === "connect" ? (
            <ConnectPhone onDone={completeConnect} />
          ) : step === "backup" ? (
            <Backup />
          ) : step === "install_apps" ? (
            <InstallApps />
          ) : step === "installer_bypass" ? (
            <InstallerBypass />
          ) : step === "debloat" ? (
            <Debloat />
          ) : step === "notifications" ? (
            <Notifications />
          ) : step === "phone_settings" ? (
            <PhoneSettings />
          ) : step === "report" ? (
            <Report />
          ) : (
            <p className="muted">{t("step.placeholder", { step: t(`step.${step}`) })}</p>
          )}
        </main>
        <Console level={level} lines={lines} />
      </div>
    </div>
  );
}
