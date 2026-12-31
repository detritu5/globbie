// Envoltorio tipado de los comandos y eventos de Tauri (src-tauri/src/commands.rs).
// Tauri convierte los argumentos camelCase a snake_case de Rust.
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { GuideDto } from "./guides/types";

export type { GuideDto } from "./guides/types";

export type Level = "novato" | "intermedio" | "avanzado";

/** Edición del programa: la de testers solo lee el móvil (pasos 1 a 3). La decide el PC. */
export type Edition = "principal" | "testers";

export type Theme = "tinta" | "vineta" | "globo" | "recreativa" | "grok";
export type Language = "es" | "en";
export type FontChoice = "theme" | "legible" | "system";
export type TextSize = "small" | "normal" | "large" | "larger";

/** Lo que se elige en «Ajustes» además del nivel. `language: null` = el idioma de Windows. */
export interface Preferences {
  theme: Theme;
  language: Language | null;
  font: FontChoice;
  text_size: TextSize;
}

export interface AppSettings extends Partial<Preferences> {
  level: Level;
  sdk_license_sha256: string | null;
}

export type StepId =
  | "prepare_pc"
  | "connect"
  | "backup"
  | "install_apps"
  | "installer_bypass"
  | "debloat"
  | "notifications"
  | "phone_settings"
  | "report";

export interface CommandRecord {
  ts: string;
  step: StepId;
  program: string;
  args: string[];
  exit_code: number | null;
  stdout: string;
  stderr: string;
  duration_ms: number;
  timed_out: boolean;
}

export type AdbSource = "globbie" | "loose_folder" | "android_studio" | "path";

export interface CandidateDto {
  path: string;
  source: AdbSource;
  version: string | null;
}

export interface ToolchainStatusDto {
  state: "missing" | "outdated" | "up_to_date" | "latest_unknown";
  current: CandidateDto | null;
  latest: string | null;
  candidates: CandidateDto[];
  license_text: string | null;
  license_sha256: string | null;
  license_accepted: boolean;
}

export type ConnectionState =
  | { kind: "no_device" }
  | { kind: "unauthorized"; serial: string }
  | { kind: "offline"; serial: string }
  | { kind: "no_permissions"; serial: string }
  | { kind: "multiple"; serials: string[] }
  | {
      kind: "ready";
      serial: string;
      model: string | null;
      transport: "usb" | "tcp";
      hardware_serial?: string | null;
      also_wireless?: boolean;
    };

export type WirelessErrorKind =
  | "invalid_address"
  | "invalid_code"
  | "bad_code"
  | "unreachable"
  | "timeout"
  | "paired_not_connected"
  | "unknown_phone"
  | "no_adb";

export interface WirelessError {
  kind: WirelessErrorKind;
  detail?: string;
}

export type Soc = "media_tek" | "qualcomm" | "unknown" | { other: string };

export type MatchResult =
  | { kind: "supported"; profile_id: string; tested: boolean }
  | { kind: "unsupported_version"; profile_id: string; reason: string }
  /** Sin perfil propio que permita cambios: se usa uno a medida hecho con la lista de UAD-ng. */
  | { kind: "generic"; profile_id: string; reason: string | null }
  | { kind: "no_profile" };

export interface SnapshotSummary {
  /** Serial del móvil de la copia. */
  serial: string;
  /** Marca detectada en el móvil. */
  brand: string;
  model: string;
  market_name: string | null;
  rom_version: string | null;
  android_release: string;
  soc: Soc;
  package_count: number;
  disabled_count: number;
  third_party_count: number;
  untouchable_present: number;
  profile_match: MatchResult;
  /** Perfil de limpieza elegido solo por marca y modelo (p. ej. «Vivo · OriginOS 7»). */
  profile_name: string | null;
  /** Se puede seguir al paso 4: siempre, salvo en Globbie Testers. */
  writes_allowed: boolean;
  /** El perfil tiene ajustes del instalador (paso 5); Samsung no. */
  installer_step: boolean;
}

