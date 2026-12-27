import { create } from "zustand";
import type {
  CommandRecord,
  ConnectionState,
  DeviceProgress,
  Edition,
  Level,
  Preferences,
  RestoreOutcome,
  SnapshotSummary,
  StepId,
  StepMark,
  StopReason,
} from "../api";

/** `skipped`: el paso no hace falta en este móvil (p. ej. el instalador en Samsung). */
export type StepStatus = "locked" | "todo" | "active" | "done" | "error" | "skipped";

export const STEP_ORDER: StepId[] = [
  "prepare_pc",
  "connect",
  "backup",
  "install_apps",
  "installer_bypass",
  "debloat",
  "notifications",
  "phone_settings",
  "report",
];

/** Pasos que enseña la versión para testers: preparar el PC, conectar y copiar. */
export const TESTER_STEPS: StepId[] = STEP_ORDER.slice(0, STEP_ORDER.indexOf("backup") + 1);

/** Pasos que se ven en la barra lateral según la edición. */
export function visibleSteps(edition: Edition): StepId[] {
  return edition === "testers" ? TESTER_STEPS : STEP_ORDER;
}

/** Tema, idioma y letra hasta que el PC diga lo guardado. `language: null` = el de Windows. */
export const DEFAULT_PREFERENCES: Preferences = {
  theme: "tinta",
  language: null,
  font: "theme",
  text_size: "normal",
};

/** Pasos que se pueden dar por hechos y reanudar: del 4 al 8. */
const RESUMABLE: StepId[] = ["install_apps", "installer_bypass", "debloat", "notifications", "phone_settings"];

/** Nombre con el que el PC guarda el móvil: por Wi-Fi `serial` es `IP:puerto` y cambia. */
export function phoneSerial(s: Extract<ConnectionState, { kind: "ready" }>): string {
  return s.transport === "tcp" ? (s.hardware_serial ?? s.serial) : s.serial;
}

export type DeviceInfo = (SnapshotSummary | { serial: string; model: string }) & {
  hardwareSerial?: string | null;
  transport?: "usb" | "tcp";
};

/** Paradas que dejan el móvil a medias: hasta restaurar bien no se vuelve a ofrecer «Aplicar». */
export type AlertStop = Extract<StopReason, { kind: "red_alert" | "journal_failed" }>;

export interface LastStop {
  /** Móvil en el que pasó: con otro móvil conectado la parada no es suya y se olvida. */
  serial: string;
  stop: AlertStop;
  /** Lote para «Restaurar el último lote». */
  lastBatch?: number;
}

export function isAlertStop(stop: StopReason | null): stop is AlertStop {
  return stop?.kind === "red_alert" || stop?.kind === "journal_failed";
}

/**
 * La restauración dejó el móvil como estaba: terminó sin pararse, todo volvió (`failed`
 * vacío) y la comprobación posterior salió limpia. Es lo único que resuelve una parada.
 */
export function restoreClean(o: RestoreOutcome): boolean {
  return (
    o.stopped === null && o.failed.length === 0 && o.postcheck !== null && o.postcheck.problems.length === 0
  );
}

interface State {
  /** Edición del programa. En la de testers nada abre los pasos 4 a 9 (y el PC no escribe). */
  edition: Edition;
  level: Level;
  step: StepId;
  stepStatus: Record<StepId, StepStatus>;
  device?: DeviceInfo;
  console: CommandRecord[];
  error?: string;
  /** «Restaurar e historial» está abierto en lugar del paso actual. */
  historyOpen: boolean;
  /** «Ajustes» está abierto en lugar del paso actual (nunca a la vez que el historial). */
  settingsOpen: boolean;
  preferences: Preferences;
  /**
   * Última alerta roja o fallo del historial. Sobrevive a cambiar de pantalla (y a volver a
   * conectar el mismo móvil); se borra tras una restauración limpia o al conectar (o copiar)
   * otro móvil.
   */
  lastStop: LastStop | null;
  /** Hay una limpieza o una restauración en marcha. */
  writing: boolean;
  /** Sube cada vez que el PC confirma que guardó un nivel nuevo (la limpieza rehace la lista). */
  levelSaved: number;
  /** Lo que el PC guardó de este móvil la última vez que se reanudó (guías y teclado incluidos). */
  progress: DeviceProgress | null;
  /** Tras perder la Wi-Fi, el paso 2 abre el modo sin cable con «Volver a conectar». */
  resumeWireless: boolean;
}

