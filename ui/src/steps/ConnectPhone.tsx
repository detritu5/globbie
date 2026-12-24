import { FormEvent, useEffect, useRef, useState } from "react";
import {
  deviceState,
  getGuide,
  wirelessPair,
  wirelessReconnect,
  type ConnectionState,
  type WirelessError,
} from "../api";
import SlideViewer from "../guides/SlideViewer";
import type { GuideDto } from "../guides/types";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

/**
 * Aún no se sabe qué móvil es: se enseña la guía común, que explica dónde está cada opción en
 * cada marca. La marca, el modelo y el perfil de limpieza se detectan solos al conectar.
 */
const COMMON_PROFILE = "_common";
const USB_GUIDE = "connect-usb";
const WIRELESS_GUIDE = "connect-wireless";
const POLL_MS = 1500;

function statusText(s: ConnectionState, wireless: boolean): string {
  switch (s.kind) {
    case "no_device":
      return wireless ? t("connect.wireless_same_wifi") : t("connect.no_device");
    case "unauthorized":
      return t("connect.unauthorized");
    case "offline":
      return wireless ? t("connect.wireless_lost") : t("connect.offline");
    case "no_permissions":
      return t("connect.no_permissions");
    case "multiple":
      return t("connect.multiple", { n: s.serials.length });
    case "ready":
      return t("connect.ready", { model: s.model ?? s.serial });
  }
}

function wirelessMessage(e: unknown): string {
  if (e && typeof e === "object" && "kind" in e) {
    const err = e as WirelessError;
    const key = `wireless.err.${err.kind}`;
    const text = t(key, { detail: err.detail ?? "" });
    if (text !== key) return text;
  }
  if (typeof e === "string") {
    try {
      return wirelessMessage(JSON.parse(e));
    } catch {
      return e;
    }
  }
  return detail(e);
}

function rememberDevice(s: Extract<ConnectionState, { kind: "ready" }>) {
  useStore.getState().setDevice({
    serial: s.serial,
    model: s.model ?? s.serial,
    hardwareSerial: s.hardware_serial ?? null,
    transport: s.transport,
  });
}