// ---- Limpieza, historial, restaurar e informe (src-tauri/src/commands.rs) ---------------
// Los enums con dato llegan como `{ kind, detail? }` (serde `tag = "kind", content = "detail"`).

export type Action = "uninstall" | "disable" | "uninstall_on_phone";

export type Rejection =
  | "no_original_snapshot"
  | "read_only_device"
  | "untouchable"
  | "not_in_profile"
  | "keep_tier"
  | "wrong_action"
  | "not_in_original"
  | "appfilter_only_disable"
  | "no_other_browser"
  | "no_other_keyboard"
  | "qualcomm_on_media_tek"
  | "setting_not_in_profile"
  | "not_installed"
  | "not_allowed_here"
  | "refused_by_rom";

export interface PackageState {
  installed: boolean;
  disabled: boolean;
}

export type ItemStatus =
  | { kind: "proposed"; detail: { selected: boolean } }
  | { kind: "not_present" }
  | { kind: "already_done" }
  | { kind: "blocked"; detail: Rejection };

export interface PlanItem {
  package: string;
  name: string | null;
  notes: string | null;
  tier: number;
  action: Action;
  status: ItemStatus;
  command: string;
  undo: string;
  /** Viene en el sistema del móvil; `null` si no se sabe. */
  system: boolean | null;
}

/** Nivel de UAD-ng, de menos a más arriesgado. */
export type Removal = "recommended" | "advanced" | "expert" | "unsafe";

export interface SafetyLabels {
  /** Hay lista de UAD-ng. Sin ella no se sabe qué apps están sin clasificar. */
  available: boolean;
  /** Solo los paquetes pedidos que UAD-ng clasifica. */
  labels: Record<string, Removal>;
}

export interface DebloatPlan {
  items: PlanItem[];
  /** Tier 4 presentes en el móvil: se dejan tal cual. */
  kept: PlanItem[];
  protected_count: number;
  /** Móvil sin perfil propio: la lista sale de cruzar sus apps con la de UAD-ng. */
  generic?: boolean;
  /** Ese móvil necesita la lista de UAD-ng y no se ha podido descargar. */
  uad_missing?: boolean;
}

export type Problem =
  | { kind: "vital_missing"; detail: string }
  | { kind: "vital_disabled"; detail: string }
  | { kind: "system_ui_down" }
  | { kind: "keyboard_invalid"; detail: string }
  | { kind: "new_crash"; detail: { process: string; count: number } }
  | { kind: "device_lost" };

export interface PostCheck {
  problems: Problem[];
}

export type ItemResult =
  | { kind: "uninstalled" }
  | { kind: "disabled" }
  | { kind: "disabled_fallback" }
  | { kind: "protected"; detail: string }
  | { kind: "already_done" }
  | { kind: "not_present" }
  | { kind: "rejected"; detail: Rejection }
  | { kind: "failed"; detail: string }
  /** App de `/data/preload`: la desinstala el usuario en el móvil después de la limpieza. */
  | { kind: "waiting_on_phone" }
  | { kind: "uninstalled_on_phone" }
  | { kind: "skipped_on_phone" };

export type StopReason =
  | { kind: "red_alert"; detail: PostCheck }
  | { kind: "device_lost" }
  | { kind: "wrong_device" }
  | { kind: "journal_failed"; detail: string };

export interface ApplyOutcome {
  /** Paquete y resultado. */
  results: [string, ItemResult][];
  batches: number[];
  stopped: StopReason | null;
  last_postcheck: PostCheck | null;
  /** Capa 3: segundo plano restringido a los «Protegidos por el sistema». `null` si no hubo. */
  layer3: TweakOutcome | null;
}

export type PromptState = "gone" | "still_installed";

