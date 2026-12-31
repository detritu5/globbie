//! Paso 4: instalar apps. Las de GitHub se descargan (verificadas) y se instalan con `adb install`;
//! los archivos que arrastra el usuario (`.apk`, `.apkm`, `.apks`) también.

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::adb::{parse_package_list, Adb, AdbError, PackageState, WriteCommand};
use crate::bypass::{Gate, INSTALLERX};
use crate::catalog::{AssetMode, Catalog};
use crate::debloat::{check_batch, Progress, StopReason, BATCH_SIZE};
use crate::downloads::{fetch_app, safe_component, DownloadError};
use crate::http::Http;
use crate::journal::{InstallEntry, Journal};
use crate::profiles::{Namespace, Profile};
use crate::runner::CommandOutput;
use crate::safety::{is_gboard_ime, PostCheck, WriteContext, GBOARD_SUFFIX};
use crate::session::{now_rfc3339, StepId};
use crate::settings::Level;
use crate::snapshot::{SettingValue, Snapshot};
use crate::tweaks::{apply_tweaks, read_setting, Tweak, TweakOutcome, TweakResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSource {
    Github,
    Google,
    Optional,
    Dropped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppStatus {
    Missing,
    Installed,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppRow {
    pub id: String,
    pub name: String,
    pub packages: Vec<String>,
    pub source: AppSource,
    pub priority: u8,
    pub status: AppStatus,
    pub preselected: bool,
    pub locked: bool,
    pub warning: Option<String>,
    /// El usuario la marcó a mano como bien instalada (la rellena quien conoce el progreso).
    pub marked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallPlan {
    pub rows: Vec<AppRow>,
    pub gms_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallResult {
    Installed,
    AlreadyInstalled,
    /// Nadie pulsó «Instalar» en el móvil antes del límite de tiempo.
    NotConfirmedOnPhone,
    UserRestricted,
    Download(DownloadError),
    Failed(String),
}

impl InstallResult {
    /// Nombre estable del resultado, el que lee la interfaz.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::AlreadyInstalled => "already_installed",
            Self::NotConfirmedOnPhone => "not_confirmed_on_phone",
            Self::UserRestricted => "user_restricted",
            Self::Download(_) => "download",
            Self::Failed(_) => "failed",
        }
    }

    /// ¿Quedó la app puesta (ahora o desde antes)?
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Installed | Self::AlreadyInstalled)
    }

    pub fn message_es(&self) -> String {
        match self {
            Self::Installed => "Instalada.".into(),
            Self::AlreadyInstalled => {
                "Ya estaba instalada (el móvil tiene una versión igual o más nueva).".into()
            }
            Self::NotConfirmedOnPhone => {
                "Sin confirmar en el móvil: hay que pulsar «Instalar» en la ventana que aparece en el teléfono. Puedes volver a intentarlo.".into()
            }
            Self::UserRestricted => {
                "El móvil ha bloqueado la instalación. Activa «Instalación mediante USB» en las opciones de desarrollador y vuelve a intentarlo.".into()
            }
            Self::Download(e) => e.message_es(),
            Self::Failed(m) => m.clone(),
        }
    }
}

/// A la interfaz le llega `{ kind, message }`: el texto en español ya va dentro.
impl Serialize for InstallResult {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("InstallResult", 2)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.message_es())?;
        st.end()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallProgress {
    pub id: String,
    pub phase: String,
    pub done: usize,
    pub total: usize,
    pub bytes: Option<(u64, Option<u64>)>,
}

/// Prioridad de las apps opcionales: ninguna se instala sin que el usuario la marque.
const OPTIONAL_PRIORITY: u8 = u8::MAX;
/// Hasta esta prioridad (incluida) se preseleccionan las apps que faltan.
const PRESELECT_MAX_PRIORITY: u8 = 2;
const GMS: &str = "com.google.android.gms";
const PLAY_STORE: &str = "com.android.vending";
const SHEVERY: &str = "com.hamondev.shevery";
const LOST_ES: &str = "Se perdió la conexión con el móvil.";
const UNREADABLE_ES: &str = "Este archivo no se puede abrir; descárgalo de nuevo";

const CALL_RECORDING_WARNING: &str = "Grabar una llamada sin avisar a la otra persona puede ser ilegal según el país. Instálala solo si todos los que hablan saben que se graba y están de acuerdo.";
const FORK_WARNING: &str = "Es una versión modificada (fork) que el proyecto original ha señalado como sospechosa. Instálala solo si sabes lo que haces.";

fn level_rank(l: Level) -> u8 {
    match l {
        Level::Novato => 0,
        Level::Intermedio => 1,
        Level::Avanzado => 2,
    }
}

fn status_of(current: &Snapshot, packages: &[String]) -> AppStatus {
    let p = &current.packages;
    if !packages.iter().all(|k| p.all.contains(k)) {
        AppStatus::Missing
    } else if packages.iter().any(|k| p.disabled.contains(k)) {
        AppStatus::Disabled
    } else {
        AppStatus::Installed
    }
}

/// Qué apps se pueden instalar, con su estado en el móvil y cuáles van marcadas de partida.
/// Las de Google se instalan desde Play Store o con un archivo del usuario, no se descargan.
/// Los servicios de Google (`com.google.android.gms`) no son una fila: se activan en Ajustes.
pub fn plan_install(catalog: &Catalog, current: &Snapshot, level: Level) -> InstallPlan {
    let locked = level == Level::Novato;
    let mut rows = Vec::new();
    for a in &catalog.github {
        let mut packages = vec![a.package.clone()];
        packages.extend(a.secondary_package.clone());
        let status = status_of(current, &packages);
        rows.push(AppRow {
            id: a.id.clone(),
            name: a.name.clone(),
            preselected: a.priority <= PRESELECT_MAX_PRIORITY && status == AppStatus::Missing,
            packages,
            source: AppSource::Github,
            priority: a.priority,
            status,
            locked,
            warning: None,
            marked: false,
        });
    }
    for a in catalog.google.iter().filter(|a| a.package != GMS) {
        let packages = vec![a.package.clone()];
        let status = status_of(current, &packages);
        rows.push(AppRow {
            id: a.id.clone(),
            name: a.name.clone(),
            preselected: a.priority <= PRESELECT_MAX_PRIORITY && status == AppStatus::Missing,
            packages,
            source: AppSource::Google,
            priority: a.priority,
            status,
            locked,
            warning: None,
            marked: false,
        });
    }
    for a in &catalog.optional {
        if level_rank(level) < level_rank(a.level_min) {
            continue;
        }
        let packages = vec![a.package.clone()];
        let mut warning: Vec<&str> = Vec::new();
        if a.exclusive_group.as_deref() == Some("call_recording") {
            warning.push(CALL_RECORDING_WARNING);
        }
        if a.warning.as_deref() == Some("fork_flagged_by_upstream") {
            warning.push(FORK_WARNING);
        }
        rows.push(AppRow {
            id: a.id.clone(),
            name: a.name.clone(),
            status: status_of(current, &packages),
            packages,
            source: AppSource::Optional,
            priority: OPTIONAL_PRIORITY,
            preselected: false,
            locked,
            warning: (!warning.is_empty()).then(|| warning.join(" ")),
            marked: false,
        });
    }
    let gms_enabled =
        current.packages.all.contains(GMS) && !current.packages.disabled.contains(GMS);
    InstallPlan { rows, gms_enabled }
}

/// Lo que dijo `adb install`, junto, para buscar en ello el código de error.
fn said(out: &CommandOutput) -> String {
    format!("{}\n{}", out.stdout.trim(), out.stderr.trim())
}

enum Verdict {
    Success,
    UserRestricted,
    Downgrade,
    Failure(String),
}

fn judge(out: &CommandOutput) -> Verdict {
    let text = said(out);
    if text.contains("INSTALL_FAILED_USER_RESTRICTED") {
        Verdict::UserRestricted
    } else if text.contains("INSTALL_FAILED_VERSION_DOWNGRADE") {
        Verdict::Downgrade
    } else if out.exit_code == Some(0) && !text.contains("Failure") {
        Verdict::Success
    } else {
        let line = text
            .lines()
            .map(str::trim)
            .find(|l| l.contains("Failure") || l.contains("Error") || l.contains("error"))
            .or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty()))
            .unwrap_or("el móvil no dio ningún detalle");
        Verdict::Failure(format!("No se pudo instalar: {line}"))
    }
}

/// `adb install -r` y, si el móvil dice que es una app de pruebas, de nuevo con `-t`.
/// `None` = se agotó el tiempo esperando la confirmación en el móvil.
fn try_install(adb: &Adb, files: &[PathBuf]) -> Result<Option<CommandOutput>, AdbError> {
    let first = match adb.install(files, false) {
        Err(AdbError::Timeout) => return Ok(None),
        other => other?,
    };
    if !said(&first).contains("INSTALL_FAILED_TEST_ONLY") {
        return Ok(Some(first));
    }
    match adb.install(files, true) {
        Err(AdbError::Timeout) => Ok(None),
        other => other.map(Some),
    }
}

