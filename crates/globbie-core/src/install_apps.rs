//! Paso 4: instalar apps. Las de GitHub se descargan (verificadas) y se instalan con `adb install`;
//! los archivos que arrastra el usuario (`.apk`, `.apkm`, `.apks`) también.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::adb::{parse_package_list, Adb, AdbError};
use crate::catalog::{AssetMode, Catalog};
use crate::downloads::{fetch_app, safe_component, DownloadError};
use crate::http::Http;
use crate::journal::{InstallEntry, Journal};
use crate::runner::CommandOutput;
use crate::session::now_rfc3339;
use crate::settings::Level;
use crate::snapshot::Snapshot;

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
/// Las de Google (`AppSource::Google`) las añade el paso de Google; aquí solo GitHub y opcionales.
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

/// Instala los archivos y, si el móvil confirma que están los `packages`, da `Installed`.
/// `Err(())` = se perdió el móvil.
fn install_files(adb: &Adb, files: &[PathBuf], packages: &[String]) -> Result<InstallResult, ()> {
    let out = match try_install(adb, files) {
        Ok(Some(out)) => out,
        Ok(None) => return Ok(InstallResult::NotConfirmedOnPhone),
        Err(AdbError::DeviceLost(_)) => return Err(()),
        Err(e) => return Ok(InstallResult::Failed(e.to_string())),
    };
    let present = match all_installed(adb, packages) {
        Ok(p) => p,
        Err(AdbError::DeviceLost(_)) => return Err(()),
        Err(e) => return Ok(InstallResult::Failed(e.to_string())),
    };
    Ok(match judge(&out) {
        Verdict::UserRestricted => InstallResult::UserRestricted,
        Verdict::Downgrade if present => InstallResult::AlreadyInstalled,
        Verdict::Downgrade => InstallResult::Failed(
            "El móvil tiene una versión más nueva y no deja poner la de Globbie.".into(),
        ),
        Verdict::Success if present => InstallResult::Installed,
        Verdict::Success => InstallResult::Failed(
            "El móvil dijo que la instalación salió bien, pero la app no aparece en él.".into(),
        ),
        Verdict::Failure(m) => InstallResult::Failed(m),
    })
}