export interface PhoneCheck {
  postcheck: PostCheck;
  stopped: StopReason | null;
  /** Lote de la tanda, para «Restaurar el último lote». */
  batch: number | null;
}

export interface DebloatProgress {
  batch: number;
  batches: number;
  done: number;
  total: number;
  package: string;
}

export type ChangeStatus =
  | { kind: "pending" }
  | { kind: "done"; detail: { after: PackageState; fallback: boolean } }
  | { kind: "protected"; detail: { detail: string } }
  | { kind: "failed"; detail: { detail: string } };

export interface ChangeEntry {
  id: number;
  batch: number;
  ts: string;
  session: string;
  package: string;
  name: string | null;
  action: Action;
  original: PackageState;
  status: ChangeStatus;
}

export interface HistoryItem {
  entry: ChangeEntry;
  restored: boolean;
}

export interface HistoryView {
  items: HistoryItem[];
  /** Ajustes (no de paquetes): Doze, permisos de segundo plano, teclado, instalador… */
  tweaks: TweakItem[];
  /** Líneas dañadas del historial que no se pudieron leer: si no es 0, hay que avisar. */
  skipped_lines: number;
  /** Lote de una alerta roja sin resolver (sobrevive a cerrar la app): hay que restaurar. */
  alert: number | null;
}

export type RestoreTarget =
  | { kind: "change"; detail: number }
  | { kind: "batch"; detail: number }
  | { kind: "all" };

export interface RestoreOutcome {
  restored: string[];
  /** Paquete y motivo. */
  failed: [string, string][];
  postcheck: PostCheck | null;
  stopped: StopReason | null;
}

export type Verdict =
  | { kind: "PASS_READY_TO_REBOOT" }
  | { kind: "not_ready"; detail: { reasons: string[] } };

export interface FinalReport {
  verdict: Verdict;
  model: string;
  uninstalled: number;
  /** Apps de `/data/preload` que el usuario desinstaló aceptando la ventana del móvil. */
  uninstalled_on_phone: number;
  disabled: number;
  protected: string[];
  failed: string[];
  pending: string[];
  /** Cambios cuya última restauración no salió. */
  restore_failed: string[];
  restored: number;
  /** Ajustes (frase en español) que fallaron o cuya restauración no salió. */
  tweaks_failed: string[];
  /** Ajustes sin confirmar (el móvil se desconectó a mitad). */
  tweaks_pending: string[];
  /** Pasos marcados como hechos u omitidos (no cambian el veredicto). */
  steps: StepMarks;
  postcheck: PostCheck | null;
}

// ---- Pasos 4, 5, 7 y 8 (src-tauri/src/commands.rs) --------------------------------------

export type Namespace = "global" | "secure" | "system";
export type AppOp =
  | "RUN_IN_BACKGROUND"
  | "RUN_ANY_IN_BACKGROUND"
  | "WAKE_LOCK"
  | "USE_FULL_SCREEN_INTENT"
  | "SCHEDULE_EXACT_ALARM"
  | "AUTO_REVOKE_PERMISSIONS_IF_UNUSED";
export type AppOpMode = "allow" | "ignore" | "deny" | "default";

/** Un cambio que no es de paquetes. */
export type Tweak =
  | { kind: "setting"; detail: { namespace: Namespace; key: string; value: string } }
  | { kind: "doze_allow"; detail: { package: string } }
  | { kind: "app_op"; detail: { package: string; op: AppOp; mode: AppOpMode } }
  | { kind: "enable_ime"; detail: { id: string } }
  | { kind: "default_ime"; detail: { id: string } }
  | { kind: "firewall" }
  | { kind: "network_block"; detail: { package: string } }
  | { kind: "notification_permission"; detail: { package: string } }
  | { kind: "background_data"; detail: { package: string; uid: number } };

export type SettingValue = { kind: "value"; value: string } | { kind: "absent" };