fn all_installed(adb: &Adb, packages: &[String]) -> Result<bool, AdbError> {
    for p in packages {
        if !adb.package_state(p)?.installed {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Un paquete que no se ha podido instalar porque se soltó el cable.
fn lost() -> InstallResult {
    InstallResult::Failed(LOST_ES.into())
}

/// Cómo se mandan los archivos al móvil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pieces {
    /// Divisiones de UNA app (`.apkm`/`.apks`, o un solo APK): un `adb install(-multiple)`.
    OneApp,
    /// Cada archivo es una app distinta (MiCTS y VISTrigger): un `adb install -r` por archivo.
    OneAppEach,
}

/// Instala los archivos y, si el móvil confirma que están los `packages`, da `Installed`.
/// `Err(())` = se perdió el móvil.
/// También devuelve los paquetes que no estaban antes y que ahora sí están: solo esos son de
/// Globbie (aunque otra pieza de la misma fila haya fallado).
fn install_files(
    adb: &Adb,
    files: &[PathBuf],
    packages: &[String],
    pieces: Pieces,
) -> Result<(InstallResult, Vec<String>), ()> {
    let mut missing_before = Vec::new();
    for p in packages {
        match adb.package_state(p) {
            Ok(st) if !st.installed => missing_before.push(p.clone()),
            Ok(_) => {}
            Err(AdbError::DeviceLost(_)) => return Err(()),
            Err(e) => return Ok((InstallResult::Failed(e.to_string()), vec![])),
        }
    }
    let result = install_checked(adb, files, packages, pieces)?;
    let mut new_packages = Vec::new();
    for p in missing_before {
        match adb.package_state(&p) {
            Ok(st) if st.installed => new_packages.push(p),
            Ok(_) => {}
            Err(AdbError::DeviceLost(_)) => return Err(()),
            // Sin poder leerlo no se anota: mejor una app de más en el móvil que quitar una
            // que no es de Globbie.
            Err(_) => {}
        }
    }
    Ok((result, new_packages))
}

fn install_checked(
    adb: &Adb,
    files: &[PathBuf],
    packages: &[String],
    pieces: Pieces,
) -> Result<InstallResult, ()> {
    let groups: Vec<&[PathBuf]> = match pieces {
        Pieces::OneApp => vec![files],
        Pieces::OneAppEach => files.chunks(1).collect(),
    };
    // Cada pieza se juzga por separado; la primera que no sale bien decide la fila.
    let (mut success, mut downgrade) = (false, false);
    for group in groups {
        let out = match try_install(adb, group) {
            Ok(Some(out)) => out,
            Ok(None) => return Ok(InstallResult::NotConfirmedOnPhone),
            Err(AdbError::DeviceLost(_)) => return Err(()),
            Err(e) => return Ok(InstallResult::Failed(e.to_string())),
        };
        match judge(&out) {
            Verdict::UserRestricted => return Ok(InstallResult::UserRestricted),
            Verdict::Failure(m) => return Ok(InstallResult::Failed(m)),
            Verdict::Downgrade => downgrade = true,
            Verdict::Success => success = true,
        }
    }
    let present = match all_installed(adb, packages) {
        Ok(p) => p,
        Err(AdbError::DeviceLost(_)) => return Err(()),
        Err(e) => return Ok(InstallResult::Failed(e.to_string())),
    };
    Ok(if !present && downgrade {
        InstallResult::Failed(
            "El móvil tiene una versión más nueva y no deja poner la de Globbie.".into(),
        )
    } else if !present {
        InstallResult::Failed(
            "El móvil dijo que la instalación salió bien, pero la app no aparece en él.".into(),
        )
    } else if success {
        InstallResult::Installed
    } else {
        InstallResult::AlreadyInstalled
    })
}

/// Anota una app que instaló Globbie. `batch` es el lote de la tanda; solo se guarda si
/// «Restaurar» la quitaría (no estaba en la copia original y no es intocable), porque solo
/// entonces una alerta roja de ese lote queda pendiente de esa app.
fn record(
    journal: &mut Journal,
    session: &str,
    check: &InstallCheck,
    batch: u64,
    package: &str,
    source: &str,
    version: Option<&str>,
) -> io::Result<()> {
    let undoable = PackageState::from_lists(&check.original.packages, package).is_none()
        && !check.profile.all_untouchable().contains(package);
    let id = journal.next_id();
    journal.record_install(&InstallEntry {
        id,
        ts: now_rfc3339(),
        session: session.to_string(),
        package: package.to_string(),
        source: source.to_string(),
        version: version.map(str::to_string),
        batch: undoable.then_some(batch),
    })
}

/// Lo que hace falta para bajar e instalar una app de GitHub.
struct GithubJob<'a> {
    packages: Vec<String>,
    repo: &'a str,
    prefer: &'a str,
    exclude: &'a str,
    mode: AssetMode,
}

fn job<'a>(catalog: &'a Catalog, id: &str) -> Option<GithubJob<'a>> {
    if let Some(a) = catalog.github.iter().find(|a| a.id == id) {
        let mut packages = vec![a.package.clone()];
        packages.extend(a.secondary_package.clone());
        return Some(GithubJob {
            packages,
            repo: &a.github_repo,
            prefer: &a.asset_prefer_regex,
            exclude: &a.asset_exclude_regex,
            mode: a.asset_mode,
        });
    }
    let a = catalog.optional.iter().find(|a| a.id == id)?;
    Some(GithubJob {
        packages: vec![a.package.clone()],
        repo: &a.github_repo,
        prefer: a.asset_prefer_regex.as_deref().unwrap_or(""),
        exclude: "",
        mode: AssetMode::SingleReleaseApk,
    })
}

/// Lo que hace falta para comprobar el móvil después de instalar: el perfil (apps vitales) y la
/// copia original.
pub struct InstallCheck<'a> {
    pub profile: &'a Profile,
    pub original: &'a Snapshot,
}

/// Resultado de instalar apps de GitHub: el de cada app, la parada (alerta roja tras un lote o
/// móvil perdido) y la última comprobación.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstallOutcome {
    pub results: Vec<(String, InstallResult)>,
    pub stopped: Option<StopReason>,
    pub last_postcheck: Option<PostCheck>,
    /// Lote de la alerta roja, si la hubo: lo que se restaura desde la parada.
    pub batch: Option<u64>,
}

/// Resultado de instalar un archivo arrastrado: el paquete nuevo (si se detecta), el resultado,
/// la parada y la comprobación posterior (solo si se mandó algo al móvil).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DroppedOutcome {
    pub package: Option<String>,
    pub result: InstallResult,
    pub stopped: Option<StopReason>,
    pub last_postcheck: Option<PostCheck>,
    /// Lote de la alerta roja, si la hubo.
    pub batch: Option<u64>,
}

/// Crashes de antes de instalar, para que el post-check solo cuente los nuevos.
fn crash_baseline(adb: &Adb) -> Option<String> {
    adb.shell_read(&["logcat", "-d", "-b", "crash"]).ok()
}

