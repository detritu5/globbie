// Envoltorio tipado de los comandos y eventos de Tauri (src-tauri/src/commands.rs).
// Tauri convierte los argumentos camelCase a snake_case de Rust.
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { listen } from "@tauri-apps/api/event";
import type { GuideDto } from "./guides/types";

export type { GuideDto } from "./guides/types";

export type Level = "novato" | "intermedio" | "avanzado";

export interface AppSettings {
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
  | { kind: "ready"; serial: string; model: string | null; transport: "usb" | "tcp" };

export type Soc = "media_tek" | "qualcomm" | "unknown" | { other: string };

export type MatchResult =
  | { kind: "supported"; profile_id: string; tested: boolean }
  | { kind: "unsupported_version"; profile_id: string; reason: string }
  | { kind: "no_profile" };

export interface SnapshotSummary {
  /** Serial del móvil de la copia. */
  serial: string;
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
  /** Perfil compatible con modelos confirmados: se puede limpiar. */
  writes_allowed: boolean;
  /** El perfil tiene ajustes del instalador (paso 5); Samsung no. */
  installer_step: boolean;
}

// ---- Limpieza, historial, restaurar e informe (src-tauri/src/commands.rs) ---------------
// Los enums con dato llegan como `{ kind, detail? }` (serde `tag = "kind", content = "detail"`).

export type Action = "uninstall" | "disable";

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
  | "qualcomm_on_media_tek";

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
}

export interface DebloatPlan {
  items: PlanItem[];
  /** Tier 4 presentes en el móvil: se dejan tal cual. */
  kept: PlanItem[];
  protected_count: number;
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
  | { kind: "failed"; detail: string };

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
  /** Líneas dañadas del historial que no se pudieron leer: si no es 0, hay que avisar. */
  skipped_lines: number;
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
  disabled: number;
  protected: string[];
  failed: string[];
  pending: string[];
  /** Cambios cuya última restauración no salió. */
  restore_failed: string[];
  restored: number;
  postcheck: PostCheck | null;
}

export interface InstallProgress {
  downloaded: number;
  total: number | null;
}

export const getSettings = () => invoke<AppSettings>("get_settings");
export const setLevel = (level: Level) => invoke<void>("set_level", { level });
export const toolchainStatus = () => invoke<ToolchainStatusDto>("toolchain_status");
export const acceptSdkLicense = (sha256: string) => invoke<void>("accept_sdk_license", { sha256 });
export const installPlatformTools = () => invoke<CandidateDto>("install_platform_tools");
export const deviceState = () => invoke<ConnectionState>("device_state");
/**
 * Mensajes de `capture_backup` que significan «el móvil ya no está»
 * (src-tauri/src/commands.rs: `snapshot_error_es` y el «Conecta el móvil…» de `capture_backup`).
 * Deben mantenerse sincronizados con commands.rs (lo comprueba `backup_errors_match_the_ui_contract`).
 */
export const DEVICE_LOST_PREFIX = "Se perdió la conexión con el móvil";
export const NOT_READY_ERROR = "Conecta el móvil antes de hacer la copia";

export const captureBackup = () => invoke<SnapshotSummary>("capture_backup");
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

/** Plan del nivel guardado en los ajustes (el nivel lo decide el PC, no la interfaz). */
export const debloatPlan = () => invoke<DebloatPlan>("debloat_plan");
export const applyDebloat = (packages: string[]) =>
  invoke<ApplyOutcome>("apply_debloat", { packages });
export const history = () => invoke<HistoryView>("history");
export const restoreChanges = (target: RestoreTarget) =>
  invoke<RestoreOutcome>("restore_changes", { target });
export const finalReport = () => invoke<FinalReport>("final_report");

/** Devuelve la función que cancela la suscripción. */
export async function onConsoleLine(cb: (rec: CommandRecord) => void): Promise<() => void> {
  return listen<CommandRecord>("console-line", (e) => cb(e.payload));
}
export async function onInstallProgress(cb: (p: InstallProgress) => void): Promise<() => void> {
  return listen<InstallProgress>("install-progress", (e) => cb(e.payload));
}
export async function onDebloatProgress(cb: (p: DebloatProgress) => void): Promise<() => void> {
  return listen<DebloatProgress>("debloat-progress", (e) => cb(e.payload));
}

/** Abre un enlace en el navegador del sistema. */
export const openExternal = (url: string) => openUrl(url);
