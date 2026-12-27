import { FormEvent, useEffect, useRef, useState } from "react";
import {
  deviceState,
  getGuide,
  wirelessConnect,
  wirelessPair,
  wirelessReconnect,
  type ConnectionState,
  type WirelessError,
} from "../api";
import SlideViewer from "../guides/SlideViewer";
import type { GuideDto } from "../guides/types";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { phoneSerial, useStore } from "../state/store";

/**
 * Aún no se sabe qué móvil es: se enseña la guía común, que explica dónde está cada opción en
 * cada marca. La marca, el modelo y el perfil de limpieza se detectan solos al conectar.
 */
const COMMON_PROFILE = "_common";
const USB_GUIDE = "connect-usb";
const WIRELESS_GUIDE = "connect-wireless";
const POLL_MS = 1500;

/** IPv4:puerto, como pide la especificación. Espacios al borde se quitan. */
export function isWirelessAddress(raw: string): boolean {
  const t = raw.trim();
  if (!t || /[\s;]/.test(t) || /[A-Za-z]/.test(t)) return false;
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):(\d{1,5})$/.exec(t);
  if (!m) return false;
  const octets = m.slice(1, 5).map(Number);
  const port = Number(m[5]);
  return octets.every((n) => n >= 0 && n <= 255) && port >= 1 && port <= 65535;
}

function statusText(s: ConnectionState, wireless: boolean): string {
  switch (s.kind) {
    case "no_device":
      return t("connect.no_device");
    case "unauthorized":
      return t("connect.unauthorized");
    case "offline":
      return wireless ? t("wireless.lost") : t("connect.offline");
    case "no_permissions":
      return t("connect.no_permissions");
    case "multiple":
      return t("connect.multiple", { n: s.serials.length });
    case "ready":
      if (s.also_wireless) return t("connect.ready", { model: s.model ?? s.serial });
      if (wireless || s.transport === "tcp") return t("wireless.ready", { model: s.model ?? s.serial });
      return t("connect.ready", { model: s.model ?? s.serial });
  }
}

function wirelessMessage(e: unknown): string {
  if (e && typeof e === "object" && "kind" in e) {
    const kind = (e as WirelessError).kind;
    if (kind === "invalid_address") return t("wireless.address_invalid");
    if (kind === "bad_code" || kind === "invalid_code") return t("wireless.bad_code");
    if (kind === "timeout") return t("wireless.timeout");
    if (kind === "paired_not_connected") return t("wireless.paired_not_connected");
    if (kind === "unknown_phone") return t("wireless.unknown_phone");
    return t("wireless.unreachable");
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
    serial: phoneSerial(s),
    model: s.model ?? s.serial,
    hardwareSerial: s.hardware_serial ?? null,
    transport: s.transport,
  });
}