/// Descarga (verificada) e instala cada app, en lotes de `BATCH_SIZE` con un post-check después
/// de cada lote en el que se mandó algo al móvil. Una que falla o que nadie confirma en el móvil
/// no para a las demás; una alerta roja (anotada en el historial) para las que quedan, y si se
/// pierde el móvil, las que quedan salen como fallidas.
#[allow(clippy::too_many_arguments)]
pub fn install_github(
    adb: &Adb,
    http: &dyn Http,
    cache: &Path,
    journal: &mut Journal,
    session: &str,
    catalog: &Catalog,
    check: &InstallCheck,
    ids: &[String],
    progress: &mut dyn FnMut(&InstallProgress),
) -> io::Result<InstallOutcome> {
    let total = ids.len();
    let mut out = InstallOutcome {
        results: Vec::new(),
        stopped: None,
        last_postcheck: None,
        batch: None,
    };
    let Some(baseline) = crash_baseline(adb) else {
        out.results = ids.iter().map(|id| (id.clone(), lost())).collect();
        out.stopped = Some(StopReason::DeviceLost);
        return Ok(out);
    };
    // Una tanda de instalaciones es un lote del historial (para la alerta roja).
    let alert_batch = journal.next_batch();
    for (b, chunk) in ids.chunks(BATCH_SIZE).enumerate() {
        let mut sent = false;
        for (i, id) in chunk.iter().enumerate() {
            let done = b * BATCH_SIZE + i;
            let mut report = |phase: &str, bytes: Option<(u64, Option<u64>)>| {
                progress(&InstallProgress {
                    id: id.clone(),
                    phase: phase.into(),
                    done,
                    total,
                    bytes,
                })
            };
            if out.stopped.is_some() {
                out.results.push((id.clone(), lost()));
                continue;
            }
            let Some(job) = job(catalog, id) else {
                out.results.push((
                    id.clone(),
                    InstallResult::Failed(format!("«{id}» no está en el catálogo de apps.")),
                ));
                continue;
            };
            report("download", None);
            let files = match fetch_app(
                http,
                cache,
                id,
                job.repo,
                job.prefer,
                job.exclude,
                job.mode,
                &mut |d, t| report("download", Some((d, t))),
            ) {
                Ok(f) => f,
                Err(e) => {
                    out.results.push((id.clone(), InstallResult::Download(e)));
                    continue;
                }
            };
            report("install", None);
            sent = true;
            let pieces = match job.mode {
                AssetMode::AllMatchingApks => Pieces::OneAppEach,
                AssetMode::SingleReleaseApk => Pieces::OneApp,
            };
            let (result, new_packages) = match install_files(adb, &files, &job.packages, pieces) {
                Ok(r) => r,
                Err(()) => {
                    out.stopped = Some(StopReason::DeviceLost);
                    (lost(), vec![])
                }
            };
            // Solo se anotan los paquetes que no estaban antes y ahora sí: una actualización
            // sobre una app del usuario no es de Globbie y «Restaurar todo» no debe quitarla.
            // La carpeta de la descarga lleva la versión: `<cache>/<app>/<versión>/<apk>`.
            let tag = files
                .first()
                .and_then(|f| f.parent())
                .and_then(|d| d.file_name())
                .map(|t| t.to_string_lossy().into_owned());
            let source = format!("github:{}", job.repo);
            for p in &new_packages {
                record(
                    journal,
                    session,
                    check,
                    alert_batch,
                    p,
                    &source,
                    tag.as_deref(),
                )?;
            }
            out.results.push((id.clone(), result));
        }
        if out.stopped.is_some() {
            // Sin móvil no hay comprobación que valga: el informe pedirá otra.
            out.last_postcheck = None;
            break;
        }
        if sent {
            let (pc, stop) = check_batch(
                adb,
                check.profile,
                check.original,
                &baseline,
                journal,
                alert_batch,
            );
            out.last_postcheck = Some(pc);
            if stop.is_some() {
                if matches!(stop, Some(StopReason::RedAlert(_))) {
                    out.batch = Some(alert_batch);
                }
                out.stopped = stop;
                break;
            }
        }
    }
    // Sin móvil, las que quedan salen como fallidas; tras una alerta roja ni se intentan.
    if out.stopped == Some(StopReason::DeviceLost) {
        let rest: Vec<_> = ids[out.results.len()..]
            .iter()
            .map(|id| (id.clone(), lost()))
            .collect();
        out.results.extend(rest);
    }
    Ok(out)
}

/// Tope de bytes que se extraen de un `.apkm`/`.apks` (una bomba ZIP no llena el disco).
const MAX_EXTRACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Tope de `.apk` en la raíz de un `.apkm`/`.apks`.
const MAX_EXTRACT_APKS: usize = 64;
const TOO_BIG_ES: &str = "El archivo es demasiado grande o tiene demasiadas piezas.";

#[derive(Debug)]
pub(crate) enum ExtractError {
    Unreadable,
    TooBig,
    Io(io::Error),
}

impl From<io::Error> for ExtractError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Saca de un `.apkm`/`.apks` los `.apk` de la raíz (la base y sus divisiones), con tope de
/// bytes y de piezas. Si falla por lo que sea, `dest` se borra.
fn extract_splits(file: &Path, dest: &Path) -> Result<Vec<PathBuf>, ExtractError> {
    extract_splits_limited(file, dest, MAX_EXTRACT_BYTES, MAX_EXTRACT_APKS)
}

pub(crate) fn extract_splits_limited(
    file: &Path,
    dest: &Path,
    max_bytes: u64,
    max_apks: usize,
) -> Result<Vec<PathBuf>, ExtractError> {
    let Ok(mut zip) = zip::ZipArchive::new(std::fs::File::open(file)?) else {
        return Err(ExtractError::Unreadable);
    };
    // Sin restos de una instalación anterior del mismo nombre.
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    std::fs::create_dir_all(dest)?;
    let result = extract_entries(&mut zip, dest, max_bytes, max_apks);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(dest);
    }
    result
}

fn extract_entries(
    zip: &mut zip::ZipArchive<std::fs::File>,
    dest: &Path,
    max_bytes: u64,
    max_apks: usize,
) -> Result<Vec<PathBuf>, ExtractError> {
    let mut out = BTreeSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index(i) else {
            return Err(ExtractError::Unreadable);
        };
        let name = entry.name().to_string();
        if entry.is_dir() || name.contains('/') || name.contains('\\') {
            continue;
        }
        if !name.to_lowercase().ends_with(".apk") {
            continue;
        }
        if out.len() >= max_apks {
            return Err(ExtractError::TooBig);
        }
        // Se lee como mucho lo que queda de tope más uno: lo que declare el ZIP no manda.
        let room = max_bytes - total;
        let mut limited = entry.take(room + 1);
        let path = dest.join(safe_component(&name));
        let mut f = std::fs::File::create(&path)?;
        let n = io::copy(&mut limited, &mut f).map_err(|_| ExtractError::Unreadable)?;
        if n > room {
            return Err(ExtractError::TooBig);
        }
        total += n;
        out.insert(path);
    }
    Ok(out.into_iter().collect())
}

fn third_party(adb: &Adb) -> Result<BTreeSet<String>, AdbError> {
    adb.shell_read(&["pm", "list", "packages", "-3"])
        .map(|o| parse_package_list(&o))
}

/// Instala un archivo que el usuario ha arrastrado. Devuelve el paquete nuevo, si se detecta
/// comparando las apps de terceros antes y después. Si se mandó algo al móvil, después se
/// comprueba (una alerta roja queda en el historial).
pub fn install_dropped(
    adb: &Adb,
    journal: &mut Journal,
    session: &str,
    check: &InstallCheck,
    file: &Path,
    work: &Path,
) -> io::Result<DroppedOutcome> {
    let no_write = |package, result| DroppedOutcome {
        package,
        result,
        stopped: None,
        last_postcheck: None,
        batch: None,
    };
    let failed = |m: &str| Ok(no_write(None, InstallResult::Failed(m.to_string())));
    let lost_now = || {
        Ok(DroppedOutcome {
            package: None,
            result: lost(),
            stopped: Some(StopReason::DeviceLost),
            last_postcheck: None,
            batch: None,
        })
    };
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let files = match ext.as_str() {
        "apk" => vec![file.to_path_buf()],
        "apkm" | "apks" => {
            let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned());
            let dest = work
                .join("dropped")
                .join(safe_component(stem.as_deref().unwrap_or("archivo")));
            match extract_splits(file, &dest) {
                Err(ExtractError::Io(e)) => return Err(e),
                Err(ExtractError::Unreadable) => return failed(UNREADABLE_ES),
                Err(ExtractError::TooBig) => return failed(TOO_BIG_ES),
                Ok(f) if f.is_empty() => {
                    return failed("Este archivo no contiene ningún APK que instalar.")
                }
                Ok(f) => f,
            }
        }
        _ => return failed("Solo se pueden instalar archivos .apk, .apkm o .apks."),
    };
    let Some(baseline) = crash_baseline(adb) else {
        return lost_now();
    };
    let before = match third_party(adb) {
        Ok(b) => b,
        Err(AdbError::DeviceLost(_)) => return lost_now(),
        Err(e) => return failed(&e.to_string()),
    };
    // No hay paquete esperado que comprobar: se fía del mensaje del móvil y de lo que aparezca.
    let result = match try_install(adb, &files) {
        Ok(Some(out)) => match judge(&out) {
            Verdict::Success => InstallResult::Installed,
            Verdict::UserRestricted => InstallResult::UserRestricted,
            Verdict::Downgrade => InstallResult::AlreadyInstalled,
            Verdict::Failure(m) => InstallResult::Failed(m),
        },
        Ok(None) => InstallResult::NotConfirmedOnPhone,
        Err(AdbError::DeviceLost(_)) => return lost_now(),
        Err(e) => InstallResult::Failed(e.to_string()),
    };
    // Un archivo es un lote: se comprueba el móvil después de mandarlo, haya salido como haya
    // salido.
    let alert_batch = journal.next_batch();
    let mut package = None;
    let mut result = result;
    if result == InstallResult::Installed {
        match third_party(adb) {
            Ok(after) => {
                package = after.difference(&before).next().cloned();
                if let Some(p) = &package {
                    record(journal, session, check, alert_batch, p, "archivo", None)?;
                }
            }
            Err(AdbError::DeviceLost(_)) => return lost_now(),
            // Lo mandado ya llegó al móvil: sin saber qué paquete es, se comprueba igual.
            Err(e) => result = InstallResult::Failed(e.to_string()),
        }
    }
    let (pc, stopped) = check_batch(
        adb,
        check.profile,
        check.original,
        &baseline,
        journal,
        alert_batch,
    );
    Ok(DroppedOutcome {
        package,
        last_postcheck: (stopped != Some(StopReason::DeviceLost)).then_some(pc),
        result,
        batch: matches!(stopped, Some(StopReason::RedAlert(_))).then_some(alert_batch),
        stopped,
    })
}