interface Actions {
  setEdition: (edition: Edition) => void;
  setLevel: (level: Level) => void;
  setStep: (step: StepId) => void;
  setStepStatus: (step: StepId, status: StepStatus) => void;
  /** Móvil conectado o copiado. Si es otro que el de la parada guardada, la olvida. */
  setDevice: (device?: DeviceInfo) => void;
  pushConsole: (rec: CommandRecord) => void;
  setError: (error?: string) => void;
  setHistoryOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  setPreferences: (preferences: Preferences) => void;
  setLastStop: (lastStop: LastStop | null) => void;
  /** Guarda una parada del móvil conectado (o del de la parada anterior). */
  raiseStop: (stop: AlertStop, lastBatch?: number) => void;
  setWriting: (writing: boolean) => void;
  /** El PC ya guardó el nivel elegido. */
  markLevelSaved: () => void;
  /** Termina «Preparar el PC»: lo marca hecho y deja activo «Conectar el móvil». */
  completePreparePc: () => void;
  /** Termina «Conectar el móvil»: lo marca hecho y deja activa «Copia de seguridad». */
  completeConnect: () => void;
  /** Termina «Copia de seguridad»: la marca hecha y se queda en ella para ver el resumen. */
  completeBackup: () => void;
  /**
   * Tras la copia (solo si `writes_allowed`): pasa al paso 4 «Instalar apps»; el 5 queda
   * «No hace falta» si el perfil no tiene ajustes del instalador; el resto queda pendiente.
   */
  continueAfterBackup: (summary: SnapshotSummary) => void;
  /**
   * Termina «Instalar apps»: lo marca hecho y deja activo «Quitar bloqueo del instalador»
   * (o «Limpieza» si ese paso no hace falta en este móvil).
   */
  completeInstallApps: () => void;
  /** Termina «Quitar bloqueo del instalador»: lo marca hecho y deja activa la «Limpieza». */
  completeInstallerBypass: () => void;
  /** Termina «Limpieza»: la marca hecha y deja activas las «Notificaciones». */
  completeDebloat: () => void;
  /**
   * Termina «Notificaciones»: las marca hechas y deja activos los «Ajustes en el móvil»
   * (o el «Informe final» si ese paso no hace falta en este móvil).
   */
  completeNotifications: () => void;
  /** Termina «Ajustes en el móvil» (o lo deja «No hace falta») y deja activo el «Informe final». */
  completePhoneSettings: (mark?: StepMark) => void;
  /**
   * Reanuda un móvil que ya tiene `progress.json` (se llama tras `continueAfterBackup`): los pasos
   * marcados pasan a hechos u omitidos y queda activo el primero sin marcar.
   */
  applyProgress: (p: DeviceProgress) => void;
  /** Vuelve al paso 4 (p. ej. falta InstallerX Revived): el paso 5 vuelve a quedar pendiente. */
  backToInstallApps: () => void;
  /**
   * Abre «Instalar apps» desde cualquier paso tras la copia, sin deshacer lo hecho. Al terminarlo
   * se sigue por el primer paso sin hacer.
   */
  openInstallApps: () => void;
  /** Vuelve al paso en el que iba el recorrido (el activo), p. ej. tras abrir «Instalar apps». */
  resumeFlow: () => void;
  /** Abre a mano cualquier paso del 4 al 9 tras la copia (sin seguir el orden). */
  openStep: (step: StepId) => void;
  /**
   * Tras un «Restaurar todo» limpio (el PC ya olvidó los pasos marcados): se empieza otra vez por
   * el paso 4. Antes de la copia no cambia nada.
   */
  startOver: () => void;
  /** Vuelve a «Conectar el móvil» (se perdió el móvil), olvida el móvil y cierra el historial. */
  backToConnect: () => void;
  setResumeWireless: (resumeWireless: boolean) => void;
}

