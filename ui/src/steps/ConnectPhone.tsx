import { useEffect, useState } from "react";
import { deviceState, getGuide, type ConnectionState } from "../api";
import SlideViewer from "../guides/SlideViewer";
import type { GuideDto } from "../guides/types";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

/** Aún no se sabe qué móvil es: el usuario elige la marca y se carga la guía de ese perfil. */
const BRANDS = [
  { profile: "vivo-originos7", label: "Vivo" },
  { profile: "samsung-oneui", label: "Samsung" },
] as const;
const GUIDE_ID = "connect-usb";
const POLL_MS = 1500;

function statusText(s: ConnectionState): string {
  switch (s.kind) {
    case "no_device":
      return t("connect.no_device");
    case "unauthorized":
      return t("connect.unauthorized");
    case "offline":
      return t("connect.offline");
    case "no_permissions":
      return t("connect.no_permissions");
    case "multiple":
      return t("connect.multiple", { n: s.serials.length });
    case "ready":
      return t("connect.ready", { model: s.model ?? s.serial });
  }
}

export default function ConnectPhone({ onDone }: { onDone: () => void }) {
  const level = useStore((s) => s.level);
  const [profile, setProfile] = useState<string>(BRANDS[0].profile);
  const [guide, setGuide] = useState<GuideDto | undefined>();
  const [guideError, setGuideError] = useState<string | undefined>();
  const [guideFinished, setGuideFinished] = useState(false);
  const [state, setState] = useState<ConnectionState | undefined>();
  const [pollError, setPollError] = useState<string | undefined>();

  useEffect(() => {
    let cancelled = false;
    setGuide(undefined);
    setGuideError(undefined);
    setGuideFinished(false);
    getGuide(profile, GUIDE_ID)
      .then((g) => {
        if (!cancelled) setGuide(g);
      })
      .catch((e) => {
        if (!cancelled) setGuideError(detail(e));
      });
    return () => {
      cancelled = true;
    };
  }, [profile]);

  // Pregunta cada 1,5 s, encadenando setTimeout: nunca hay dos llamadas a la vez.
  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        const s = await deviceState();
        if (stopped) return;
        setState(s);
        setPollError(undefined);
        if (s.kind === "ready") {
          useStore.getState().setDevice({ serial: s.serial, model: s.model ?? s.serial });
          return; // Móvil listo: se deja de preguntar.
        }
      } catch (e) {
        if (stopped) return;
        setPollError(detail(e));
      }
      timer = setTimeout(() => void poll(), POLL_MS);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, []);

  const ready = state?.kind === "ready";
  const tone = ready ? "ok" : state && state.kind !== "no_device" ? "warn" : "";

  return (
    <div className="connect">
      <div className="connect-guide">
        <div className="brand-picker" role="radiogroup" aria-label={t("connect.brand")}>
          {BRANDS.map((b) => (
            <button
              key={b.profile}
              type="button"
              role="radio"
              aria-checked={profile === b.profile}
              className={profile === b.profile ? "on" : ""}
              onClick={() => setProfile(b.profile)}
            >
              {b.label}
            </button>
          ))}
        </div>
        {guide ? (
          <SlideViewer key={profile} guide={guide} level={level} onFinish={() => setGuideFinished(true)} />
        ) : guideError ? (
          <p role="alert">{t("connect.guide_failed", { detail: guideError })}</p>
        ) : (
          <p className="muted">{t("connect.guide_loading")}</p>
        )}
      </div>
      <section className="connect-status" aria-label={t("connect.status")}>
        <p className={`status-line ${tone}`} aria-live="polite">
          {state ? statusText(state) : t("connect.waiting")}
        </p>
        {pollError && <p className="muted">{t("connect.poll_failed", { detail: pollError })}</p>}
        {!ready && <p className="muted">{guideFinished ? t("connect.guide_finished") : t("connect.auto_detect")}</p>}
        <button type="button" className="primary" disabled={!ready} onClick={onDone}>
          {t("connect.continue")}
        </button>
        <button type="button" className="wireless" disabled>
          {t("connect.wireless")} <span className="soon">{t("step.soon")}</span>
        </button>
      </section>
    </div>
  );
}