/// Abre la ficha de la app en Play Store del móvil (no cambia nada en él). Solo apps del
/// catálogo (Google o recomendadas tras activar los servicios de Google).
pub fn open_in_play_store(
    adb: &Adb,
    catalog: &Catalog,
    current: &Snapshot,
    package: &str,
) -> Result<(), String> {
    let known = catalog.google.iter().any(|a| a.package == package)
        || catalog.play_after_gms.iter().any(|a| a.package == package);
    if !known {
        return Err(format!("{package} no está en el catálogo de apps."));
    }
    let usable =
        |p: &str| current.packages.all.contains(p) && !current.packages.disabled.contains(p);
    if !usable(GMS) {
        return Err("Activa primero «Gestión de servicios básicos de Google»".into());
    }
    if !usable(PLAY_STORE) {
        return Err("Falta Play Store: instálala desde la V-Appstore".into());
    }
    let cmd = WriteCommand::OpenMarket {
        package: package.to_string(),
    };
    match adb.shell_write(&cmd) {
        Ok(out) if Adb::am_start_ok(&out) => Ok(()),
        Ok(out) => Err(format!(
            "No se pudo abrir Play Store en el móvil: {}",
            crate::debloat::detail_of(&[out.stdout, out.stderr])
        )),
        Err(AdbError::DeviceLost(_)) => {
            Err("Se perdió la conexión con el móvil. Vuelve a conectarlo y repite.".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// ¿Está el paquete instalado ahora mismo en el móvil? (para el sondeo tras abrir Play Store)
pub fn installed_now(adb: &Adb, package: &str) -> Result<bool, AdbError> {
    Ok(adb.package_state(package)?.installed)
}

/// Un Gboard que se puede poner como teclado predeterminado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyboardChoice {
    pub id: String,
    pub label: String,
    pub official: bool,
    pub is_default: bool,
}

/// Los Gboard que hay en el móvil (`ime list -a -s`): el oficial y los modificados cuyo paquete
/// termina igual. Se ignoran los de un paquete desactivado, que no se podrían activar.
pub fn keyboard_choices(adb: &Adb) -> Result<Vec<KeyboardChoice>, AdbError> {
    let listed = adb.shell_read(&["ime", "list", "-a", "-s"])?;
    let default = match read_setting(adb, Namespace::Secure, "default_input_method")? {
        SettingValue::Value(v) => Some(v),
        SettingValue::Absent => None,
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for id in listed.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some((pkg, _)) = id.split_once('/') else {
            continue;
        };
        if !pkg.ends_with(GBOARD_SUFFIX) || !seen.insert(id.to_string()) {
            continue;
        }
        let st = adb.package_state(pkg)?;
        if !st.installed || st.disabled {
            continue;
        }
        let official = pkg == GBOARD_SUFFIX;
        out.push(KeyboardChoice {
            id: id.to_string(),
            label: if official {
                "Gboard (oficial de Google)".to_string()
            } else {
                format!("Gboard modificado ({pkg})")
            },
            official,
            is_default: default.as_deref() == Some(id),
        });
    }
    Ok(out)
}

/// Activa el teclado y lo pone como predeterminado (con historial y verificador). Después
/// comprueba que el móvil lo usa; si no, el resultado del segundo ajuste es `Failed`.
pub fn set_keyboard(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    id: &str,
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<TweakOutcome> {
    let enable = Tweak::EnableIme { id: id.to_string() };
    let set = Tweak::DefaultIme { id: id.to_string() };
    let mut outcome = apply_tweaks(
        adb,
        ctx,
        journal,
        session,
        StepId::InstallApps,
        &[enable, set.clone()],
        progress,
    )?;
    if outcome.stopped.is_some() {
        return Ok(outcome);
    }
    let Some(slot) = outcome.results.iter_mut().find(|(t, _)| *t == set) else {
        return Ok(outcome);
    };
    if matches!(slot.1, TweakResult::Applied | TweakResult::AlreadyDone) {
        let now = read_setting(adb, Namespace::Secure, "default_input_method");
        if !matches!(&now, Ok(SettingValue::Value(v)) if v == id) {
            slot.1 = TweakResult::Failed(
                "El móvil no ha puesto ese teclado como predeterminado.".to_string(),
            );
        }
    }
    Ok(outcome)
}

/// ¿Se puede pasar al paso siguiente? InstallerX Revived y Shevery instalados (o marcados a mano
/// por el usuario: `marked` son sus paquetes) y, si en este paso se eligió Gboard, que sea el
/// teclado predeterminado.
pub fn install_gate(
    adb: &Adb,
    catalog: &Catalog,
    keyboard_chosen: bool,
    marked: &BTreeSet<String>,
) -> Result<Gate, AdbError> {
    let mut reasons = Vec::new();
    for (pkg, name) in [(INSTALLERX, "InstallerX Revived"), (SHEVERY, "Shevery")] {
        // En un móvil global sin perfil son opcionales: el paso 5 no hace falta.
        let required = catalog
            .github
            .iter()
            .any(|a| a.package == pkg && a.priority == 1);
        if required && !marked.contains(pkg) && !adb.package_state(pkg)?.installed {
            reasons.push(format!("Falta {name}: instálala en este paso."));
        }
    }
    if keyboard_chosen {
        let default = read_setting(adb, Namespace::Secure, "default_input_method")?;
        let is_gboard = matches!(&default, SettingValue::Value(v) if is_gboard_ime(v));
        if !is_gboard {
            reasons.push("Gboard no es todavía el teclado predeterminado.".to_string());
        }
    }
    Ok(Gate {
        open: reasons.is_empty(),
        reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::PackageState;
    use crate::catalog::parse_catalog;
    use crate::http::{FakeHttp, HttpError};
    use crate::runner::CommandOutput;
    use crate::session::SessionStore;
    use crate::test_support::{
        devices_ready, fixture_runner, fx, key, vivo_profile, x500_snapshot, PhoneSim, SERIAL,
    };
    use crate::tweaks::TweakState;
    use sha2::Digest;
    use std::io::Write;
    use zip::unstable::write::FileOptionsExt;

    fn vivo_catalog() -> Catalog {
        parse_catalog(&vivo_profile().apps).unwrap()
    }

    const SOLCUBE: &str = "com.herrkaizer.solcube";
    const PLUCK: &str = "com.thebuildshelf.pluck";

    fn api(repo: &str) -> String {
        format!("https://api.github.com/repos/{repo}/releases/latest")
    }

    fn asset_url(repo: &str, name: &str) -> String {
        format!("https://github.com/{repo}/releases/download/v1/{name}")
    }

    fn fake_apk() -> Vec<u8> {
        let mut v = vec![0u8; 150 * 1024];
        v[..4].copy_from_slice(&[b'P', b'K', 3, 4]);
        v
    }

    fn fake_apk_digest() -> String {
        format!("sha256:{}", hex::encode(sha2::Sha256::digest(fake_apk())))
    }

    /// Un repo con una sola versión `v1` y un único APK.
    fn with_release(h: FakeHttp, repo: &str, name: &str) -> FakeHttp {
        let body = serde_json::json!({"tag_name": "v1", "assets": [
            {"name": name, "browser_download_url": asset_url(repo, name), "size": 150 * 1024,
             "digest": fake_apk_digest()}]})
        .to_string();
        h.text(&api(repo), &body)
            .bytes(&asset_url(repo, name), fake_apk())
    }

    struct Env {
        catalog: Catalog,
        profile: crate::profiles::Profile,
        snapshot: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        dir: tempfile::TempDir,
    }

    impl Env {
        fn new() -> Env {
            let base = fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            let snapshot = x500_snapshot();
            let profile = vivo_profile();
            let catalog = parse_catalog(&profile.apps).unwrap();
            let sim = PhoneSim::new(base, SERIAL, &snapshot.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                catalog,
                profile,
                snapshot,
                sim,
                store: SessionStore::new(dir.path().join("sessions")),
                dir,
            }
        }

        fn adb(&self) -> Adb<'_> {
            Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string())
        }

        fn cache(&self) -> PathBuf {
            self.dir.path().join("apks")
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        fn github(
            &self,
            http: &FakeHttp,
            journal: &mut Journal,
            ids: &[&str],
        ) -> Vec<(String, InstallResult)> {
            self.github_outcome(http, journal, ids).results
        }

        fn check(&self) -> InstallCheck<'_> {
            InstallCheck {
                profile: &self.profile,
                original: &self.snapshot,
            }
        }

        fn github_outcome(
            &self,
            http: &FakeHttp,
            journal: &mut Journal,
            ids: &[&str],
        ) -> InstallOutcome {
            let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
            install_github(
                &self.adb(),
                http,
                &self.cache(),
                journal,
                "20261214-170000",
                &self.catalog,
                &self.check(),
                &ids,
                &mut |_| {},
            )
            .unwrap()
        }

        fn dropped(&self, journal: &mut Journal, file: &Path, work: &Path) -> DroppedOutcome {
            install_dropped(
                &self.adb(),
                journal,
                "20261214-170000",
                &self.check(),
                file,
                work,
            )
            .unwrap()
        }

        fn postchecks(&self) -> usize {
            self.sim
                .calls()
                .iter()
                .filter(|c| c.contains("pidof com.android.systemui"))
                .count()
        }
    }

    fn row<'a>(plan: &'a InstallPlan, id: &str) -> Option<&'a AppRow> {
        plan.rows.iter().find(|r| r.id == id)
    }

    fn shevery_http() -> FakeHttp {
        with_release(
            FakeHttp::new(),
            "HmnDev-Tech/shevery",
            "shevery-release.apk",
        )
    }

    fn solcube_http() -> FakeHttp {
        with_release(FakeHttp::new(), "HerrKaizer/SolCube", "SolCube.apk")
    }

    fn timed_out() -> CommandOutput {
        let mut t = CommandOutput::ok("");
        t.timed_out = true;
        t.exit_code = None;
        t
    }

    #[test]
    fn novato_preselects_priority_1_and_2_locked() {
        let env = Env::new();
        let plan = plan_install(&env.catalog, &env.snapshot, Level::Novato);
        for id in ["shevery", "installerx_revived", "canta"] {
            let r = row(&plan, id).unwrap();
            assert_eq!(r.status, AppStatus::Installed, "{id}");
            assert!(!r.preselected, "{id}");
        }
        let sol = row(&plan, "solcube").unwrap();
        assert_eq!(sol.status, AppStatus::Missing);
        assert_eq!(sol.source, AppSource::Github);
        assert_eq!(sol.packages, [SOLCUBE]);
        assert!(sol.preselected && sol.locked);
        let pluck = row(&plan, "pluck").unwrap();
        assert_eq!(pluck.priority, 3);
        assert!(!pluck.preselected);
        // Las opcionales no aparecen en Novato ni en Intermedio con nivel Avanzado.
        assert!(!plan.rows.iter().any(|r| r.id.contains("callvault")));
        assert!(plan.rows.iter().all(|r| r.source != AppSource::Optional));
        // Intermedio las ve (ShizuCallRecorder), CallVault no; nada queda bloqueado.
        let mid = plan_install(&env.catalog, &env.snapshot, Level::Intermedio);
        assert!(row(&mid, "shizucallrecorder").is_some());
        assert!(!mid.rows.iter().any(|r| r.id.contains("callvault")));
        assert!(mid.rows.iter().all(|r| !r.locked));
        assert!(row(&mid, "solcube").unwrap().preselected);
        let adv = plan_install(&env.catalog, &env.snapshot, Level::Avanzado);
        let cv = adv
            .rows
            .iter()
            .find(|r| r.id.contains("callvault"))
            .unwrap();
        assert_eq!(cv.source, AppSource::Optional);
        assert!(!cv.preselected);
        assert!(cv.warning.is_some());
        let sc = row(&adv, "shizucallrecorder").unwrap();
        assert!(sc.warning.is_some());
        assert_ne!(sc.warning, cv.warning);
    }

    #[test]
    fn plan_reports_disabled_and_gms() {
        let mut env = Env::new();
        env.snapshot
            .packages
            .disabled
            .insert("io.github.samolego.canta".into());
        env.snapshot.packages.all.remove("com.google.android.gms");
        let plan = plan_install(&env.catalog, &env.snapshot, Level::Novato);
        assert_eq!(row(&plan, "canta").unwrap().status, AppStatus::Disabled);
        assert!(!plan.gms_enabled);
        env.snapshot
            .packages
            .all
            .insert("com.google.android.gms".into());
        // En el Vivo real los servicios de Google vienen desactivados.
        env.snapshot
            .packages
            .disabled
            .remove("com.google.android.gms");
        assert!(plan_install(&env.catalog, &env.snapshot, Level::Novato).gms_enabled);
        env.snapshot
            .packages
            .disabled
            .insert("com.google.android.gms".into());
        assert!(!plan_install(&env.catalog, &env.snapshot, Level::Novato).gms_enabled);
    }

    #[test]
    fn installs_and_journals() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[SOLCUBE]);
        let mut journal = env.journal();
        let out = env.github(&solcube_http(), &mut journal, &["solcube"]);
        assert_eq!(out, [("solcube".to_string(), InstallResult::Installed)]);
        let apk = env.cache().join("solcube").join("v1").join("SolCube.apk");
        assert_eq!(env.sim.writes(), [format!("install -r {}", apk.display())]);
        let installs = journal.installs();
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].package, SOLCUBE);
        assert_eq!(installs[0].source, "github:HerrKaizer/SolCube");
        assert_eq!(installs[0].version.as_deref(), Some("v1"));
        assert_eq!(installs[0].session, "20261214-170000");
    }

    const MICTS: &str = "com.parallelc.micts";
    const VISTRIGGER: &str = "com.parallelc.vistrigger";

    /// La versión de MiCTS trae dos APK de dos apps distintas.
    fn micts_http() -> FakeHttp {
        let repo = "parallelcc/MiCTS";
        let names = ["MiCTS_v1.apk", "VISTrigger_v1.apk"];
        let assets: Vec<_> = names
            .iter()
            .map(|n| serde_json::json!({"name": n, "browser_download_url": asset_url(repo, n), "size": 150 * 1024, "digest": fake_apk_digest()}))
            .collect();
        let body = serde_json::json!({"tag_name": "v1", "assets": assets}).to_string();
        names
            .iter()
            .fold(FakeHttp::new().text(&api(repo), &body), |h, n| {
                h.bytes(&asset_url(repo, n), fake_apk())
            })
    }

    #[test]
    fn two_apps_of_one_release_are_installed_one_by_one() {
        let env = Env::new();
        // Cada APK es una app distinta: `install-multiple` (divisiones de UNA app) lo rechaza.
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[MICTS]);
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[VISTRIGGER]);
        let mut journal = env.journal();
        let out = env.github(&micts_http(), &mut journal, &["micts_and_vistrigger"]);
        assert_eq!(out[0].1, InstallResult::Installed);
        let dir = env.cache().join("micts_and_vistrigger").join("v1");
        assert_eq!(
            env.sim.writes(),
            [
                format!("install -r {}", dir.join("MiCTS_v1.apk").display()),
                format!("install -r {}", dir.join("VISTrigger_v1.apk").display()),
            ]
        );
        let mut journaled: Vec<_> = journal.installs().into_iter().map(|i| i.package).collect();
        journaled.sort();
        assert_eq!(journaled, [MICTS, VISTRIGGER]);
    }

    #[test]
    fn one_of_two_apps_failing_fails_the_row_but_journals_the_one_that_arrived() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[MICTS]);
        env.sim.queue_install(
            CommandOutput::fail(1, "Failure [INSTALL_FAILED_INVALID_APK]\n"),
            &[],
        );
        let mut journal = env.journal();
        let out = env.github(&micts_http(), &mut journal, &["micts_and_vistrigger"]);
        assert!(
            matches!(&out[0].1, InstallResult::Failed(m) if m.contains("INVALID_APK")),
            "{:?}",
            out[0].1
        );
        assert_eq!(env.sim.writes().len(), 2);
        // MiCTS sí llegó al móvil y es de Globbie: «Restaurar todo» debe poder quitarla.
        let journaled: Vec<_> = journal.installs().into_iter().map(|i| i.package).collect();
        assert_eq!(journaled, [MICTS]);
    }

    fn pr(o: DroppedOutcome) -> (Option<String>, InstallResult) {
        (o.package, o.result)
    }

    #[test]
    fn installs_are_checked_after_each_batch_of_eight_and_at_the_end() {
        let env = Env::new();
        let mut journal = env.journal();
        // Nueve instalaciones (la misma app nueve veces): dos lotes, dos post-checks.
        let out = env.github_outcome(&solcube_http(), &mut journal, &["solcube"; 9]);
        assert_eq!(out.results.len(), 9);
        assert_eq!(out.stopped, None);
        assert_eq!(env.postchecks(), 2);
        assert_eq!(out.last_postcheck, Some(PostCheck { problems: vec![] }));
    }

    #[test]
    fn nothing_sent_to_the_phone_needs_no_postcheck() {
        let env = Env::new();
        let http = FakeHttp::new().fail(&api("HerrKaizer/SolCube"), HttpError::Status(403));
        let out = env.github_outcome(&http, &mut env.journal(), &["solcube"]);
        assert!(matches!(out.results[0].1, InstallResult::Download(_)));
        assert_eq!((env.postchecks(), out.last_postcheck), (0, None));
    }

    #[test]
    fn a_red_alert_after_installing_stops_the_rest_and_is_journaled() {
        let env = Env::new();
        // La base de crashes sale limpia; la comprobación después del primer lote, no.
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&crate::test_support::fx_in("crash", "systemui_java.txt")),
        );
        let mut journal = env.journal();
        let out = env.github_outcome(&solcube_http(), &mut journal, &["solcube"; 9]);
        let Some(StopReason::RedAlert(pc)) = &out.stopped else {
            panic!("{:?}", out.stopped);
        };
        assert!(!pc.ok());
        // El noveno no se intenta.
        assert_eq!(out.results.len(), 8);
        assert_eq!(env.sim.writes().len(), 8);
        assert!(journal.alert_batch().is_some());
        assert!(Journal::open(&env.store, SERIAL)
            .unwrap()
            .alert_batch()
            .is_some());
    }

    #[test]
    fn an_install_only_red_alert_stays_unresolved_until_its_installs_are_restored() {
        use crate::report::{final_report, unresolved_alert};
        use crate::restore::{restore, RestoreOptions, RestoreTarget};
        let env = Env::new();
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&crate::test_support::fx_in("crash", "systemui_java.txt")),
        );
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[SOLCUBE]);
        let out = env.github_outcome(&solcube_http(), &mut env.journal(), &["solcube"]);
        assert!(
            matches!(out.stopped, Some(StopReason::RedAlert(_))),
            "{:?}",
            out.stopped
        );
        let batch = out.batch.expect("la parada dice su lote");
        // Tras cerrar y abrir la app, el historial en disco sigue diciendo que hay alerta.
        let journal = env.journal();
        assert_eq!(journal.changes().len() + journal.tweaks().len(), 0);
        assert_eq!(unresolved_alert(&journal), Some(batch));
        let report = final_report(
            &env.snapshot,
            &env.profile,
            &journal,
            Some(&PostCheck { problems: vec![] }),
            &Default::default(),
            &Default::default(),
        );
        assert_ne!(report.verdict, crate::report::Verdict::PassReadyToReboot);
        // Restaurar ese lote (sin marcar «desinstalar las apps») quita lo que instaló Globbie.
        let n = env.sim.writes().len();
        let r = restore(
            &env.adb(),
            &env.profile,
            &env.snapshot,
            &mut env.journal(),
            RestoreTarget::Batch(batch),
            RestoreOptions::default(),
        )
        .unwrap();
        assert_eq!(r.restored, [SOLCUBE]);
        assert_eq!(r.stopped, None);
        assert_eq!(
            env.sim.writes()[n..],
            [format!("pm uninstall --user 0 {SOLCUBE}")]
        );
        assert_eq!(unresolved_alert(&env.journal()), None);
    }

    #[test]
    fn restoring_everything_also_clears_an_install_only_alert() {
        use crate::report::unresolved_alert;
        use crate::restore::{restore, RestoreOptions, RestoreTarget};
        let env = Env::new();
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&crate::test_support::fx_in("crash", "systemui_java.txt")),
        );
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[SOLCUBE]);
        env.github_outcome(&solcube_http(), &mut env.journal(), &["solcube"]);
        assert!(unresolved_alert(&env.journal()).is_some());
        let r = restore(
            &env.adb(),
            &env.profile,
            &env.snapshot,
            &mut env.journal(),
            RestoreTarget::All,
            RestoreOptions::default(),
        )
        .unwrap();
        assert_eq!(r.restored, [SOLCUBE]);
        assert_eq!(unresolved_alert(&env.journal()), None);
    }

    #[test]
    fn an_app_that_was_in_the_backup_is_never_uninstalled_by_an_alert_restore() {
        use crate::report::unresolved_alert;
        let env = Env::new();
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&crate::test_support::fx_in("crash", "systemui_java.txt")),
        );
        // Shevery estaba en la copia original; el usuario la quitó y Globbie la vuelve a poner.
        const SHEVERY: &str = "com.hamondev.shevery";
        assert!(env.snapshot.packages.all.contains(SHEVERY));
        env.sim.set_state(
            SHEVERY,
            crate::adb::PackageState {
                installed: false,
                disabled: false,
            },
        );
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[SHEVERY]);
        let out = env.github_outcome(&shevery_http(), &mut env.journal(), &["shevery"]);
        assert!(matches!(out.stopped, Some(StopReason::RedAlert(_))));
        // No hay nada que Globbie deba quitar: la alerta no bloquea por esa app.
        assert_eq!(unresolved_alert(&env.journal()), None);
    }

    #[test]
    fn losing_the_phone_while_installing_is_a_stop() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::fail(1, "error: device offline\n"), &[]);
        let out = env.github_outcome(&solcube_http(), &mut env.journal(), &["solcube"; 10]);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert_eq!(env.postchecks(), 0);
        // Las del lote siguiente también salen como fallidas.
        assert_eq!(out.results.len(), 10);
        assert!(out.results.iter().all(|(_, r)| *r == lost()));
    }

    #[test]
    fn a_dropped_file_is_checked_after_installing() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &["com.example.one"]);
        let apk = env.dir.path().join("uno.apk");
        std::fs::write(&apk, b"PK\x03\x04").unwrap();
        let work = env.dir.path().join("work");
        let out = env.dropped(&mut env.journal(), &apk, &work);
        assert_eq!(out.result, InstallResult::Installed);
        assert_eq!(env.postchecks(), 1);
        assert_eq!(out.last_postcheck, Some(PostCheck { problems: vec![] }));
        assert_eq!(out.stopped, None);
        // Uno que ni se intenta no se comprueba.
        let txt = env.dir.path().join("nota.txt");
        std::fs::write(&txt, b"x").unwrap();
        let out = env.dropped(&mut env.journal(), &txt, &work);
        assert_eq!((out.last_postcheck, env.postchecks()), (None, 1));
    }

    #[test]
    fn a_dropped_file_is_still_checked_when_the_read_after_installing_fails() {
        let env = Env::new();
        // La lectura de antes sale bien (la de la copia); la de después, no.
        env.sim.base.on(
            &key("pm list packages -3"),
            CommandOutput::fail(1, "Error: cmd package falló\n"),
        );
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &["com.example.one"]);
        let apk = env.dir.path().join("uno.apk");
        std::fs::write(&apk, b"PK\x03\x04").unwrap();
        let work = env.dir.path().join("work");
        let out = env.dropped(&mut env.journal(), &apk, &work);
        assert!(
            matches!(out.result, InstallResult::Failed(_)),
            "{:?}",
            out.result
        );
        // Lo instalado ya llegó al móvil: se comprueba igual.
        assert_eq!(env.postchecks(), 1);
        assert_eq!(out.last_postcheck, Some(PostCheck { problems: vec![] }));
    }

    #[test]
    fn timeout_is_not_confirmed_and_continues() {
        let env = Env::new();
        // Primera app: nadie pulsa «Instalar» en el móvil; la segunda sí se confirma.
        env.sim.queue_install(timed_out(), &[]);
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[PLUCK]);
        let http = with_release(solcube_http(), "TheBuildShelf/pluck", "pluck.apk");
        let mut journal = env.journal();
        let out = env.github(&http, &mut journal, &["solcube", "pluck"]);
        let results: Vec<_> = out.iter().map(|(_, r)| r.clone()).collect();
        assert_eq!(
            results,
            [InstallResult::NotConfirmedOnPhone, InstallResult::Installed]
        );
        let installs = journal.installs();
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].package, PLUCK);
        assert!(InstallResult::NotConfirmedOnPhone
            .message_es()
            .contains("móvil"));
    }

    #[test]
    fn test_only_retries_with_t() {
        let env = Env::new();
        env.sim.queue_install(
            CommandOutput::fail(1, "Failure [INSTALL_FAILED_TEST_ONLY]\n"),
            &[],
        );
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[SOLCUBE]);
        let mut journal = env.journal();
        let out = env.github(&solcube_http(), &mut journal, &["solcube"]);
        assert_eq!(out[0].1, InstallResult::Installed);
        let apk = env.cache().join("solcube").join("v1").join("SolCube.apk");
        assert_eq!(
            env.sim.writes(),
            [
                format!("install -r {}", apk.display()),
                format!("install -r -t {}", apk.display())
            ]
        );
    }

    #[test]
    fn user_restricted_is_reported() {
        let env = Env::new();
        env.sim.queue_install(
            CommandOutput::fail(
                1,
                "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]\n",
            ),
            &[],
        );
        let mut journal = env.journal();
        let out = env.github(&solcube_http(), &mut journal, &["solcube"]);
        assert_eq!(out[0].1, InstallResult::UserRestricted);
        assert!(journal.installs().is_empty());
        assert!(InstallResult::UserRestricted
            .message_es()
            .contains("Instalación mediante USB"));
    }

    #[test]
    fn download_failure_skips_app() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &[PLUCK]);
        let http = with_release(FakeHttp::new(), "TheBuildShelf/pluck", "pluck.apk")
            .fail(&api("HerrKaizer/SolCube"), HttpError::Status(403));
        let mut journal = env.journal();
        let out = env.github(&http, &mut journal, &["solcube", "pluck"]);
        assert_eq!(
            out[0],
            (
                "solcube".to_string(),
                InstallResult::Download(DownloadError::RateLimited)
            )
        );
        assert_eq!(out[1].1, InstallResult::Installed);
        assert!(InstallResult::Download(DownloadError::RateLimited)
            .message_es()
            .contains("60"));
    }

    #[test]
    fn device_lost_stops_the_rest_and_unknown_id_fails() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::fail(1, "error: device offline\n"), &[]);
        let http = with_release(solcube_http(), "TheBuildShelf/pluck", "pluck.apk");
        let mut journal = env.journal();
        let out = env.github(&http, &mut journal, &["nope", "solcube", "pluck"]);
        assert!(matches!(&out[0].1, InstallResult::Failed(m) if m.contains("nope")));
        assert!(matches!(out[1].1, InstallResult::Failed(_)));
        assert!(matches!(out[2].1, InstallResult::Failed(_)));
        // Pluck ni se descargó ni se intentó.
        assert!(!http_asked(&http, "TheBuildShelf/pluck"));
        assert_eq!(env.sim.writes().len(), 1);
    }

    fn http_asked(h: &FakeHttp, repo: &str) -> bool {
        h.requests().iter().any(|r| r.contains(repo))
    }

    #[test]
    fn failure_text_is_kept_and_nothing_journaled() {
        let env = Env::new();
        env.sim.queue_install(
            CommandOutput::fail(1, "Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE]\n"),
            &[SOLCUBE],
        );
        let mut journal = env.journal();
        let out = env.github(&solcube_http(), &mut journal, &["solcube"]);
        match &out[0].1 {
            InstallResult::Failed(m) => assert!(m.contains("UPDATE_INCOMPATIBLE"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(journal.installs().is_empty());
    }

    fn make_apkm(path: &Path) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("base.apk", &b"base"[..]),
            ("split_config.arm64_v8a.apk", &b"split"[..]),
            ("info.json", &b"{}"[..]),
            ("icon.png", &b"png"[..]),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn dropped_apkm_installs_splits() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &["com.example.dropped"]);
        let file = env.dir.path().join("Mi App.apkm");
        make_apkm(&file);
        let work = env.dir.path().join("work");
        let mut journal = env.journal();
        let DroppedOutcome {
            package: pkg,
            result: res,
            ..
        } = env.dropped(&mut journal, &file, &work);
        assert_eq!(res, InstallResult::Installed);
        assert_eq!(pkg.as_deref(), Some("com.example.dropped"));
        let dir = work.join("dropped").join("Mi_App");
        assert_eq!(
            env.sim.writes(),
            [format!(
                "install-multiple -r {} {}",
                dir.join("base.apk").display(),
                dir.join("split_config.arm64_v8a.apk").display()
            )]
        );
        assert!(!dir.join("info.json").exists());
        let installs = journal.installs();
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].package, "com.example.dropped");
        assert_eq!(installs[0].source, "archivo");
    }

    #[test]
    fn dropped_single_apk_and_bad_files() {
        let env = Env::new();
        let work = env.dir.path().join("work");
        let mut journal = env.journal();
        // Un `.apk` suelto se instala tal cual.
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &["com.example.one"]);
        let apk = env.dir.path().join("uno.apk");
        std::fs::write(&apk, b"PK\x03\x04").unwrap();
        let (pkg, res) = pr(env.dropped(&mut journal, &apk, &work));
        assert_eq!(
            (pkg.as_deref(), res),
            (Some("com.example.one"), InstallResult::Installed)
        );
        assert_eq!(env.sim.writes(), [format!("install -r {}", apk.display())]);
        // Un `.apkm` que no es ZIP no se puede abrir y no se toca el móvil.
        let bad = env.dir.path().join("roto.apkm");
        std::fs::write(&bad, b"esto no es un zip").unwrap();
        let (pkg, res) = pr(env.dropped(&mut journal, &bad, &work));
        assert_eq!(pkg, None);
        assert_eq!(
            res,
            InstallResult::Failed("Este archivo no se puede abrir; descárgalo de nuevo".into())
        );
        // Otra extensión se rechaza sin tocar el móvil.
        let txt = env.dir.path().join("nota.txt");
        std::fs::write(&txt, b"x").unwrap();
        let (_, res) = pr(env.dropped(&mut journal, &txt, &work));
        assert!(matches!(res, InstallResult::Failed(_)));
        assert_eq!(env.sim.writes().len(), 1);
    }

    #[test]
    fn update_over_existing_app_is_not_journaled() {
        let env = Env::new();
        // Shevery ya estaba en el móvil: se actualiza, pero no es de Globbie.
        env.sim.queue_install(CommandOutput::ok("Success\n"), &[]);
        let http = with_release(FakeHttp::new(), "HmnDev-Tech/shevery", "shevery.apk");
        let mut journal = env.journal();
        let out = env.github(&http, &mut journal, &["shevery"]);
        assert_eq!(out[0].1, InstallResult::Installed);
        assert!(journal.installs().is_empty());
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = std::fs::File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn hostile_entries_never_leave_the_dropped_folder() {
        let env = Env::new();
        env.sim
            .queue_install(CommandOutput::ok("Success\n"), &["com.example.h"]);
        let file = env.dir.path().join("..apkm");
        write_zip(
            &file,
            &[
                ("../evil.apk", b"x"),
                ("sub/x.apk", b"x"),
                ("a\\b.apk", b"x"),
                ("/abs.apk", b"x"),
                ("base.apk", b"base"),
            ],
        );
        let work = env.dir.path().join("work");
        let mut journal = env.journal();
        let res = env.dropped(&mut journal, &file, &work).result;
        assert_eq!(res, InstallResult::Installed);
        // El nombre `..` se sanea a `_`; solo la base de la raíz se instala.
        let dir = work.join("dropped").join("_");
        assert_eq!(
            env.sim.writes(),
            [format!("install -r {}", dir.join("base.apk").display())]
        );
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["base.apk"]);
        assert!(!env.dir.path().join("evil.apk").exists());
        assert!(!work.join("evil.apk").exists());
        assert!(!work.join("dropped").join("evil.apk").exists());
        assert!(!Path::new("/abs.apk").exists());
        // Todo lo creado bajo `work` está dentro de `dropped/_`.
        let top: Vec<_> = std::fs::read_dir(work.join("dropped")).unwrap().collect();
        assert_eq!(top.len(), 1);
    }

    #[test]
    fn archive_without_apks_or_encrypted_is_rejected() {
        let env = Env::new();
        let work = env.dir.path().join("work");
        let mut journal = env.journal();
        let empty = env.dir.path().join("vacio.apks");
        write_zip(&empty, &[("info.json", b"{}"), ("sub/a.apk", b"x")]);
        let res = env.dropped(&mut journal, &empty, &work).result;
        assert_eq!(
            res,
            InstallResult::Failed("Este archivo no contiene ningún APK que instalar.".into())
        );
        // Entrada cifrada: no se puede leer.
        let enc = env.dir.path().join("cifrado.apkm");
        {
            let f = std::fs::File::create(&enc).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts =
                zip::write::SimpleFileOptions::default().with_deprecated_encryption(b"clave");
            z.start_file("base.apk", opts).unwrap();
            z.write_all(b"secreto").unwrap();
            z.finish().unwrap();
        }
        let res = env.dropped(&mut journal, &enc, &work).result;
        assert_eq!(res, InstallResult::Failed(UNREADABLE_ES.into()));
        assert!(!work.join("dropped").join("cifrado").exists());
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn extraction_caps_bytes_and_pieces_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.apkm");
        write_zip(
            &file,
            &[
                ("a.apk", &[1u8; 600]),
                ("b.apk", &[2u8; 600]),
                ("c.apk", b"c"),
            ],
        );
        let dest = dir.path().join("out");
        // Cabe todo.
        assert_eq!(
            extract_splits_limited(&file, &dest, 2000, 3).unwrap().len(),
            3
        );
        // Demasiados bytes: el tope se aplica a lo realmente extraído.
        assert!(matches!(
            extract_splits_limited(&file, &dest, 1000, 64),
            Err(ExtractError::TooBig)
        ));
        assert!(!dest.exists());
        // Demasiadas piezas.
        assert!(matches!(
            extract_splits_limited(&file, &dest, 2000, 2),
            Err(ExtractError::TooBig)
        ));
        assert!(!dest.exists());
    }

    fn google_sim() -> (PhoneSim, Snapshot) {
        let base = fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
        base.on_ok(
            &format!("adb -s {SERIAL} devices -l"),
            &devices_ready(SERIAL),
        );
        let snapshot = x500_snapshot();
        (PhoneSim::new(base, SERIAL, &snapshot.packages), snapshot)
    }

    const MARKET_CHROME: &str =
        "am start -a android.intent.action.VIEW -d market://details?id=com.android.chrome";

    #[test]
    fn gms_disabled_blocks_play_links() {
        let (sim, mut snapshot) = google_sim();
        let catalog = parse_catalog(&vivo_profile().apps).unwrap();
        let adb = Adb::new(&sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        assert!(!plan_install(&catalog, &snapshot, Level::Novato).gms_enabled);
        assert_eq!(
            open_in_play_store(&adb, &catalog, &snapshot, "com.android.chrome"),
            Err("Activa primero «Gestión de servicios básicos de Google»".to_string())
        );
        assert!(sim.writes().is_empty());
        // El usuario activa los servicios de Google en Ajustes.
        snapshot.packages.disabled.remove("com.google.android.gms");
        assert!(plan_install(&catalog, &snapshot, Level::Novato).gms_enabled);
        sim.swallow_write(MARKET_CHROME);
        open_in_play_store(&adb, &catalog, &snapshot, "com.android.chrome").unwrap();
        assert_eq!(sim.writes().last().map(String::as_str), Some(MARKET_CHROME));
        // Sin Play Store tampoco se abre.
        snapshot
            .packages
            .disabled
            .insert("com.android.vending".into());
        assert_eq!(
            open_in_play_store(&adb, &catalog, &snapshot, "com.android.chrome"),
            Err("Falta Play Store: instálala desde la V-Appstore".to_string())
        );
    }

    #[test]
    fn play_store_that_does_not_open_is_a_failure_even_with_exit_code_0() {
        let (sim, mut snapshot) = google_sim();
        let catalog = parse_catalog(&vivo_profile().apps).unwrap();
        let adb = Adb::new(&sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        snapshot.packages.disabled.remove("com.google.android.gms");
        let mut out = CommandOutput::ok("Starting: Intent { act=android.intent.action.VIEW }\n");
        out.stderr = "Error: Activity not started, unable to resolve Intent\n".into();
        sim.answer_write(MARKET_CHROME, out);
        let err = open_in_play_store(&adb, &catalog, &snapshot, "com.android.chrome").unwrap_err();
        assert!(err.contains("No se pudo abrir Play Store"), "{err}");
        assert!(err.contains("unable to resolve Intent"), "{err}");
    }

    #[test]
    fn play_link_only_for_catalog_apps() {
        let (sim, mut snapshot) = google_sim();
        let catalog = parse_catalog(&vivo_profile().apps).unwrap();
        let adb = Adb::new(&sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        snapshot.packages.disabled.remove("com.google.android.gms");
        assert!(open_in_play_store(&adb, &catalog, &snapshot, "com.example.otra").is_err());
        assert!(open_in_play_store(&adb, &catalog, &snapshot, "x;reboot").is_err());
        assert!(sim.writes().is_empty());
    }

    #[test]
    fn google_rows_are_planned() {
        let env = Env::new();
        let plan = plan_install(&env.catalog, &env.snapshot, Level::Novato);
        let chrome = row(&plan, "chrome").unwrap();
        assert_eq!(chrome.source, AppSource::Google);
        assert_eq!(chrome.status, AppStatus::Missing);
        assert!(chrome.preselected && chrome.locked);
        assert!(!row(&plan, "google_news").unwrap().preselected);
        assert!(row(&plan, "google_play_services_reference").is_none());
    }

    const OFFICIAL_IME: &str =
        "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME";
    const MODDED_IME: &str =
        "dev.jason.com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME";
    const VIVO_IME: &str = "com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService";

    #[test]
    fn keyboard_choices_lists_gboards() {
        let (sim, _) = google_sim();
        sim.base.on_ok(
            &key("ime list -a -s"),
            &format!("com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService\n{MODDED_IME}\n{OFFICIAL_IME}\n"),
        );
        sim.set_state(
            "dev.jason.com.google.android.inputmethod.latin",
            PackageState {
                installed: true,
                disabled: false,
            },
        );
        sim.set_state(
            "com.google.android.inputmethod.latin",
            PackageState {
                installed: true,
                disabled: false,
            },
        );
        let adb = Adb::new(&sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let c = keyboard_choices(&adb).unwrap();
        assert_eq!(c.len(), 2);
        let ids: Vec<_> = c.iter().map(|k| (k.id.as_str(), k.official)).collect();
        assert!(ids.contains(&(OFFICIAL_IME, true)));
        assert!(ids.contains(&(MODDED_IME, false)));
        assert!(c.iter().all(|k| !k.is_default));
        // Un Gboard cuyo paquete está desactivado no se ofrece.
        sim.set_state(
            "dev.jason.com.google.android.inputmethod.latin",
            PackageState {
                installed: true,
                disabled: true,
            },
        );
        let c = keyboard_choices(&adb).unwrap();
        assert_eq!(c.len(), 1);
        assert!(c[0].official);
    }

    #[test]
    fn set_keyboard_enables_then_sets() {
        let env = Env::new();
        env.sim.set_state(
            "com.google.android.inputmethod.latin",
            PackageState {
                installed: true,
                disabled: false,
            },
        );
        let profile = vivo_profile();
        let ctx = WriteContext {
            profile: &profile,
            current: &env.snapshot,
            original: Some(&env.snapshot),
        };
        let mut journal = env.journal();
        let out = set_keyboard(
            &env.adb(),
            &ctx,
            &mut journal,
            "20261214-170000",
            OFFICIAL_IME,
            &mut |_| {},
        )
        .unwrap();
        assert!(
            out.stopped.is_none(),
            "{:?} {:?}",
            out.stopped,
            out.last_postcheck
        );
        assert!(out
            .results
            .iter()
            .all(|(_, r)| matches!(r, TweakResult::Applied)));
        assert_eq!(
            env.sim.writes(),
            [
                format!("ime enable '{OFFICIAL_IME}'"),
                format!("ime set '{OFFICIAL_IME}'")
            ]
        );
        let t = journal.tweaks();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].original, TweakState::Ime { enabled: false });
        assert_eq!(
            t[1].original,
            TweakState::DefaultIme {
                id: Some(VIVO_IME.to_string())
            }
        );
        assert!(t.iter().all(|e| e.step == StepId::InstallApps));
    }

    #[test]
    fn set_keyboard_reports_failure_if_phone_ignores_it() {
        let env = Env::new();
        env.sim.set_state(
            "com.google.android.inputmethod.latin",
            PackageState {
                installed: true,
                disabled: false,
            },
        );
        env.sim.swallow_write(&format!("ime set '{OFFICIAL_IME}'"));
        let profile = vivo_profile();
        let ctx = WriteContext {
            profile: &profile,
            current: &env.snapshot,
            original: Some(&env.snapshot),
        };
        let mut journal = env.journal();
        let out = set_keyboard(
            &env.adb(),
            &ctx,
            &mut journal,
            "s",
            OFFICIAL_IME,
            &mut |_| {},
        )
        .unwrap();
        let set = out
            .results
            .iter()
            .find(|(t, _)| matches!(t, Tweak::DefaultIme { .. }))
            .unwrap();
        assert!(matches!(set.1, TweakResult::Failed(_)));
    }

    #[test]
    fn gate_open_on_real_vivo() {
        let env = Env::new();
        let g = install_gate(&env.adb(), &vivo_catalog(), false, &BTreeSet::new()).unwrap();
        assert!(g.open, "{:?}", g.reasons);
        // Eligió Gboard pero el teclado de siempre sigue siendo el predeterminado.
        let g = install_gate(&env.adb(), &vivo_catalog(), true, &BTreeSet::new()).unwrap();
        assert!(!g.open);
        assert_eq!(g.reasons.len(), 1);
        env.sim
            .set_setting("secure", "default_input_method", Some(OFFICIAL_IME));
        assert!(
            install_gate(&env.adb(), &vivo_catalog(), true, &BTreeSet::new())
                .unwrap()
                .open
        );
        // Si falta InstallerX o Shevery, se dice cuál.
        env.sim.set_state(
            INSTALLERX,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        let g = install_gate(&env.adb(), &vivo_catalog(), false, &BTreeSet::new()).unwrap();
        assert!(!g.open);
        assert!(g.reasons[0].contains("InstallerX"));
        // Marcada a mano por el usuario: la puerta no la vuelve a pedir.
        let marked: BTreeSet<String> = [INSTALLERX.to_string()].into();
        assert!(
            install_gate(&env.adb(), &vivo_catalog(), false, &marked)
                .unwrap()
                .open
        );
        // En un móvil global sin perfil no son obligatorias.
        let generic =
            parse_catalog(&crate::test_support::bundled_profile("generico").apps).unwrap();
        assert!(
            install_gate(&env.adb(), &generic, false, &BTreeSet::new())
                .unwrap()
                .open
        );
    }

    #[test]
    fn install_result_serializes_with_kind_and_spanish_message() {
        let v = serde_json::to_value(InstallResult::NotConfirmedOnPhone).unwrap();
        assert_eq!(v["kind"], "not_confirmed_on_phone");
        assert!(v["message"].as_str().unwrap().contains("Sin confirmar"));
        let v = serde_json::to_value(InstallResult::Download(DownloadError::RateLimited)).unwrap();
        assert_eq!(v["kind"], "download");
        assert!(v["message"].as_str().unwrap().contains("GitHub"));
        assert!(InstallResult::AlreadyInstalled.is_ok());
        assert!(!InstallResult::UserRestricted.is_ok());
    }
}