/** Valor real leído del móvil, o el original guardado. */
export type TweakState =
  | { kind: "setting"; detail: SettingValue }
  | { kind: "doze"; detail: { whitelisted: boolean } }
  | { kind: "app_op"; detail: { mode: string } }
  | { kind: "ime"; detail: { enabled: boolean } }
  | { kind: "default_ime"; detail: { id: string | null } }
  | { kind: "firewall"; detail: { enabled: boolean } }
  | { kind: "network"; detail: { blocked: boolean } }
  | { kind: "permission"; detail: { granted: boolean } }
  | { kind: "background_data"; detail: { policy: "allowed" | "denied" | "unset" } };

export type TweakResult =
  | { kind: "applied" }
  | { kind: "already_done" }
  | { kind: "rejected"; detail: Rejection }
  | { kind: "failed"; detail: string };

/** Los resultados no vienen en el orden de la petición: se buscan por `Tweak`, no por posición. */
export interface TweakOutcome {
  results: [Tweak, TweakResult][];
  batches: number[];
  stopped: StopReason | null;
  last_postcheck: PostCheck | null;
}

export type TweakStatus =
  | { kind: "pending" }
  | { kind: "done" }
  | { kind: "failed"; detail: { detail: string } };

export interface TweakEntry {
  id: number;
  batch: number;
  ts: string;
  session: string;
  step: StepId;
  tweak: Tweak;
  original: TweakState;
  status: TweakStatus;
}

export interface TweakItem {
  entry: TweakEntry;
  /** Frase en español. */
  label: string;
  restored: boolean;
}

export type AppSource = "github" | "google" | "optional" | "dropped";
export type AppStatus = "missing" | "installed" | "disabled";

export interface AppRow {
  id: string;
  name: string;
  packages: string[];
  source: AppSource;
  /** 1 y 2 van marcadas de partida; las opcionales valen 255. */
  priority: number;
  status: AppStatus;
  preselected: boolean;
  /** Novato no puede desmarcarla. */
  locked: boolean;
  warning: string | null;
  /** El usuario la marcó a mano como bien instalada. */
  marked: boolean;
}

export interface InstallPlan {
  rows: AppRow[];
  /** Los servicios de Google están activos. */
  gms_enabled: boolean;
}

export type AppInstallResultKind =
  | "installed"
  | "already_installed"
  | "not_confirmed_on_phone"
  | "user_restricted"
  | "download"
  | "failed";

/** Resultado de instalar una app; `message` ya está en español. */
export interface AppInstallResult {
  kind: AppInstallResultKind;
  message: string;
}

/** Resultado de instalar apps de GitHub (paso 4), con la comprobación del móvil de después. */
export interface InstallOutcome {
  results: [string, AppInstallResult][];
  /** Alerta roja tras un lote, fallo del historial o móvil perdido. */
  stopped: StopReason | null;
  last_postcheck: PostCheck | null;
  /** Lote de la alerta roja, si la hubo: «Restaurar el último lote» quita lo que se instaló. */
  batch: number | null;
}

/** Resultado de instalar un archivo arrastrado: el paquete nuevo, si se detecta. */
export interface DroppedOutcome {
  package: string | null;
  result: AppInstallResult;
  stopped: StopReason | null;
  last_postcheck: PostCheck | null;
  /** Lote de la alerta roja, si la hubo. */
  batch: number | null;
}

/** Evento `app-install-progress` del paso 4 (el `install-progress` es el de adb del paso 1). */
export interface AppInstallProgress {
  id: string;
  phase: string;
  done: number;
  total: number;
  bytes: [number, number | null] | null;
}

export interface KeyboardChoice {
  id: string;
  label: string;
  official: boolean;
  is_default: boolean;
}