export function initialState(): State {
  return {
    edition: "principal",
    level: "novato",
    step: "prepare_pc",
    stepStatus: {
      prepare_pc: "active",
      connect: "todo",
      backup: "todo",
      // Los pasos 4 a 9 llegan en hitos posteriores.
      install_apps: "locked",
      installer_bypass: "locked",
      debloat: "locked",
      notifications: "locked",
      phone_settings: "locked",
      report: "locked",
    },
    device: undefined,
    console: [],
    error: undefined,
    historyOpen: false,
    settingsOpen: false,
    preferences: DEFAULT_PREFERENCES,
    lastStop: null,
    writing: false,
    levelSaved: 0,
    progress: null,
    resumeWireless: false,
  };
}

export const useStore = create<State & Actions>((set) => ({
  ...initialState(),
  setEdition: (edition) => set({ edition }),
  setLevel: (level) => set({ level }),
  setStep: (step) => set({ step }),
  setStepStatus: (step, status) =>
    set((s) => ({ stepStatus: { ...s.stepStatus, [step]: status } })),
  setDevice: (device) =>
    set((s) => ({
      device,
      lastStop: device && s.lastStop && s.lastStop.serial !== device.serial ? null : s.lastStop,
    })),
  setError: (error) => set({ error }),
  setHistoryOpen: (historyOpen) => set(historyOpen ? { historyOpen, settingsOpen: false } : { historyOpen }),
  setSettingsOpen: (settingsOpen) => set(settingsOpen ? { settingsOpen, historyOpen: false } : { settingsOpen }),
  setPreferences: (preferences) => set({ preferences }),
  setLastStop: (lastStop) => set({ lastStop }),
  raiseStop: (stop, lastBatch) =>
    set((s) => ({
      lastStop: { serial: s.device?.serial ?? s.lastStop?.serial ?? "", stop, lastBatch },
    })),
  setWriting: (writing) => set({ writing }),
  markLevelSaved: () => set((s) => ({ levelSaved: s.levelSaved + 1 })),
  completePreparePc: () =>
    set((s) => ({
      step: "connect",
      stepStatus: { ...s.stepStatus, prepare_pc: "done", connect: "active" },
    })),
  completeConnect: () =>
    set((s) => ({
      step: "backup",
      stepStatus: { ...s.stepStatus, connect: "done", backup: "active" },
    })),
  completeBackup: () =>
    set((s) => ({ stepStatus: { ...s.stepStatus, backup: "done" } })),
  continueAfterBackup: (summary) =>
    set((s) => {
      // La versión para testers termina en la copia: nunca abre el paso 4.
      if (s.edition === "testers") return {};
      return {
        step: "install_apps",
        stepStatus: {
          ...s.stepStatus,
          backup: "done",
          install_apps: "active",
          installer_bypass: summary.installer_step ? "todo" : "skipped",
          debloat: "todo",
          notifications: "todo",
          phone_settings: "todo",
          report: "todo",
        },
      };
    }),
  completeInstallApps: () =>
    set((s) => {
      // El primer paso sin hacer: el 5 en el recorrido normal, o en el que ibas si volviste al 4.
      const after = STEP_ORDER.slice(STEP_ORDER.indexOf("install_apps") + 1);
      const next = after.find((id) => !["done", "skipped"].includes(s.stepStatus[id])) ?? "report";
      return {
        step: next,
        stepStatus: { ...s.stepStatus, install_apps: "done", [next]: "active" },
      };
    }),
  completeInstallerBypass: () =>
    set((s) => ({
      step: "debloat",
      stepStatus: { ...s.stepStatus, installer_bypass: "done", debloat: "active" },
    })),
  completeDebloat: () =>
    set((s) => ({
      step: "notifications",
      stepStatus: { ...s.stepStatus, debloat: "done", notifications: "active" },
    })),
  completeNotifications: () =>
    set((s) => {
      const next = s.stepStatus.phone_settings === "skipped" ? "report" : "phone_settings";
      return {
        step: next,
        stepStatus: { ...s.stepStatus, notifications: "done", [next]: "active" },
      };
    }),
  completePhoneSettings: (mark = "done") =>
    set((s) => ({
      step: "report",
      stepStatus: { ...s.stepStatus, phone_settings: mark, report: "active" },
    })),
  applyProgress: (p) =>
    set((s) => {
      const status = { ...s.stepStatus };
      let active: StepId | undefined;
      for (const id of RESUMABLE) {
        const mark = p.steps[id];
        if (mark) status[id] = mark;
        // «No hace falta» viene del perfil, no del progreso guardado.
        else if (status[id] !== "skipped") {
          if (active === undefined) {
            active = id;
            status[id] = "active";
          } else status[id] = "todo";
        }
      }
      // Todo hecho: se pasa al informe final.
      status.report = "active";
      if (active !== undefined) status.report = "todo";
      return { progress: p, step: active ?? "report", stepStatus: status };
    }),
  backToInstallApps: () =>
    set((s) => ({
      step: "install_apps",
      stepStatus: { ...s.stepStatus, install_apps: "active", installer_bypass: "todo" },
    })),
  openInstallApps: () =>
    set((s) => {
      if (s.edition === "testers" || s.stepStatus.install_apps === "locked" || s.writing) return {};
      const status = s.stepStatus.install_apps === "todo" ? "active" : s.stepStatus.install_apps;
      return {
        step: "install_apps",
        historyOpen: false,
        settingsOpen: false,
        stepStatus: { ...s.stepStatus, install_apps: status },
      };
    }),
  resumeFlow: () =>
    set((s) => {
      if (s.writing) return {};
      const afterBackup = STEP_ORDER.slice(STEP_ORDER.indexOf("install_apps"));
      const active = afterBackup.find((id) => s.stepStatus[id] === "active");
      return active ? { step: active, historyOpen: false, settingsOpen: false } : {};
    }),
  openStep: (step) =>
    set((s) => {
      if (s.edition === "testers" || s.writing || s.stepStatus.backup !== "done") return {};
      if (STEP_ORDER.indexOf(step) < STEP_ORDER.indexOf("install_apps")) return {};
      if (s.stepStatus[step] === "locked") return {};
      // El paso abierto pasa a ser el actual; los que estaban «en curso» y no se terminaron
      // vuelven a «pendiente» (siguen abiertos desde la barra lateral).
      const status = { ...s.stepStatus };
      for (const id of STEP_ORDER.slice(STEP_ORDER.indexOf("install_apps"))) {
        if (status[id] === "active" && id !== step) status[id] = "todo";
      }
      if (status[step] === "todo") status[step] = "active";
      return { step, historyOpen: false, settingsOpen: false, stepStatus: status };
    }),
  startOver: () =>
    set((s) => {
      if (s.edition === "testers" || s.stepStatus.install_apps === "locked") return {};
      const status = { ...s.stepStatus };
      for (const id of RESUMABLE) if (status[id] !== "skipped") status[id] = "todo";
      status.install_apps = "active";
      status.report = "todo";
      return { step: "install_apps", stepStatus: status, progress: null };
    }),
  setResumeWireless: (resumeWireless) => set({ resumeWireless }),
  backToConnect: () =>
    set((s) => {
      // Lo que va después de la copia se vuelve a abrir al repetirla.
      const after = initialState().stepStatus;
      return {
        step: "connect",
        device: undefined,
        historyOpen: false,
        settingsOpen: false,
        resumeWireless: false,
        stepStatus: {
          ...s.stepStatus,
          connect: "active",
          backup: "todo",
          install_apps: after.install_apps,
          installer_bypass: after.installer_bypass,
          debloat: after.debloat,
          notifications: after.notifications,
          phone_settings: after.phone_settings,
          report: after.report,
        },
      };
    }),
  pushConsole: (rec) =>
    set((s) => ({
      console:
        s.console.length >= MAX_CONSOLE_LINES
          ? [...s.console.slice(s.console.length - MAX_CONSOLE_LINES + 1), rec]
          : [...s.console, rec],
    })),
}));

const MAX_CONSOLE_LINES = 500;
