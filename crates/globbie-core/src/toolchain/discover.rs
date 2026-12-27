//! Busca todos los adb que ya hay en el PC y su versión.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::adb::{Adb, AdbVersion};
use crate::runner::CommandRunner;

#[cfg(windows)]
pub const ADB_EXE: &str = "adb.exe";
#[cfg(not(windows))]
pub const ADB_EXE: &str = "adb";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdbSource {
    Globbie,
    LooseFolder,
    AndroidStudio,
    Path,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdbCandidate {
    pub exe: PathBuf,
    pub source: AdbSource,
    pub version: Option<AdbVersion>,
}

#[derive(Debug, Clone)]
pub struct DiscoverEnv {
    pub path_var: Option<OsString>,
    pub local_app_data: PathBuf,
    pub globbie_root: PathBuf,
    pub system_drive: PathBuf,
}

impl DiscoverEnv {
    pub fn from_system() -> Self {
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                    .join(".local")
                    .join("share")
            });
        let system_drive = if cfg!(windows) {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
            PathBuf::from(format!("{drive}\\"))
        } else {
            PathBuf::from("/")
        };
        Self {
            path_var: std::env::var_os("PATH"),
            globbie_root: local_app_data.join("Globbie"),
            local_app_data,
            system_drive,
        }
    }

    fn sdk_root(&self) -> PathBuf {
        self.local_app_data.join("Android").join("Sdk")
    }
}

fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// `path` está dentro de `root` (ambos ya canonicalizados); sin distinguir mayúsculas en Windows.
fn is_inside(path: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(path).starts_with(lower(root))
    } else {
        path.starts_with(root)
    }
}