export type BypassItem =
  | {
      kind: "flag";
      detail: {
        namespace: Namespace;
        key: string;
        target_value: string;
        default_rollback_value: string;
        purpose: string;
      };
    }
  /** Congelar el verificador de instalaciones de la marca (Vivo: appfilter; OPPO: appdetail). */
  | { kind: "freeze"; detail: { package: string; name: string | null } }
  /** Encender el cortafuegos de Android (cadena 3). */
  | { kind: "firewall" }
  /** Dejar una app sin internet con ese cortafuegos (sin tocar el paquete). */
  | { kind: "network_block"; detail: { package: string; name: string | null } }
  | { kind: "shield"; detail: { package: string } };

export interface BypassPlan {
  items: [BypassItem, ItemStatus][];
  /** `false` si el perfil no tiene nada que hacer en este paso (Samsung). */
  needed: boolean;
}

export interface BypassOutcome {
  tweaks: TweakOutcome;
  freeze: ApplyOutcome | null;
}

export interface NotifRow {
  package: string;
  name: string | null;
  preselected: boolean;
  /** Ya está en la lista blanca de Doze. */
  done: boolean;
}

export interface NotifPlan {
  rows: NotifRow[];
  /** Apps instaladas por el usuario que se pueden añadir (sin las de `rows`). */
  user_apps: NotifRow[];
  /** Apps del sistema que se pueden añadir (sin intocables ni las de `rows`). Vacía en Novato. */
  system_apps: NotifRow[];
  /** Permisos especiales que esta ROM no guarda por ADB: no se intentan. */
  refused_ops: AppOp[];
}

export interface ManualRules {
  package: string;
  name: string | null;
}

export interface Gate {
  open: boolean;
  /** Motivos en español de que siga cerrada. */
  reasons: string[];
}

export type StepMark = "done" | "skipped";
export type StepMarks = Partial<Record<StepId, StepMark>>;

export interface DeviceProgress {
  steps: StepMarks;
  /** Guías del paso 8 que el usuario ya confirmó. */
  guides_done: string[];
  /** El usuario eligió Gboard en el paso 4. */
  keyboard_chosen: boolean;
  /** Apps del paso 4 que el usuario marcó a mano como bien instaladas. */
  manual_installed: string[];
  /** Pasos dados por hechos con la puerta cerrada («Continuar igualmente»). */
  forced_steps: StepId[];
  updated: string;
}

export interface InstallProgress {
  downloaded: number;
  total: number | null;
}

export const appEdition = () => invoke<Edition>("app_edition");
export const getSettings = () => invoke<AppSettings>("get_settings");
export const setLevel = (level: Level) => invoke<void>("set_level", { level });
export const setPreferences = (preferences: Preferences) => invoke<void>("set_preferences", { preferences });
export const toolchainStatus = () => invoke<ToolchainStatusDto>("toolchain_status");
export const acceptSdkLicense = (sha256: string) => invoke<void>("accept_sdk_license", { sha256 });
export const installPlatformTools = () => invoke<CandidateDto>("install_platform_tools");
export const deviceState = () => invoke<ConnectionState>("device_state");
export const wirelessPair = (address: string, code: string) =>
  invoke<ConnectionState>("wireless_pair", { address, code });
export const wirelessConnect = (address: string) => invoke<ConnectionState>("wireless_connect", { address });
export const wirelessReconnect = (address: string | null) =>
  invoke<ConnectionState>("wireless_reconnect", { address });
/**
 * Mensajes de `capture_backup` que significan «el móvil ya no está»
 * (src-tauri/src/commands.rs: `snapshot_error_es` y el «Conecta el móvil…» de `capture_backup`).
 * Deben mantenerse sincronizados con commands.rs (lo comprueba `backup_errors_match_the_ui_contract`).
 */
/** Empieza el error de una desinstalación en el móvil cuando no se pudo escribir el historial. */
export const JOURNAL_FAILED_PREFIX = "No se pudo escribir el historial en el PC";
export const DEVICE_LOST_PREFIX = "Se perdió la conexión con el móvil";
export const NOT_READY_ERROR = "Conecta el móvil antes de hacer la copia";

