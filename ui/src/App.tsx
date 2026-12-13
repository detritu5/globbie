import { useEffect } from "react";
import { getSettings, onConsoleLine } from "./api";
import Console from "./components/Console";
import Sidebar from "./components/Sidebar";
import { t } from "./i18n/t";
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

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    getSettings()
      .then((s) => {
        if (!cancelled) useStore.getState().setLevel(s.level);
      })
      .catch(() => {});
    onConsoleLine((rec) => useStore.getState().pushConsole(rec))
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return (
    <div className="app">
      <Sidebar />
      <div className="main">
        <main className="stage">
          <h2>{t(`step.${step}`)}</h2>
          <p className="muted">{t("step.placeholder", { step: t(`step.${step}`) })}</p>
        </main>
        <Console level={level} lines={lines} />
      </div>
    </div>
  );
}