export default function ConnectPhone({ onDone }: { onDone: () => void }) {
  const level = useStore((s) => s.level);
  const resumeWireless = useStore((s) => s.resumeWireless);
  const [wireless, setWireless] = useState(resumeWireless);
  const [guide, setGuide] = useState<GuideDto | undefined>();
  const [guideError, setGuideError] = useState<string | undefined>();
  const [guideFinished, setGuideFinished] = useState(false);
  const [state, setState] = useState<ConnectionState | undefined>();
  const [pollError, setPollError] = useState<string | undefined>();
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [connectAddress, setConnectAddress] = useState("");
  const [needConnectAddress, setNeedConnectAddress] = useState(false);
  const [formError, setFormError] = useState<string | undefined>();
  const [busy, setBusy] = useState<"pair" | "connect" | "reconnect" | null>(null);
  const [lostWireless, setLostWireless] = useState(resumeWireless);
  const [paired, setPaired] = useState(resumeWireless);
  const [usbAlready, setUsbAlready] = useState(false);
  const wasReady = useRef(false);
  const addressRef = useRef<HTMLInputElement>(null);
  const connectRef = useRef<HTMLInputElement>(null);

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
    if (wireless) addressRef.current?.focus();
  }, [wireless]);

  useEffect(() => {
    if (needConnectAddress) connectRef.current?.focus();
  }, [needConnectAddress]);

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

  const ready = state?.kind === "ready" && !lostWireless;
  const tone = ready ? "ok" : state && state.kind !== "no_device" ? "warn" : "";
  const canPair = isWirelessAddress(address) && /^\d{6}$/.test(code);
  const canConnect = isWirelessAddress(connectAddress);

  const enterWireless = () => {
    setWireless(true);
    setUsbAlready(state?.kind === "ready" && state.transport === "usb");
    setFormError(undefined);
  };

  const finishAttempt = () => {
    setCode("");
    setBusy(null);
  };

  const submitPair = async (ev: FormEvent) => {
    ev.preventDefault();
    setFormError(undefined);
    if (!isWirelessAddress(address)) {
      setFormError(t("wireless.address_invalid"));
      return;
    }
    if (!/^\d{6}$/.test(code)) {
      setFormError(t("wireless.bad_code"));
      return;
    }
    setBusy("pair");
    try {
      const s = await wirelessPair(address.trim(), code);
      setState(s);
      setPaired(true);
      if (s.kind === "ready") {
        wasReady.current = true;
        setLostWireless(false);
        rememberDevice(s);
      }
    } catch (e) {
      const kind = e && typeof e === "object" && "kind" in e ? (e as WirelessError).kind : undefined;
      if (kind === "paired_not_connected") {
        setPaired(true);
        setNeedConnectAddress(true);
      }
      setFormError(wirelessMessage(e));
    } finally {
      finishAttempt();
    }
  };

  const submitConnect = async (ev: FormEvent) => {
    ev.preventDefault();
    setFormError(undefined);
    if (!isWirelessAddress(connectAddress)) {
      setFormError(t("wireless.address_invalid"));
      return;
    }
    setBusy("connect");
    try {
      const s = await wirelessConnect(connectAddress.trim());
      setState(s);
      if (s.kind === "ready") {
        wasReady.current = true;
        setLostWireless(false);
        rememberDevice(s);
      }
    } catch (e) {
      setFormError(wirelessMessage(e));
    } finally {
      setBusy(null);
    }
  };

  const submitReconnect = async () => {
    setFormError(undefined);
    setBusy("reconnect");
    try {
      const s = await wirelessReconnect(connectAddress.trim() || address.trim() || null);
      setState(s);
      if (s.kind === "ready") {
        wasReady.current = true;
        setLostWireless(false);
        rememberDevice(s);
      }
    } catch (e) {
      const kind = e && typeof e === "object" && "kind" in e ? (e as WirelessError).kind : undefined;
      if (kind === "paired_not_connected") setNeedConnectAddress(true);
      setFormError(wirelessMessage(e));
    } finally {
      setBusy(null);
    }
  };

  const liveStatus = busy === "pair"
    ? t("wireless.pairing")
    : busy === "connect" || busy === "reconnect"
      ? t("wireless.connecting")
      : lostWireless
        ? t("wireless.lost")
        : state
          ? statusText(state, wireless)
          : t("connect.waiting");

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
          {liveStatus}
        </p>
        {ready && state?.kind === "ready" && state.also_wireless && (
          <p className="muted">{t("wireless.both")}</p>
        )}
        {ready && <p className="muted">{t("connect.auto_profile")}</p>}
        {pollError && <p className="muted">{t("connect.poll_failed", { detail: pollError })}</p>}
        {!ready && !wireless && (
          <p className="muted">{guideFinished ? t("connect.guide_finished") : t("connect.auto_detect")}</p>
        )}
        {wireless && usbAlready && (
          <p role="alert" className="blocked-msg">{t("wireless.usb_already")}</p>
        )}
        {wireless && (
          <form className="wireless-form" onSubmit={(e) => void submitPair(e)} noValidate>
            <label htmlFor="wireless-address">
              {t("wireless.address")}
              <input
                ref={addressRef}
                id="wireless-address"
                name="address"
                autoComplete="off"
                placeholder="192.168.1.20:37123"
                value={address}
                onChange={(e) => setAddress(e.target.value)}
                aria-invalid={formError === t("wireless.address_invalid")}
                aria-describedby="wireless-address-hint"
              />
            </label>
            <p id="wireless-address-hint" className="muted">
              {t("wireless.address_hint")}
            </p>
            <label htmlFor="wireless-code">
              {t("wireless.code")}
              <input
                id="wireless-code"
                className="wireless-code"
                name="code"
                autoComplete="off"
                inputMode="numeric"
                maxLength={6}
                value={code}
                onChange={(e) => setCode(e.target.value.replace(/\D/g, "").slice(0, 6))}
              />
            </label>
            {formError && !needConnectAddress && (
              <p id="wireless-error" role="alert" className="blocked-msg">
                {formError}
              </p>
            )}
            <button
              type="submit"
              className={!ready && !needConnectAddress ? "primary" : undefined}
              disabled={!canPair || busy !== null}
            >
              {t("wireless.pair")}
            </button>
          </form>
        )}
        {wireless && needConnectAddress && (
          <form className="wireless-form" onSubmit={(e) => void submitConnect(e)} noValidate>
            <label htmlFor="wireless-connect-address">
              {t("wireless.connect_address")}
              <input
                ref={connectRef}
                id="wireless-connect-address"
                name="connectAddress"
                autoComplete="off"
                placeholder="192.168.1.20:41234"
                value={connectAddress}
                onChange={(e) => setConnectAddress(e.target.value)}
                aria-describedby="wireless-connect-hint"
              />
            </label>
            <p id="wireless-connect-hint" className="muted">
              {t("wireless.connect_hint")}
            </p>
            {formError && (
              <p id="wireless-connect-error" role="alert" className="blocked-msg">
                {formError}
              </p>
            )}
            <button
              type="submit"
              className={!ready ? "primary" : undefined}
              disabled={!canConnect || busy !== null}
            >
              {t("wireless.connect")}
            </button>
          </form>
        )}
        {wireless && (lostWireless || paired) && !ready && (
          <button type="button" disabled={busy !== null} onClick={() => void submitReconnect()}>
            {t("wireless.reconnect")}
          </button>
        )}
        <button
          type="button"
          className={ready || !wireless ? "primary" : undefined}
          disabled={!ready}
          onClick={() => {
            useStore.getState().setResumeWireless(false);
            onDone();
          }}
        >
          {t("connect.continue")}
        </button>
        {wireless ? (
          <button
            type="button"
            className="wireless-back"
            onClick={() => {
              useStore.getState().setResumeWireless(false);
              setWireless(false);
            }}
          >
            {t("wireless.back_usb")}
          </button>
        ) : (
          <button type="button" className="wireless" onClick={enterWireless}>
            {t("connect.wireless")}
          </button>
        )}
      </section>
    </div>
  );
}