export const captureBackup = () => invoke<SnapshotSummary>("capture_backup");

/** Fecha (RFC 3339) de la copia más reciente de este móvil en el PC. */
export interface PreviousBackup {
  captured_at: string;
}

/** Qué cambió en el móvil desde la copia anterior. */
export interface SnapshotDiff {
  since: string;
  /** Compilación de antes y de ahora, si hubo actualización del sistema. */
  build_changed: [string, string] | null;
  installed: string[];
  removed: string[];
  disabled: string[];
  enabled: string[];
}

export interface QuickBackup {
  summary: SnapshotSummary;
  diff: SnapshotDiff;
}

export interface InfoRow {
  label: string;
  value: string;
  hint?: string;
}

export interface InfoSection {
  id: string;
  title: string;
  rows: InfoRow[];
}

export const previousBackup = () => invoke<PreviousBackup | null>("previous_backup");
export const quickBackup = () => invoke<QuickBackup>("quick_backup");

export interface ReturnedApp {
  id: number;
  package: string;
  name: string | null;
  action: Action;
}

export interface ReturnedTweak {
  id: number;
  tweak: Tweak;
  label: string;
  now: string;
  target: string;
}

export interface UncheckedItem {
  label: string;
  reason: string;
}

export interface OtaRecheck {
  build_changed: [string, string] | null;
  apps: ReturnedApp[];
  tweaks: ReturnedTweak[];
  reboot: ReturnedTweak[];
  unchecked: UncheckedItem[];
  alert: number | null;
}

export interface OtaApplyOutcome {
  applied: string[];
  already: string[];
  failed: [string, string][];
  on_phone: string[];
  batches: number[];
  stopped: StopReason | null;
  last_postcheck: PostCheck | null;
}

/** Solo lectura: qué cambios de Globbie ha deshecho la actualización. */
export const otaRecheck = () => invoke<OtaRecheck>("ota_recheck_cmd");
/** Vuelve a aplicar lo seleccionado; el PC pasa por el verificador. */
export const applyOta = (packages: string[], tweakIds: number[]) =>
  invoke<OtaApplyOutcome>("apply_ota_cmd", { packages, tweakIds });
export const phoneInfo = () => invoke<InfoSection[]>("phone_info");
export const exportSession = (dest: string) => invoke<void>("export_session", { dest });
export const getGuide = (profileId: string, guideId: string) =>
  invoke<GuideDto>("get_guide", { profileId, guideId });

/**
 * Errores de la limpieza, el historial y restaurar (src-tauri/src/commands.rs). Deben
 * mantenerse sincronizados con commands.rs (lo comprueba `errors_match_the_ui_contract`).
 */
export const NO_BACKUP_ERROR = "Haz primero la copia de seguridad";
export const BUSY_ERROR = "Ya hay cambios en marcha; espera a que terminen";
export const NOT_IN_PLAN_ERROR = "Hay paquetes que no están en la lista de este nivel";
export const NOTHING_TO_RESTORE_ERROR = "No hay cambios que restaurar";
/** Errores de los pasos 4 a 8 (también comprobados contra commands.rs). */
export const EXCLUSIVE_ERROR = "Solo se puede instalar una de las apps que se excluyen entre sí (por ejemplo, una sola grabadora de llamadas)";
export const STEP_NOT_READY_ERROR = "Todavía no se puede dar este paso por hecho: queda algo por resolver";
export const SKIP_NOT_ALLOWED_ERROR = "Este paso hace falta en este móvil: no se puede omitir";
export const FORCE_NOT_ALLOWED_ERROR = "Este paso no se puede dar por hecho sin cumplir lo que pide";
/** Cualquier orden que escribe (o marca un paso) con una alerta roja sin resolver en el historial. */
export const ALERT_UNRESOLVED_ERROR = "Hubo una alerta roja sin resolver: no reinicies el móvil y restaura los cambios en «Restaurar e historial» antes de seguir";