export default function ConnectPhone({ onDone }: { onDone: () => void }) {
  const level = useStore((s) => s.level);
  const [wireless, setWireless] = useState(false);
  const [guide, setGuide] = useState<GuideDto | undefined>();
  const [guideError, setGuideError] = useState<string | undefined>();
  const [guideFinished, setGuideFinished] = useState(false);
  const [state, setState] = useState<ConnectionState | undefined>();
  const [pollError, setPollError] = useState<string | undefined>();
  const [host, setHost] = useState("");
  const [pairPort, setPairPort] = useState("");
  const [code, setCode] = useState("");
  const [connectPort, setConnectPort] = useState("");
  const [formError, setFormError] = useState<string | undefined>();
  const [busy, setBusy] = useState(false);
  const [lostWireless, setLostWireless] = useState(false);
  const wasReady = useRef(false);
  const hostRef = useRef<HTMLInputElement>(null);

  const guideId = wireless ? WIRELESS_GUIDE : USB_GUIDE;

  useEffect(() => {
    let cancelled = false;
    setGuide(undefined);
    setGuideError(undefined);
    setGuideFinished(false);
    getGuide(COMMON_PROFILE, guideId)
      .then((g) => {
        if (!cancelled) setGuide(g);
      })
      .catch((e) => {
        if (!cancelled) setGuideError(detail(e));
      });
    return () => {
      cancelled = true;
    };
  }, [guideId]);

  useEffect(() => {
    if (wireless) hostRef.current?.focus();
  }, [wireless]);

  // Pregunta cada 1,5 s, encadenando setTimeout: nunca hay dos llamadas a la vez.
  // Sigue preguntando aunque el móvil esté listo, para detectar si se pierde la Wi-Fi.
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
          wasReady.current = true;
          setLostWireless(false);
          rememberDevice(s);
        } else if (wasReady.current && wireless) {
          wasReady.current = false;
          setLostWireless(true);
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
  }, [wireless]);

  const ready = state?.kind === "ready";
  const tone = ready ? "ok" : state && state.kind !== "no_device" ? "warn" : "";

  const submitPair = async (ev: FormEvent) => {
    ev.preventDefault();
    setFormError(undefined);
    if (!host.trim()) {
      setFormError(t("wireless.err.invalid_host"));
      return;
    }
    if (!/^\d{1,5}$/.test(pairPort.trim()) || Number(pairPort) < 1 || Number(pairPort) > 65535) {
      setFormError(t("wireless.err.invalid_pair_port"));
      return;
    }
    if (!/^\d{6}$/.test(code.trim())) {
      setFormError(t("wireless.err.invalid_code"));
      return;
    }
    if (connectPort.trim() && (!/^\d{1,5}$/.test(connectPort.trim()) || Number(connectPort) < 1 || Number(connectPort) > 65535)) {
      setFormError(t("wireless.err.invalid_connect_port"));
      return;
    }
    setBusy(true);
    try {
      const s = await wirelessPair(host, pairPort, code, connectPort.trim() ? connectPort : null);
      setState(s);
      if (s.kind === "ready") {
        wasReady.current = true;
        setLostWireless(false);
        rememberDevice(s);
      }
    } catch (e) {
      setFormError(wirelessMessage(e));
    } finally {
      setBusy(false);
    }
  };

  const submitReconnect = async () => {
    setFormError(undefined);
    setBusy(true);
    try {
      const s = await wirelessReconnect(host.trim() ? host : null, connectPort.trim() ? connectPort : null);
      setState(s);
      if (s.kind === "ready") {
        wasReady.current = true;
        setLostWireless(false);
        rememberDevice(s);
      }
    } catch (e) {
      setFormError(wirelessMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="connect">
      <div className="connect-guide">
        {guide ? (
          <SlideViewer guide={guide} level={level} onFinish={() => setGuideFinished(true)} />
        ) : guideError ? (
          <p role="alert">{t("connect.guide_failed", { detail: guideError })}</p>
        ) : (
          <p className="muted">{t("connect.guide_loading")}</p>
        )}
      </div>
      <section className="connect-status" aria-label={t("connect.status")}>
        <p className={`status-line ${tone}`} aria-live="polite">
          {lostWireless ? t("connect.wireless_lost") : state ? statusText(state, wireless) : t("connect.waiting")}
        </p>
        {ready && <p className="muted">{t("connect.auto_profile")}</p>}
        {pollError && <p className="muted">{t("connect.poll_failed", { detail: pollError })}</p>}
        {!ready && !wireless && (
          <p className="muted">{guideFinished ? t("connect.guide_finished") : t("connect.auto_detect")}</p>
        )}
        {wireless && !ready && <p className="muted">{t("connect.wireless_intro")}</p>}
        {wireless && (
          <form className="wireless-form" onSubmit={(e) => void submitPair(e)} noValidate>
            <label htmlFor="wireless-host">
              {t("connect.wireless_host")}
              <input
                ref={hostRef}
                id="wireless-host"
                name="host"
                autoComplete="off"
                inputMode="decimal"
                value={host}
                onChange={(e) => setHost(e.target.value)}
                aria-invalid={formError === t("wireless.err.invalid_host")}
                aria-describedby={formError ? "wireless-error" : undefined}
              />
            </label>
            <label htmlFor="wireless-pair-port">
              {t("connect.wireless_pair_port")}
              <input
                id="wireless-pair-port"
                name="pairPort"
                autoComplete="off"
                inputMode="numeric"
                value={pairPort}
                onChange={(e) => setPairPort(e.target.value)}
                aria-invalid={formError === t("wireless.err.invalid_pair_port")}
              />
            </label>
            <label htmlFor="wireless-code">
              {t("connect.wireless_code")}
              <input
                id="wireless-code"
                name="code"
                autoComplete="one-time-code"
                inputMode="numeric"
                maxLength={6}
                value={code}
                onChange={(e) => setCode(e.target.value)}
                aria-invalid={formError === t("wireless.err.invalid_code")}
              />
            </label>
            <label htmlFor="wireless-connect-port">
              {t("connect.wireless_connect_port")}
              <input
                id="wireless-connect-port"
                name="connectPort"
                autoComplete="off"
                inputMode="numeric"
                value={connectPort}
                onChange={(e) => setConnectPort(e.target.value)}
                aria-describedby="wireless-connect-hint"
                aria-invalid={formError === t("wireless.err.invalid_connect_port")}
              />
            </label>
            <p id="wireless-connect-hint" className="muted">
              {t("connect.wireless_connect_hint")}
            </p>
            {formError && (
              <p id="wireless-error" role="alert">
                {formError}
              </p>
            )}
            <div className="wireless-actions">
              <button type="submit" className="primary" disabled={busy}>
                {busy ? t("connect.wireless_working") : t("connect.wireless_submit")}
              </button>
              {(lostWireless || !ready) && (
                <button type="button" disabled={busy} onClick={() => void submitReconnect()}>
                  {t("connect.wireless_reconnect")}
                </button>
              )}
            </div>
          </form>
        )}
        <button type="button" className="primary" disabled={!ready} onClick={onDone}>
          {t("connect.continue")}
        </button>
        {wireless ? (
          <button type="button" className="wireless" onClick={() => setWireless(false)}>
            {t("connect.usb_mode")}
          </button>
        ) : (
          <button type="button" className="wireless" onClick={() => setWireless(true)}>
            {t("connect.wireless")}
          </button>
        )}
      </section>
    </div>
  );
}