pub fn discover(env: &DiscoverEnv, runner: &dyn CommandRunner) -> Vec<AdbCandidate> {
    let sdk_pt = env.sdk_root().join("platform-tools");
    let mut dirs: Vec<(PathBuf, Option<AdbSource>)> = vec![
        (
            env.globbie_root.join("platform-tools"),
            Some(AdbSource::Globbie),
        ),
        (
            env.system_drive.join("platform-tools"),
            Some(AdbSource::LooseFolder),
        ),
        (sdk_pt, Some(AdbSource::AndroidStudio)),
    ];
    if let Some(path_var) = &env.path_var {
        for dir in std::env::split_paths(path_var) {
            if !dir.as_os_str().is_empty() {
                dirs.push((dir, None));
            }
        }
    }

    let globbie_canon = canon(&env.globbie_root);
    let sdk_canon = canon(&env.sdk_root());
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut found = Vec::new();
    for (dir, fixed) in dirs {
        let exe = dir.join(ADB_EXE);
        if !exe.is_file() {
            continue;
        }
        let key = canon(&exe);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        let source = fixed.unwrap_or_else(|| {
            if is_inside(&key, &globbie_canon) {
                AdbSource::Globbie
            } else if is_inside(&key, &sdk_canon) {
                AdbSource::AndroidStudio
            } else {
                AdbSource::Path
            }
        });
        let version = Adb::new(runner, exe.clone()).version().ok();
        found.push(AdbCandidate {
            exe,
            source,
            version,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{CommandOutput, FakeRunner};
    use std::fs;
    use tempfile::TempDir;

    struct Fixture {
        _tmp: TempDir,
        env: DiscoverEnv,
        globbie: PathBuf,
        loose: PathBuf,
        studio: PathBuf,
        path_dir: PathBuf,
    }

    fn touch(dir: &Path) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let exe = dir.join(ADB_EXE);
        fs::write(&exe, b"").unwrap();
        exe
    }

    fn version_out(v: &str) -> String {
        format!("Android Debug Bridge version 1.0.41\nVersion {v}-14567890\n")
    }

    fn fixture(create: bool) -> Fixture {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let local = root.join("Local");
        let globbie_root = local.join("Globbie");
        let drive = root.join("drive");
        let path_dir = root.join("tutorial").join("bin");
        let (g, l, s, p) = (
            globbie_root.join("platform-tools"),
            drive.join("platform-tools"),
            local.join("Android").join("Sdk").join("platform-tools"),
            path_dir.clone(),
        );
        fs::create_dir_all(&local).unwrap();
        fs::create_dir_all(&drive).unwrap();
        let (g, l, s, p) = if create {
            (touch(&g), touch(&l), touch(&s), touch(&p))
        } else {
            (
                g.join(ADB_EXE),
                l.join(ADB_EXE),
                s.join(ADB_EXE),
                p.join(ADB_EXE),
            )
        };
        let env = DiscoverEnv {
            path_var: Some(std::env::join_paths([path_dir.clone()]).unwrap()),
            local_app_data: local,
            globbie_root,
            system_drive: drive,
        };
        Fixture {
            _tmp: tmp,
            env,
            globbie: g,
            loose: l,
            studio: s,
            path_dir: p,
        }
    }

    fn reg(r: &FakeRunner, exe: &Path, v: &str) {
        r.on_ok(&format!("{} version", exe.display()), &version_out(v));
    }

    #[test]
    fn finds_all_sources_in_order() {
        let f = fixture(true);
        let r = FakeRunner::new();
        reg(&r, &f.globbie, "37.0.3");
        reg(&r, &f.loose, "35.0.2");
        reg(&r, &f.studio, "36.0.0");
        reg(&r, &f.path_dir, "29.0.6");
        let found = discover(&f.env, &r);
        let sources: Vec<_> = found.iter().map(|c| c.source).collect();
        assert_eq!(
            sources,
            [
                AdbSource::Globbie,
                AdbSource::LooseFolder,
                AdbSource::AndroidStudio,
                AdbSource::Path
            ]
        );
        assert_eq!(found[0].exe, f.globbie);
        assert_eq!(
            found[3].version,
            Some(AdbVersion {
                major: 29,
                minor: 0,
                micro: 6
            })
        );
        assert_eq!(found[0].version.unwrap().to_string(), "37.0.3");
    }

    #[test]
    fn path_entry_inside_sdk_is_android_studio_and_not_duplicated() {
        let f = fixture(true);
        let extra = f
            .env
            .local_app_data
            .join("Android")
            .join("Sdk")
            .join("extra");
        let extra_exe = touch(&extra);
        let entries = vec![f.studio.parent().unwrap().to_path_buf(), extra.clone()];
        let env = DiscoverEnv {
            path_var: Some(std::env::join_paths(entries).unwrap()),
            ..f.env.clone()
        };
        let r = FakeRunner::new();
        for p in [&f.globbie, &f.loose, &f.studio, &extra_exe] {
            reg(&r, p, "36.0.0");
        }
        let found = discover(&env, &r);
        assert_eq!(found.len(), 4);
        assert_eq!(found.iter().filter(|c| c.exe == f.studio).count(), 1);
        let extra_c = found.iter().find(|c| c.exe == extra_exe).unwrap();
        assert_eq!(extra_c.source, AdbSource::AndroidStudio);
    }

    #[test]
    fn path_entry_inside_globbie_root_is_globbie() {
        let f = fixture(false);
        let other = f.env.globbie_root.join("old");
        let exe = touch(&other);
        let env = DiscoverEnv {
            path_var: Some(std::env::join_paths([other]).unwrap()),
            ..f.env.clone()
        };
        let r = FakeRunner::new();
        reg(&r, &exe, "37.0.3");
        let found = discover(&env, &r);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source, AdbSource::Globbie);
    }

    #[test]
    fn broken_adb_has_no_version() {
        let f = fixture(true);
        let r = FakeRunner::new();
        reg(&r, &f.globbie, "37.0.3");
        r.on(
            &format!("{} version", f.loose.display()),
            CommandOutput::fail(1, "boom"),
        );
        reg(&r, &f.studio, "36.0.0");
        // el del PATH no tiene respuesta: el ejecutor devuelve Err
        let found = discover(&f.env, &r);
        assert_eq!(found.len(), 4);
        assert!(found[0].version.is_some());
        assert_eq!(found[1].version, None);
        assert!(found[2].version.is_some());
        assert_eq!(found[3].version, None);
    }

    #[test]
    fn nothing_found_is_empty() {
        let f = fixture(false);
        let r = FakeRunner::new();
        assert!(discover(&f.env, &r).is_empty());
        assert!(r.calls().is_empty());
    }
}
