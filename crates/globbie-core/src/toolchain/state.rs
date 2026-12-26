//! Decide si el adb del PC está al día y evita que varios servidores adb se pisen.

use std::path::{Path, PathBuf};

use crate::adb::{Adb, AdbVersion};
use crate::runner::CommandRunner;
use crate::toolchain::discover::{AdbCandidate, AdbSource};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolchainState {
    Missing,
    Outdated {
        current: AdbCandidate,
        latest: AdbVersion,
    },
    UpToDate(AdbCandidate),
    LatestUnknown(AdbCandidate),
}

/// Elige el mejor candidato (mayor versión conocida; en empate, el primero, que es el
/// de mayor prioridad según el orden de `discover`) y lo compara con `latest`.
///
/// Los candidatos sin versión conocida nunca son "el mejor" si alguno la tiene; si
/// ninguno la tiene no hay nada utilizable y el resultado es `Missing`.
/// Una `latest` 0.0.0 (índice caído) significa "desconocida": `LatestUnknown`.
pub fn evaluate(candidates: &[AdbCandidate], latest: Option<&AdbVersion>) -> ToolchainState {
    let mut best: Option<(&AdbCandidate, AdbVersion)> = None;
    for c in candidates {
        if let Some(v) = c.version {
            if best.is_none_or(|(_, bv)| v > bv) {
                best = Some((c, v));
            }
        }
    }
    let Some((cand, cur)) = best else {
        return ToolchainState::Missing;
    };
    let unknown = AdbVersion {
        major: 0,
        minor: 0,
        micro: 0,
    };
    match latest {
        None => ToolchainState::LatestUnknown(cand.clone()),
        Some(l) if *l == unknown => ToolchainState::LatestUnknown(cand.clone()),
        Some(l) if cur < *l => ToolchainState::Outdated {
            current: cand.clone(),
            latest: *l,
        },
        Some(_) => ToolchainState::UpToDate(cand.clone()),
    }
}

/// Dónde instalar la actualización: una carpeta suelta se actualiza en su sitio; todo
/// lo demás (Android Studio, `PATH`, la propia de Globbie) usa la carpeta de Globbie.
/// El adb de Android Studio nunca se toca, y un adb del `PATH` (quizá en `Program Files`)
/// tampoco.
pub fn update_target(c: &AdbCandidate, globbie_platform_tools: &Path) -> PathBuf {
    match (c.source, c.exe.parent()) {
        (AdbSource::LooseFolder, Some(dir)) => dir.to_path_buf(),
        _ => globbie_platform_tools.to_path_buf(),
    }
}

/// Detiene los servidores adb de otras versiones (errores ignorados) y arranca el elegido.
pub fn stop_foreign_servers(
    runner: &dyn CommandRunner,
    chosen: &AdbCandidate,
    all: &[AdbCandidate],
) {
    for c in all {
        if c.version != chosen.version {
            let _ = Adb::new(runner, c.exe.clone()).kill_server();
        }
    }
    let _ = Adb::new(runner, chosen.exe.clone()).start_server();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::FakeRunner;

    fn v(major: u32, minor: u32, micro: u32) -> AdbVersion {
        AdbVersion {
            major,
            minor,
            micro,
        }
    }

    fn cand(exe: &str, source: AdbSource, version: Option<AdbVersion>) -> AdbCandidate {
        AdbCandidate {
            exe: PathBuf::from(exe),
            source,
            version,
        }
    }

    #[test]
    fn evaluate_states() {
        assert_eq!(evaluate(&[], Some(&v(37, 0, 3))), ToolchainState::Missing);
        let old = cand("/a/adb", AdbSource::Globbie, Some(v(36, 0, 0)));
        assert_eq!(
            evaluate(std::slice::from_ref(&old), Some(&v(37, 0, 3))),
            ToolchainState::Outdated {
                current: old.clone(),
                latest: v(37, 0, 3)
            }
        );
        let cur = cand("/a/adb", AdbSource::Globbie, Some(v(37, 0, 3)));
        assert_eq!(
            evaluate(std::slice::from_ref(&cur), Some(&v(37, 0, 3))),
            ToolchainState::UpToDate(cur.clone())
        );
        assert_eq!(
            evaluate(std::slice::from_ref(&cur), None),
            ToolchainState::LatestUnknown(cur.clone())
        );
        // 0.0.0 = índice caído: no se compara.
        assert_eq!(
            evaluate(std::slice::from_ref(&old), Some(&v(0, 0, 0))),
            ToolchainState::LatestUnknown(old)
        );
    }

    #[test]
    fn evaluate_picks_highest_known_then_discover_order() {
        let none = cand("/n/adb", AdbSource::Globbie, None);
        let a = cand("/a/adb", AdbSource::LooseFolder, Some(v(37, 0, 3)));
        let b = cand("/b/adb", AdbSource::Path, Some(v(37, 0, 3)));
        let c = cand("/c/adb", AdbSource::AndroidStudio, Some(v(33, 0, 1)));
        assert_eq!(
            evaluate(&[none.clone(), c, a.clone(), b], Some(&v(37, 0, 3))),
            ToolchainState::UpToDate(a)
        );
        assert_eq!(
            evaluate(&[none], Some(&v(37, 0, 3))),
            ToolchainState::Missing
        );
    }

    #[test]
    fn android_studio_copy_is_never_update_target() {
        let g = Path::new("/g/Globbie/platform-tools");
        let studio = cand(
            "/u/Android/Sdk/platform-tools/adb",
            AdbSource::AndroidStudio,
            Some(v(33, 0, 1)),
        );
        let path = cand("/pf/adb/adb", AdbSource::Path, Some(v(33, 0, 1)));
        let loose = cand("/c/platform-tools/adb", AdbSource::LooseFolder, None);
        let own = cand("/g/Globbie/platform-tools/adb", AdbSource::Globbie, None);
        assert_eq!(update_target(&studio, g), g);
        assert_eq!(update_target(&path, g), g);
        assert_eq!(update_target(&own, g), g);
        assert_eq!(update_target(&loose, g), PathBuf::from("/c/platform-tools"));
    }

    #[test]
    fn stops_foreign_server_with_other_version() {
        let new = cand("/g/adb", AdbSource::Globbie, Some(v(37, 0, 3)));
        let old = cand("/path/adb", AdbSource::Path, Some(v(33, 0, 1)));
        let same = cand("/studio/adb", AdbSource::AndroidStudio, Some(v(37, 0, 3)));
        let r = FakeRunner::new();
        r.on_ok("/path/adb kill-server", "");
        r.on_ok("/g/adb start-server", "");
        stop_foreign_servers(&r, &new, &[new.clone(), old, same]);
        assert_eq!(
            r.calls(),
            vec!["/path/adb kill-server", "/g/adb start-server"]
        );
    }

    #[test]
    fn kill_errors_are_ignored_and_server_still_started() {
        let new = cand("/g/adb", AdbSource::Globbie, Some(v(37, 0, 3)));
        let old = cand("/path/adb", AdbSource::Path, Some(v(33, 0, 1)));
        let r = FakeRunner::new(); // kill-server sin respuesta → error de E/S
        r.on_ok("/g/adb start-server", "");
        stop_foreign_servers(&r, &new, &[new.clone(), old]);
        assert_eq!(r.calls().last().unwrap(), "/g/adb start-server");
    }
}
