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

/** Devuelve la función que cancela la suscripción. */
export async function onConsoleLine(cb: (rec: CommandRecord) => void): Promise<() => void> {
  return listen<CommandRecord>("console-line", (e) => cb(e.payload));
}
export async function onInstallProgress(cb: (p: InstallProgress) => void): Promise<() => void> {
  return listen<InstallProgress>("install-progress", (e) => cb(e.payload));
}

/** Abre un enlace en el navegador del sistema. */
export const openExternal = (url: string) => openUrl(url);