/** Plan del nivel guardado en los ajustes (el nivel lo decide el PC, no la interfaz). */
export const debloatPlan = () => invoke<DebloatPlan>("debloat_plan");
/** Etiquetas de seguridad de UAD-ng. Solo informan: no cambian el plan. */
export const safetyLabels = (packages: string[]) => invoke<SafetyLabels>("safety_labels", { packages });
export const applyDebloat = (packages: string[]) =>
  invoke<ApplyOutcome>("apply_debloat", { packages });
/** Abre en el móvil la ventana de Android para desinstalar una app de `/data/preload`. */
export const phoneUninstallStart = (pkg: string) =>
  invoke<void>("phone_uninstall_start", { package: pkg });
/** Solo lectura: `gone` si el usuario ya aceptó y la app se fue. */
export const phoneUninstallPoll = (pkg: string) =>
  invoke<PromptState>("phone_uninstall_poll", { package: pkg });
/** Cierra la desinstalación: si el usuario desiste (`gaveUp`), la app se vuelve a desactivar. */
export const phoneUninstallFinish = (pkg: string, gaveUp: boolean) =>
  invoke<ItemResult>("phone_uninstall_finish", { package: pkg, gaveUp });
/** Post-check al acabar la tanda; con alerta roja viene `stopped`. */
export const phoneUninstallPostcheck = () => invoke<PhoneCheck>("phone_uninstall_postcheck");
export const history = () => invoke<HistoryView>("history");
/** `uninstallInstalled`: «Restaurar todo» también desinstala las apps que instaló Globbie. */
export const restoreChanges = (target: RestoreTarget, uninstallInstalled = false) =>
  invoke<RestoreOutcome>("restore_changes", { target, uninstallInstalled });
export const finalReport = () => invoke<FinalReport>("final_report");

/** Paso 4: apps que se pueden instalar. */
export const installPlan = () => invoke<InstallPlan>("install_plan");
/** Descarga e instala; emite `app-install-progress` (`onAppInstallProgress`). */
export const installApps = (ids: string[]) => invoke<InstallOutcome>("install_apps", { ids });
/** Instala un `.apk`, `.apkm` o `.apks` arrastrado; devuelve el paquete nuevo, si se detecta. */
export const installDropped = (path: string) => invoke<DroppedOutcome>("install_dropped", { path });
export const openPlayStore = (pkg: string) => invoke<void>("open_play_store", { package: pkg });
export const packageInstalled = (pkg: string) =>
  invoke<boolean>("package_installed", { package: pkg });
export const keyboardChoices = () => invoke<KeyboardChoice[]>("keyboard_choices");
/** Emite `tweak-progress`. */
export const setKeyboard = (id: string) => invoke<TweakOutcome>("set_keyboard", { id });
/** Paso 5. */
export const bypassPlan = () => invoke<BypassPlan>("bypass_plan");
/** Emite `tweak-progress`. */
export const applyBypass = () => invoke<BypassOutcome>("apply_bypass");
/** Paso 7. */
export const notificationsPlan = () => invoke<NotifPlan>("notifications_plan");
/** Emite `tweak-progress`. */
export const applyNotifications = (packages: string[]) =>
  invoke<TweakOutcome>("apply_notifications", { packages });
export const manualRules = () => invoke<ManualRules[]>("manual_rules");
/** Inicio automático e inicio asociado de una app (OriginOS). `null`: no se pudo leer. */
export interface AutostartState {
  package: string;
  autostart: boolean | null;
  associated: boolean | null;
}
/** Solo lee. `null` si el perfil de este móvil no sabe leerlos. */
export const autostartStates = (packages: string[]) =>
  invoke<AutostartState[] | null>("autostart_states", { packages });
