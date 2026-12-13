//! Descarga, verifica e instala platform-tools sin permisos de administrador.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::adb::{Adb, AdbVersion};
use crate::http::{Http, HttpError};
use crate::runner::CommandRunner;
use crate::toolchain::discover::{AdbCandidate, AdbSource, ADB_EXE};
use crate::toolchain::index::{Checksum, PlatformToolsRelease};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallError {
    #[error("falló la descarga: {0}")]
    Download(HttpError),
    #[error("el tamaño descargado ({actual}) no coincide con el esperado ({expected})")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("lo descargado no es un archivo zip")]
    NotAZip,
    #[error("la suma de comprobación no coincide (esperada {expected}, obtenida {actual})")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("el zip contiene una ruta insegura: {0}")]
    UnsafeZipEntry(String),
    #[error("no se pudo extraer: {0}")]
    Extract(String),
    #[error("el adb descargado no funciona: {0}")]
    AdbDoesNotRun(String),
    #[error("la versión descargada ({actual}) no es la publicada ({expected})")]
    VersionMismatch {
        expected: AdbVersion,
        actual: AdbVersion,
    },
    #[error("error de disco: {0}")]
    Io(String),
}

const ZIP_MAGIC: &[u8; 4] = b"PK\x03\x04";

fn io_err(e: impl std::fmt::Display) -> InstallError {
    InstallError::Io(e.to_string())
}

fn hash_file<D: Digest>(path: &Path) -> Result<String, InstallError> {
    let mut f = File::open(path).map_err(io_err)?;
    let mut hasher = D::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(io_err)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn verify_checksum(path: &Path, expected: &Checksum) -> Result<(), InstallError> {
    let (want, got) = match expected {
        Checksum::Sha1(h) => (h, hash_file::<Sha1>(path)?),
        Checksum::Sha256(h) => (h, hash_file::<Sha256>(path)?),
    };
    if want.eq_ignore_ascii_case(&got) {
        Ok(())
    } else {
        Err(InstallError::ChecksumMismatch {
            expected: want.clone(),
            actual: got,
        })
    }
}

/// Extrae `zip_path` en `dest`. Antes de escribir nada comprueba todas las entradas:
/// `enclosed_name` rechaza rutas absolutas y con `..`.
fn extract(zip_path: &Path, dest: &Path) -> Result<(), InstallError> {
    let file = File::open(zip_path).map_err(io_err)?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| InstallError::Extract(e.to_string()))?;
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| InstallError::Extract(e.to_string()))?;
        if entry.enclosed_name().is_none() {
            return Err(InstallError::UnsafeZipEntry(entry.name().to_string()));
        }
    }
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| InstallError::Extract(e.to_string()))?;
        let rel = entry
            .enclosed_name()
            .ok_or_else(|| InstallError::UnsafeZipEntry(entry.name().to_string()))?;
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(io_err)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
        let mut f = File::create(&out).map_err(io_err)?;
        std::io::copy(&mut entry, &mut f).map_err(io_err)?;
    }
    Ok(())
}

/// Sustituye `target_dir` por `new_dir`, dejando lo anterior en `<target>.old`.
/// Si el segundo movimiento falla, devuelve lo anterior a su sitio.
fn swap_in(new_dir: &Path, target_dir: &Path) -> Result<(), InstallError> {
    let mut old_name = target_dir.as_os_str().to_owned();
    old_name.push(".old");
    let old = PathBuf::from(old_name);
    if old.exists() {
        std::fs::remove_dir_all(&old).map_err(io_err)?;
    }
    if let Some(parent) = target_dir.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    let had_previous = target_dir.exists();
    if had_previous {
        std::fs::rename(target_dir, &old).map_err(io_err)?;
    }
    if let Err(e) = std::fs::rename(new_dir, target_dir) {
        if had_previous {
            let _ = std::fs::rename(&old, target_dir);
        }
        return Err(io_err(e));
    }
    Ok(())
}

/// Una carpeta `...\Globbie\platform-tools` es la de Globbie; cualquier otra es una
/// carpeta suelta actualizada en su sitio.
fn source_for(target_dir: &Path) -> AdbSource {
    let parent_is_globbie = target_dir
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "Globbie");
    if parent_is_globbie {
        AdbSource::Globbie
    } else {
        AdbSource::LooseFolder
    }
}