fn record(
    journal: &mut Journal,
    session: &str,
    package: &str,
    source: &str,
    version: Option<&str>,
) -> io::Result<()> {
    let id = journal.next_id();
    journal.record_install(&InstallEntry {
        id,
        ts: now_rfc3339(),
        session: session.to_string(),
        package: package.to_string(),
        source: source.to_string(),
        version: version.map(str::to_string),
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

/// Descarga (verificada) e instala cada app. Una que falla o que nadie confirma en el móvil no
/// para a las demás; si se pierde el móvil, las que quedan salen como fallidas.
#[allow(clippy::too_many_arguments)]
pub fn install_github(
    adb: &Adb,
    http: &dyn Http,
    cache: &Path,
    journal: &mut Journal,
    session: &str,
    catalog: &Catalog,
    ids: &[String],
    progress: &mut dyn FnMut(&InstallProgress),
) -> io::Result<Vec<(String, InstallResult)>> {
    let total = ids.len();
    let mut results = Vec::new();
    let mut device_lost = false;
    for (done, id) in ids.iter().enumerate() {
        let mut report = |phase: &str, bytes: Option<(u64, Option<u64>)>| {
            progress(&InstallProgress {
                id: id.clone(),
                phase: phase.into(),
                done,
                total,
                bytes,
            })
        };
        if device_lost {
            results.push((id.clone(), lost()));
            continue;
        }
        let Some(job) = job(catalog, id) else {
            results.push((
                id.clone(),
                InstallResult::Failed(format!("«{id}» no está en el catálogo de apps.")),
            ));
            continue;
        };
        report("Descargando", None);
        let files = match fetch_app(
            http,
            cache,
            id,
            job.repo,
            job.prefer,
            job.exclude,
            job.mode,
            &mut |d, t| report("Descargando", Some((d, t))),
        ) {
            Ok(f) => f,
            Err(e) => {
                results.push((id.clone(), InstallResult::Download(e)));
                continue;
            }
        };
        report("Instalando en el móvil", None);
        let result = match install_files(adb, &files, &job.packages) {
            Ok(r) => r,
            Err(()) => {
                device_lost = true;
                lost()
            }
        };
        if result == InstallResult::Installed {
            // La carpeta de la descarga lleva la versión: `<cache>/<app>/<versión>/<apk>`.
            let tag = files
                .first()
                .and_then(|f| f.parent())
                .and_then(|d| d.file_name())
                .map(|t| t.to_string_lossy().into_owned());
            let source = format!("github:{}", job.repo);
            for p in &job.packages {
                record(journal, session, p, &source, tag.as_deref())?;
            }
        }
        results.push((id.clone(), result));
    }
    Ok(results)
}

/// Saca de un `.apkm`/`.apks` los `.apk` de la raíz (la base y sus divisiones). `None` si el
/// archivo no es un ZIP legible o está cifrado.
fn extract_splits(file: &Path, dest: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    let Ok(mut zip) = zip::ZipArchive::new(std::fs::File::open(file)?) else {
        return Ok(None);
    };
    // Sin restos de una instalación anterior del mismo nombre.
    if dest.exists() {
        std::fs::remove_dir_all(dest)?;
    }
    std::fs::create_dir_all(dest)?;
    let mut out = BTreeSet::new();
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else {
            return Ok(None);
        };
        let name = entry.name().to_string();
        if entry.is_dir() || name.contains('/') || name.contains('\\') {
            continue;
        }
        if !name.to_lowercase().ends_with(".apk") {
            continue;
        }
        let path = dest.join(safe_component(&name));
        let mut f = std::fs::File::create(&path)?;
        if io::copy(&mut entry, &mut f).is_err() {
            return Ok(None);
        }
        out.insert(path);
    }
    Ok(Some(out.into_iter().collect()))
}

fn third_party(adb: &Adb) -> Result<BTreeSet<String>, AdbError> {
    adb.shell_read(&["pm", "list", "packages", "-3"])
        .map(|o| parse_package_list(&o))
}

/// Instala un archivo que el usuario ha arrastrado. Devuelve el paquete nuevo, si se detecta
/// comparando las apps de terceros antes y después.
pub fn install_dropped(
    adb: &Adb,
    journal: &mut Journal,
    session: &str,
    file: &Path,
    work: &Path,
) -> io::Result<(Option<String>, InstallResult)> {
    let failed = |m: &str| Ok((None, InstallResult::Failed(m.to_string())));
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
            match extract_splits(file, &dest)? {
                None => return failed(UNREADABLE_ES),
                Some(f) if f.is_empty() => {
                    return failed("Este archivo no contiene ningún APK que instalar.")
                }
                Some(f) => f,
            }
        }
        _ => return failed("Solo se pueden instalar archivos .apk, .apkm o .apks."),
    };
    let before = match third_party(adb) {
        Ok(b) => b,
        Err(AdbError::DeviceLost(_)) => return Ok((None, lost())),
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
        Err(AdbError::DeviceLost(_)) => return Ok((None, lost())),
        Err(e) => InstallResult::Failed(e.to_string()),
    };
    if result != InstallResult::Installed {
        return Ok((None, result));
    }
    let after = match third_party(adb) {
        Ok(a) => a,
        Err(AdbError::DeviceLost(_)) => return Ok((None, lost())),
        Err(e) => return failed(&e.to_string()),
    };
    let package = after.difference(&before).next().cloned();
    if let Some(p) = &package {
        record(journal, session, p, "archivo", None)?;
    }
    Ok((package, result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::parse_catalog;
    use crate::http::{FakeHttp, HttpError};
    use crate::runner::CommandOutput;
    use crate::session::SessionStore;
    use crate::test_support::{
        devices_ready, fixture_runner, fx, vivo_profile, x500_snapshot, PhoneSim, SERIAL,
    };
    use std::io::Write;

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

    /// Un repo con una sola versión `v1` y un único APK.
    fn with_release(h: FakeHttp, repo: &str, name: &str) -> FakeHttp {
        let body = serde_json::json!({"tag_name": "v1", "assets": [
            {"name": name, "browser_download_url": asset_url(repo, name), "size": 150 * 1024}]})
        .to_string();
        h.text(&api(repo), &body)
            .bytes(&asset_url(repo, name), fake_apk())
    }

    struct Env {
        catalog: Catalog,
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
            let snapshot = x500_snapshot();
            let catalog = parse_catalog(&vivo_profile().apps).unwrap();
            let sim = PhoneSim::new(base, SERIAL, &snapshot.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                catalog,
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
            let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
            install_github(
                &self.adb(),
                http,
                &self.cache(),
                journal,
                "20261214-170000",
                &self.catalog,
                &ids,
                &mut |_| {},
            )
            .unwrap()
        }
    }

    fn row<'a>(plan: &'a InstallPlan, id: &str) -> Option<&'a AppRow> {
        plan.rows.iter().find(|r| r.id == id)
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
        let apk = env.cache().join("solcube/v1/SolCube.apk");
        assert_eq!(env.sim.writes(), [format!("install -r {}", apk.display())]);
        let installs = journal.installs();
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].package, SOLCUBE);
        assert_eq!(installs[0].source, "github:HerrKaizer/SolCube");
        assert_eq!(installs[0].version.as_deref(), Some("v1"));
        assert_eq!(installs[0].session, "20261214-170000");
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
        let apk = env.cache().join("solcube/v1/SolCube.apk");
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
        let (pkg, res) =
            install_dropped(&env.adb(), &mut journal, "20261214-170000", &file, &work).unwrap();
        assert_eq!(res, InstallResult::Installed);
        assert_eq!(pkg.as_deref(), Some("com.example.dropped"));
        let dir = work.join("dropped/Mi_App");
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
        let (pkg, res) = install_dropped(&env.adb(), &mut journal, "s", &apk, &work).unwrap();
        assert_eq!(
            (pkg.as_deref(), res),
            (Some("com.example.one"), InstallResult::Installed)
        );
        assert_eq!(env.sim.writes(), [format!("install -r {}", apk.display())]);
        // Un `.apkm` que no es ZIP no se puede abrir y no se toca el móvil.
        let bad = env.dir.path().join("roto.apkm");
        std::fs::write(&bad, b"esto no es un zip").unwrap();
        let (pkg, res) = install_dropped(&env.adb(), &mut journal, "s", &bad, &work).unwrap();
        assert_eq!(pkg, None);
        assert_eq!(
            res,
            InstallResult::Failed("Este archivo no se puede abrir; descárgalo de nuevo".into())
        );
        // Otra extensión se rechaza sin tocar el móvil.
        let txt = env.dir.path().join("nota.txt");
        std::fs::write(&txt, b"x").unwrap();
        let (_, res) = install_dropped(&env.adb(), &mut journal, "s", &txt, &work).unwrap();
        assert!(matches!(res, InstallResult::Failed(_)));
        assert_eq!(env.sim.writes().len(), 1);
    }
}
