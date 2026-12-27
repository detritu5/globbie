import { useEffect, useLayoutEffect } from "react";
import { appEdition, deviceState, getSettings, onConsoleLine } from "./api";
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
import { setLanguage, systemLanguage, t } from "./i18n/t";
import Settings, { TEXT_SCALE } from "./settings/Settings";
import { detail } from "./state/errors";
import { DEFAULT_PREFERENCES, phoneSerial, useStore } from "./state/store";
// Letras de los temas y de «Lectura fácil» (solo latín: español e inglés).
import "@fontsource/rubik/latin-400.css";
import "@fontsource/rubik/latin-500.css";
import "@fontsource/rubik/latin-600.css";
import "@fontsource/bricolage-grotesque/latin-700.css";
import "@fontsource/bricolage-grotesque/latin-800.css";
import "@fontsource/bangers/latin-400.css";
import "@fontsource/space-mono/latin-400.css";
import "@fontsource/fredoka/latin-500.css";
import "@fontsource/fredoka/latin-600.css";
import "@fontsource/nunito-sans/latin-400.css";
import "@fontsource/nunito-sans/latin-600.css";
import "@fontsource/nunito-sans/latin-700.css";
import "@fontsource/jersey-10/latin-400.css";
import "@fontsource/atkinson-hyperlegible-next/latin-400.css";
import "@fontsource/atkinson-hyperlegible-next/latin-700.css";
import "@fontsource/jetbrains-mono/latin-400.css";
import "./theme.css";

export default function App() {
  const level = useStore((s) => s.level);
  const step = useStore((s) => s.step);
  const device = useStore((s) => s.device);
  const writing = useStore((s) => s.writing);
  const lines = useStore((s) => s.console);
  const error = useStore((s) => s.error);
  const historyOpen = useStore((s) => s.historyOpen);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const preferences = useStore((s) => s.preferences);
  const setError = useStore((s) => s.setError);
  const completePreparePc = useStore((s) => s.completePreparePc);
  const completeConnect = useStore((s) => s.completeConnect);
  const testers = useStore((s) => s.edition) === "testers";

  // El idioma se fija antes de pintar los hijos: así toda la interfaz cambia a la vez.
  setLanguage(preferences.language ?? systemLanguage());

  useLayoutEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = preferences.theme;
    root.dataset.font = preferences.font;
    root.style.setProperty("--text-scale", String(TEXT_SCALE[preferences.text_size]));
  }, [preferences]);

  useEffect(() => {
    const fail = useStore.getState().setError;
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    // La edición la decide el PC (cómo se compiló): la de testers solo enseña los pasos 1 a 3.
    Promise.resolve(appEdition())
      .then((e) => {
        if (!cancelled && e) useStore.getState().setEdition(e);
      })
      .catch(() => {
        // Sin respuesta se queda la principal; el PC igualmente rechaza escribir en la de testers.
      });
    getSettings()
      .then((s) => {
        if (cancelled) return;
        const st = useStore.getState();
        st.setLevel(s.level);
        st.setPreferences({
          theme: s.theme ?? DEFAULT_PREFERENCES.theme,
          language: s.language ?? null,
          font: s.font ?? DEFAULT_PREFERENCES.font,
          text_size: s.text_size ?? DEFAULT_PREFERENCES.text_size,
        });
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

  // Si el usuario cambia de móvil conectado con la app abierta (fuera de escrituras), vuelve
  // a «Conectar el móvil» para no mezclar copias ni historial de dos dispositivos distintos.
  const activeSerial = device?.serial;
  useEffect(() => {
    if (!activeSerial || writing || step === "prepare_pc" || step === "connect") return;
    let cancelled = false;
    let checking = false;
    const poll = async () => {
      if (cancelled || checking || useStore.getState().writing) return;
      checking = true;
      try {
        const conn = await deviceState();
        if (cancelled || useStore.getState().writing) return;
        const current = useStore.getState().device;
        const sameHardware =
          conn?.kind === "ready" &&
          !!conn.hardware_serial &&
          !!current &&
          "hardwareSerial" in current &&
          current.hardwareSerial === conn.hardware_serial;
        if (conn?.kind === "ready" && phoneSerial(conn) !== activeSerial && !sameHardware) {
          useStore.getState().backToConnect();
          useStore.getState().setError(t("device.swapped", { model: conn.model ?? conn.serial }));
        } else if (
          conn &&
          conn.kind !== "ready" &&
          current &&
          "transport" in current &&
          current.transport === "tcp"
        ) {
          useStore.getState().backToConnect();
          useStore.getState().setResumeWireless(true);
          useStore.getState().setError(t("wireless.lost"));
        }
      } catch {
        // Error pasajero de ADB: el paso actual ya lo manejará si hace falta.
      } finally {
        checking = false;
      }
    };
    const timer = window.setInterval(() => void poll(), 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [activeSerial, writing, step]);

  return (
    <div className="app">
      <Sidebar />
      <div className="main">
        {testers && (
          <p role="note" className="testers-banner">
            {t("testers.banner")}
          </p>
        )}
        {error && (
          <div role="alert" className="error-banner">
            <span>{error}</span>
            <button type="button" onClick={() => setError(undefined)}>
              {t("error.dismiss")}
            </button>
          </div>
        )}
        <main className="stage">
          <h2>{settingsOpen ? t("settings.link") : historyOpen ? t("history.link") : t(`step.${step}`)}</h2>
          {settingsOpen ? (
            <Settings />
          ) : historyOpen ? (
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