fn install_inner(
    http: &dyn Http,
    runner: &dyn CommandRunner,
    release: &PlatformToolsRelease,
    target_dir: &Path,
    part: &Path,
    staging: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<AdbCandidate, InstallError> {
    let written = http
        .download(&release.url, part, progress)
        .map_err(InstallError::Download)?;
    if let Some(expected) = release.size {
        if expected != written {
            return Err(InstallError::SizeMismatch {
                expected,
                actual: written,
            });
        }
    }
    let mut magic = [0u8; 4];
    let is_zip = File::open(part)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && &magic == ZIP_MAGIC;
    if !is_zip {
        return Err(InstallError::NotAZip);
    }
    if let Some(c) = &release.checksum {
        verify_checksum(part, c)?;
    }
    std::fs::create_dir_all(staging).map_err(io_err)?;
    extract(part, staging)?;
    let new_dir = staging.join("platform-tools");
    let staged_exe = new_dir.join(ADB_EXE);
    if !staged_exe.is_file() {
        return Err(InstallError::Extract(format!(
            "el zip no contiene platform-tools/{ADB_EXE}"
        )));
    }
    let actual = Adb::new(runner, staged_exe)
        .version()
        .map_err(|e| InstallError::AdbDoesNotRun(e.to_string()))?;
    let unknown = AdbVersion {
        major: 0,
        minor: 0,
        micro: 0,
    };
    if release.version != unknown && release.version != actual {
        return Err(InstallError::VersionMismatch {
            expected: release.version,
            actual,
        });
    }
    swap_in(&new_dir, target_dir)?;
    Ok(AdbCandidate {
        exe: target_dir.join(ADB_EXE),
        source: source_for(target_dir),
        version: Some(actual),
    })
}

/// Descarga, verifica y instala platform-tools en `target_dir`.
///
/// Orden: descarga a `work_dir/platform-tools.zip.part`, tamaño, firma `PK`, suma de
/// comprobación, extracción segura en `work_dir/staging`, `adb version` del adb
/// extraído, coincidencia con la versión publicada (salvo 0.0.0 = desconocida) y,
/// solo entonces, intercambio de carpetas (lo anterior queda en `<target>.old`).
/// En cualquier error `target_dir` queda intacto y `staging` y `.part` se borran.
/// La fuente del candidato devuelto es `Globbie` si `target_dir` cuelga de una carpeta
/// llamada `Globbie`, y `LooseFolder` si no.
pub fn install_platform_tools(
    http: &dyn Http,
    runner: &dyn CommandRunner,
    release: &PlatformToolsRelease,
    target_dir: &Path,
    work_dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<AdbCandidate, InstallError> {
    let part = work_dir.join("platform-tools.zip.part");
    let staging = work_dir.join("staging");
    std::fs::create_dir_all(work_dir).map_err(io_err)?;
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_dir_all(&staging);
    let result = install_inner(http, runner, release, target_dir, &part, &staging, progress);
    let _ = std::fs::remove_file(&part);
    let _ = std::fs::remove_dir_all(&staging);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::FakeHttp;
    use crate::runner::FakeRunner;
    use std::io::Write;
    use std::path::PathBuf;

    const URL: &str = "https://dl.google.com/android/repository/platform-tools_r37.0.3-win.zip";
    const VERSION_OUT: &str = "Android Debug Bridge version 1.0.41\nVersion 37.0.3-14390341\n";

    fn v(major: u32, minor: u32, micro: u32) -> AdbVersion {
        AdbVersion {
            major,
            minor,
            micro,
        }
    }

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn good_zip() -> Vec<u8> {
        let adb = format!("platform-tools/{ADB_EXE}");
        make_zip(&[
            (&adb, b"adb falso"),
            ("platform-tools/source.properties", b"Pkg.Revision=37.0.3\n"),
        ])
    }

    fn release(checksum: Option<Checksum>, size: Option<u64>) -> PlatformToolsRelease {
        PlatformToolsRelease {
            version: v(37, 0, 3),
            url: URL.into(),
            size,
            checksum,
        }
    }

    fn runner_for(work: &Path, out: &str) -> FakeRunner {
        let r = FakeRunner::new();
        r.on_ok(
            &format!(
                "{} version",
                work.join("staging/platform-tools").join(ADB_EXE).display()
            ),
            out,
        );
        r
    }

    /// target con un adb antiguo ya instalado.
    fn previous_install(target: &Path) {
        std::fs::create_dir_all(target).unwrap();
        std::fs::write(target.join(ADB_EXE), "adb viejo").unwrap();
    }

    fn assert_no_leftovers(work: &Path) {
        assert!(!work.join("staging").exists(), "queda staging");
        assert!(
            !work.join("platform-tools.zip.part").exists(),
            "queda .part"
        );
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let work = d.path().join("work");
        let target = d.path().join("Globbie").join("platform-tools");
        std::fs::create_dir_all(&work).unwrap();
        (d, work, target)
    }

    #[test]
    fn installs_and_keeps_previous_as_old() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let zip = good_zip();
        let sha = hex::encode(sha2::Sha256::digest(&zip));
        let http = FakeHttp::new().bytes(URL, zip.clone());
        let r = runner_for(&work, VERSION_OUT);
        let mut prog = vec![];
        let rel = release(Some(Checksum::Sha256(sha)), Some(zip.len() as u64));
        let c = install_platform_tools(&http, &r, &rel, &target, &work, &mut |d, t| {
            prog.push((d, t))
        })
        .unwrap();
        assert_eq!(c.exe, target.join(ADB_EXE));
        assert_eq!(c.source, AdbSource::Globbie);
        assert_eq!(c.version, Some(v(37, 0, 3)));
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb falso");
        assert!(target.join("source.properties").exists());
        let old = target.with_file_name("platform-tools.old");
        assert_eq!(std::fs::read(old.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert!(!prog.is_empty());
        assert_no_leftovers(&work);
    }

    #[test]
    fn sha1_checksum_is_accepted() {
        let (_d, work, target) = setup();
        let zip = good_zip();
        let sha = hex::encode(sha1::Sha1::digest(&zip));
        let http = FakeHttp::new().bytes(URL, zip);
        let r = runner_for(&work, VERSION_OUT);
        let rel = release(Some(Checksum::Sha1(sha)), None);
        install_platform_tools(&http, &r, &rel, &target, &work, &mut |_, _| {}).unwrap();
        assert!(target.join(ADB_EXE).exists());
    }

    #[test]
    fn html_instead_of_zip_keeps_previous() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let http = FakeHttp::new().text(URL, "<html><body>Inicia sesión en el wifi</body></html>");
        let r = FakeRunner::new();
        let err = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, InstallError::NotAZip);
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert!(!target.with_file_name("platform-tools.old").exists());
        assert_no_leftovers(&work);
    }

    #[test]
    fn truncated_download_keeps_previous() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let zip = good_zip();
        let cut = zip[..zip.len() / 2].to_vec();
        let http = FakeHttp::new().bytes(URL, cut.clone());
        let r = FakeRunner::new();
        let rel = release(None, Some(zip.len() as u64));
        let err =
            install_platform_tools(&http, &r, &rel, &target, &work, &mut |_, _| {}).unwrap_err();
        assert_eq!(
            err,
            InstallError::SizeMismatch {
                expected: zip.len() as u64,
                actual: cut.len() as u64
            }
        );
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn download_error_keeps_previous_and_cleans_part() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let http = FakeHttp::new().fail(URL, HttpError::Network("corte".into()));
        let r = FakeRunner::new();
        let err = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(
            err,
            InstallError::Download(HttpError::Network("corte".into()))
        );
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn checksum_mismatch_installs_nothing() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = runner_for(&work, VERSION_OUT);
        let rel = release(Some(Checksum::Sha256("00".repeat(32))), None);
        let err =
            install_platform_tools(&http, &r, &rel, &target, &work, &mut |_, _| {}).unwrap_err();
        assert!(matches!(err, InstallError::ChecksumMismatch { .. }));
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn zip_slip_entry_is_rejected() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let adb = format!("platform-tools/{ADB_EXE}");
        let zip = make_zip(&[(&adb, b"x"), ("../evil", b"mal")]);
        let http = FakeHttp::new().bytes(URL, zip);
        let r = runner_for(&work, VERSION_OUT);
        let err = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(err, InstallError::UnsafeZipEntry("../evil".into()));
        assert!(!work.join("evil").exists());
        assert!(!work.parent().unwrap().join("evil").exists());
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn version_mismatch_installs_nothing() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = runner_for(&work, "Version 35.0.0-1\n");
        let err = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(
            err,
            InstallError::VersionMismatch {
                expected: v(37, 0, 3),
                actual: v(35, 0, 0)
            }
        );
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn unknown_release_version_skips_equality_check() {
        let (_d, work, target) = setup();
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = runner_for(&work, "Version 35.0.0-1\n");
        let mut rel = release(None, None);
        rel.version = v(0, 0, 0);
        let c = install_platform_tools(&http, &r, &rel, &target, &work, &mut |_, _| {}).unwrap();
        assert_eq!(c.version, Some(v(35, 0, 0)));
    }

    #[test]
    fn adb_that_does_not_run_installs_nothing() {
        let (_d, work, target) = setup();
        previous_install(&target);
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = FakeRunner::new(); // sin respuesta: no se puede ejecutar
        let err = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap_err();
        assert!(matches!(err, InstallError::AdbDoesNotRun(_)));
        assert_eq!(std::fs::read(target.join(ADB_EXE)).unwrap(), b"adb viejo");
        assert_no_leftovers(&work);
    }

    #[test]
    fn installs_into_dir_with_spaces_and_accents() {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().join("José Pérez").join("Globbie");
        let target = base.join("platform-tools");
        let work = base.join("tmp work");
        std::fs::create_dir_all(&work).unwrap();
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = runner_for(&work, VERSION_OUT);
        let c = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(c.exe, target.join(ADB_EXE));
        assert!(target.join(ADB_EXE).exists());
        assert_no_leftovers(&work);
    }

    #[test]
    fn updating_a_loose_folder_in_place_reports_loose_source() {
        let d = tempfile::tempdir().unwrap();
        let work = d.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let target = d.path().join("platform-tools");
        previous_install(&target);
        let http = FakeHttp::new().bytes(URL, good_zip());
        let r = runner_for(&work, VERSION_OUT);
        let c = install_platform_tools(
            &http,
            &r,
            &release(None, None),
            &target,
            &work,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(c.source, AdbSource::LooseFolder);
    }
}