/** Guías del paso 8 del perfil de este móvil, en su orden. */
export interface GuideRef {
  id: string;
  title: string;
  /** Título en inglés, si la guía lo tiene. */
  title_en?: string | null;
}
export const phoneSettingsGuides = () => invoke<GuideRef[]>("phone_settings_guides");
/** Guías del paso 5: lo que el móvil no deja hacer por ADB se hace a mano con ellas. */
export const installerBypassGuides = () => invoke<GuideRef[]>("installer_bypass_guides");
/** Puerta de los pasos 4 a 8 (`install_apps` … `phone_settings`). */
export const stepGate = (step: StepId) => invoke<Gate>("step_gate", { step });
export const getProgress = () => invoke<DeviceProgress>("get_progress");
/** «Hecho» solo con la puerta abierta; «Omitido» solo si el paso no hace falta. */
export const markStep = (step: StepId, mark: StepMark) =>
  invoke<DeviceProgress>("mark_step", { step, mark });
/** Paso 4: marca (o desmarca) a mano una app como bien instalada. */
export const markAppInstalled = (id: string, marked: boolean) =>
  invoke<DeviceProgress>("mark_app_installed", { id, marked });
/** Paso 4: seguir aunque la puerta esté cerrada. */
export const forceStep = (step: StepId) => invoke<DeviceProgress>("force_step", { step });
export const confirmGuide = (guideId: string) =>
  invoke<DeviceProgress>("confirm_guide", { guideId });
export const runSlideCheck = (guideId: string, slide: number) =>
  invoke<boolean>("run_slide_check", { guideId, slide });
/** `pkg` solo en la guía «reglas-notificaciones». */
export const openSlide = (guideId: string, slide: number, pkg: string | null = null) =>
  invoke<void>("open_slide", { guideId, slide, package: pkg });

/** Devuelve la función que cancela la suscripción. */
export async function onConsoleLine(cb: (rec: CommandRecord) => void): Promise<() => void> {
  return listen<CommandRecord>("console-line", (e) => cb(e.payload));
}
export async function onInstallProgress(cb: (p: InstallProgress) => void): Promise<() => void> {
  return listen<InstallProgress>("install-progress", (e) => cb(e.payload));
}
export async function onAppInstallProgress(
  cb: (p: AppInstallProgress) => void,
): Promise<() => void> {
  return listen<AppInstallProgress>("app-install-progress", (e) => cb(e.payload));
}
/** Archivos que el usuario suelta sobre la ventana (rutas completas). Devuelve cómo cancelar. */
export async function onFileDrop(cb: (paths: string[]) => void): Promise<() => void> {
  return getCurrentWebview().onDragDropEvent((e) => {
    if (e.payload.type === "drop") cb(e.payload.paths);
  });
}
/** Avance de los ajustes (pasos 4, 5 y 7): mismo formato que el de la limpieza. */
export async function onTweakProgress(cb: (p: DebloatProgress) => void): Promise<() => void> {
  return listen<DebloatProgress>("tweak-progress", (e) => cb(e.payload));
}
export async function onDebloatProgress(cb: (p: DebloatProgress) => void): Promise<() => void> {
  return listen<DebloatProgress>("debloat-progress", (e) => cb(e.payload));
}

export interface BatteryStatus {
  level: number;
  charging: boolean;
}

export interface StepProgress {
  done: number;
  total: number;
  stage: string;
}

/** Lee nivel y carga de batería del móvil conectado (solo lectura). */
export const batteryStatus = () => invoke<BatteryStatus | null>("battery_status");

export async function onBackupProgress(cb: (p: StepProgress) => void): Promise<() => void> {
  return listen<StepProgress>("backup-progress", (e) => cb(e.payload));
}

export async function onReportProgress(cb: (p: StepProgress) => void): Promise<() => void> {
  return listen<StepProgress>("report-progress", (e) => cb(e.payload));
}

/** Abre un enlace en el navegador del sistema. */
export const openExternal = (url: string) => openUrl(url);
