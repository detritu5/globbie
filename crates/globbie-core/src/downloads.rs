//! Descargas verificadas desde GitHub Releases oficiales (sin token: 60 consultas por hora).

use crate::catalog::AssetMode;
use crate::http::{Http, HttpError};
use regex::RegexBuilder;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Un APK de verdad pesa mucho más que esto; una página de error o un archivo roto, no.
const MIN_APK_BYTES: u64 = 100 * 1024;
const ZIP_MAGIC: [u8; 4] = [b'P', b'K', 3, 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    RateLimited,
    NoRelease(String),
    NoMatchingAsset,
    NotAnApk(String),
    TooSmall(u64),
    Network(String),
}

impl DownloadError {
    pub fn message_es(&self) -> String {
        match self {
            Self::RateLimited => {
                "GitHub ha limitado las consultas (60 por hora). Espera un rato y vuelve a intentarlo."
                    .into()
            }
            Self::NoRelease(repo) => format!("No se encontró ninguna versión publicada de {repo}."),
            Self::NoMatchingAsset => {
                "La última versión no trae ningún APK que encaje con este móvil.".into()
            }
            Self::NotAnApk(name) => {
                format!("«{name}» no es un APK válido (puede ser una página de error), no se instala.")
            }
            Self::TooSmall(n) => {
                format!("El archivo descargado pesa solo {n} bytes, demasiado poco para un APK; no se instala.")
            }
            Self::Network(m) => format!("Error de red al descargar: {m}"),
        }
    }
}

fn valid_repo(repo: &str) -> bool {
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    let mut it = repo.split('/');
    match (it.next(), it.next(), it.next()) {
        (Some(a), Some(b), None) => ok(a) && ok(b) && a != ".." && b != "..",
        _ => false,
    }
}

fn download_prefix(repo: &str) -> String {
    format!("https://github.com/{repo}/releases/download/")
}

/// GitHub no distingue mayúsculas en el dueño ni en el repo, y sus enlaces usan
/// la forma canónica, que puede no coincidir con la del perfil.
fn is_repo_download(url: &str, prefix: &str) -> bool {
    url.len() >= prefix.len()
        && url.is_char_boundary(prefix.len())
        && url[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn map_http(e: HttpError) -> DownloadError {
    match e {
        HttpError::Status(403) | HttpError::Status(429) => DownloadError::RateLimited,
        other => DownloadError::Network(other.to_string()),
    }
}

/// Última versión publicada. Los assets cuyo enlace no sea de descarga del propio repo se descartan.
pub fn latest_release(http: &dyn Http, repo: &str) -> Result<Release, DownloadError> {
    if !valid_repo(repo) {
        return Err(DownloadError::NoRelease(repo.to_string()));
    }
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let body = match http.get_text(&url) {
        Ok(b) => b,
        Err(HttpError::Status(404)) => return Err(DownloadError::NoRelease(repo.to_string())),
        Err(e) => return Err(map_http(e)),
    };
    let json: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| DownloadError::Network("respuesta de GitHub no válida".into()))?;
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .ok_or_else(|| DownloadError::NoRelease(repo.to_string()))?;
    let tag = json
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| DownloadError::NoRelease(repo.to_string()))?
        .to_string();
    let prefix = download_prefix(repo);
    let assets = assets
        .iter()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.to_string();
            let url = a.get("browser_download_url")?.as_str()?.to_string();
            if !is_repo_download(&url, &prefix) {
                return None;
            }
            let size = a.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
            Some(Asset { name, url, size })
        })
        .collect();
    Ok(Release { tag, assets })
}

fn matcher(pattern: &str) -> Option<regex::Regex> {
    RegexBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .ok()
}

/// Assets `.apk` que cumplen `prefer` y no `exclude`; según el modo, el mejor o todos.
pub fn pick_assets(release: &Release, prefer: &str, exclude: &str, mode: AssetMode) -> Vec<Asset> {
    let prefer_re = if prefer.is_empty() {
        None
    } else {
        match matcher(prefer) {
            Some(r) => Some(r),
            None => return vec![],
        }
    };
    let exclude_re = if exclude.is_empty() {
        None
    } else {
        match matcher(exclude) {
            Some(r) => Some(r),
            None => return vec![],
        }
    };
    let mut picked: Vec<Asset> = release
        .assets
        .iter()
        .filter(|a| a.name.to_lowercase().ends_with(".apk"))
        .filter(|a| prefer_re.as_ref().is_none_or(|r| r.is_match(&a.name)))
        .filter(|a| exclude_re.as_ref().is_none_or(|r| !r.is_match(&a.name)))
        .cloned()
        .collect();
    match mode {
        AssetMode::AllMatchingApks => picked,
        AssetMode::SingleReleaseApk => {
            // sort_by_key es estable: a igualdad conserva el orden de GitHub.
            picked.sort_by_key(|a| {
                let n = a.name.to_lowercase();
                (!n.contains("arm64"), !n.contains("universal"))
            });
            picked.truncate(1);
            picked
        }
    }
}

/// Carpeta segura para un trozo de ruta que viene de fuera (etiqueta, nombre de archivo).
pub(crate) fn safe_component(s: &str) -> String {
    let c: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if c.is_empty() || c.chars().all(|ch| ch == '.') {
        "_".into()
    } else {
        c
    }
}

/// Comprueba que el archivo es un ZIP real y pesa más de 100 KB.
fn verify_apk(path: &Path, name: &str) -> Result<(), DownloadError> {
    let io = |e: std::io::Error| DownloadError::Network(e.to_string());
    let mut f = std::fs::File::open(path).map_err(io)?;
    let size = f.metadata().map_err(io)?.len();
    let mut magic = [0u8; 4];
    let is_zip = f.read_exact(&mut magic).is_ok() && magic == ZIP_MAGIC;
    if !is_zip {
        return Err(DownloadError::NotAnApk(name.to_string()));
    }
    if size <= MIN_APK_BYTES {
        return Err(DownloadError::TooSmall(size));
    }
    Ok(())
}

/// Descarga el APK (o APKs) de la última versión a `cache/<app_id>/<tag>/<nombre>`.
/// Reutiliza lo ya descargado y verificado; un archivo que no pasa la verificación se borra.
#[allow(clippy::too_many_arguments)]
pub fn fetch_app(
    http: &dyn Http,
    cache: &Path,
    app_id: &str,
    repo: &str,
    prefer: &str,
    exclude: &str,
    mode: AssetMode,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<Vec<PathBuf>, DownloadError> {
    let release = latest_release(http, repo)?;
    let assets = pick_assets(&release, prefer, exclude, mode);
    if assets.is_empty() {
        return Err(DownloadError::NoMatchingAsset);
    }
    let prefix = download_prefix(repo);
    let dir = cache
        .join(safe_component(app_id))
        .join(safe_component(&release.tag));
    std::fs::create_dir_all(&dir).map_err(|e| DownloadError::Network(e.to_string()))?;
    let mut out = Vec::new();
    for asset in assets {
        if !is_repo_download(&asset.url, &prefix) {
            return Err(DownloadError::NoMatchingAsset);
        }
        let dest = dir.join(safe_component(&asset.name));
        if dest.is_file() && verify_apk(&dest, &asset.name).is_ok() {
            out.push(dest);
            continue;
        }
        let part = dest.with_extension("part");
        if let Err(e) = http.download(&asset.url, &part, progress) {
            let _ = std::fs::remove_file(&part);
            return Err(map_http(e));
        }
        if let Err(e) = verify_apk(&part, &asset.name) {
            let _ = std::fs::remove_file(&part);
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        std::fs::rename(&part, &dest).map_err(|e| DownloadError::Network(e.to_string()))?;
        out.push(dest);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::FakeHttp;

    const REPO: &str = "acme/app";
    const API: &str = "https://api.github.com/repos/acme/app/releases/latest";

    fn dl(name: &str) -> String {
        format!("https://github.com/acme/app/releases/download/v1/{name}")
    }

    fn release_json(tag: &str, names: &[&str]) -> String {
        let assets: Vec<_> = names
            .iter()
            .map(|n| serde_json::json!({"name": n, "browser_download_url": dl(n), "size": 200000}))
            .collect();
        serde_json::json!({"tag_name": tag, "assets": assets}).to_string()
    }

    fn fake_zip(len: usize) -> Vec<u8> {
        let mut v = vec![0u8; len];
        v[..4].copy_from_slice(&ZIP_MAGIC);
        v
    }

    fn release(names: &[&str]) -> Release {
        Release {
            tag: "v1".into(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: n.to_string(),
                    url: dl(n),
                    size: 1,
                })
                .collect(),
        }
    }

    fn fetch(h: &FakeHttp, dir: &Path) -> Result<Vec<PathBuf>, DownloadError> {
        fetch_app(
            h,
            dir,
            "app",
            REPO,
            "",
            "debug|x86|armeabi-v7a",
            AssetMode::SingleReleaseApk,
            &mut |_, _| {},
        )
    }

    #[test]
    fn picks_arm64_over_others() {
        let r = release(&[
            "app-x86.apk",
            "app-armeabi-v7a.apk",
            "app-arm64-v8a.apk",
            "app-universal.apk",
            "app-debug.apk",
        ]);
        let p = pick_assets(&r, "", "debug|x86|armeabi-v7a", AssetMode::SingleReleaseApk);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].name, "app-arm64-v8a.apk");
    }

    #[test]
    fn universal_beats_plain_and_case_is_ignored() {
        let r = release(&["App-Plain.APK", "App-Universal.apk"]);
        let p = pick_assets(&r, "release|apk$", "DEBUG", AssetMode::SingleReleaseApk);
        assert_eq!(p[0].name, "App-Universal.apk");
    }

    #[test]
    fn micts_takes_both_apks() {
        let r = release(&["MiCTS_1.apk", "VISTrigger_1.apk", "notes.txt"]);
        let p = pick_assets(&r, "", "", AssetMode::AllMatchingApks);
        let names: Vec<_> = p.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["MiCTS_1.apk", "VISTrigger_1.apk"]);
    }

    #[test]
    fn foreign_url_is_ignored() {
        let body = serde_json::json!({"tag_name": "v1", "assets": [
            {"name": "a.apk", "browser_download_url": "https://evil.example/acme/app/releases/download/v1/a.apk", "size": 200000}
        ]})
        .to_string();
        let h = FakeHttp::new().text(API, &body);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(fetch(&h, dir.path()), Err(DownloadError::NoMatchingAsset));
        assert_eq!(h.requests(), vec![API.to_string()]);
    }

    #[test]
    fn rate_limit_and_html_and_tiny() {
        let dir = tempfile::tempdir().unwrap();
        // 403 de la API.
        let h = FakeHttp::new().fail(API, HttpError::Status(403));
        assert_eq!(fetch(&h, dir.path()), Err(DownloadError::RateLimited));
        // Página HTML grande en lugar del APK.
        let mut html = b"<!DOCTYPE html>".to_vec();
        html.resize(200 * 1024, b' ');
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a.apk"]))
            .bytes(&dl("a.apk"), html);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::NotAnApk("a.apk".into()))
        );
        assert!(!dir.path().join("app").join("v1").join("a.apk").exists());
        assert!(!dir.path().join("app").join("v1").join("a.part").exists());
        // ZIP de 2 KB.
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a.apk"]))
            .bytes(&dl("a.apk"), fake_zip(2048));
        assert_eq!(fetch(&h, dir.path()), Err(DownloadError::TooSmall(2048)));
        assert!(!dir.path().join("app").join("v1").join("a.apk").exists());
    }

    #[test]
    fn missing_release_and_assets() {
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new().fail(API, HttpError::Status(404));
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::NoRelease(REPO.into()))
        );
        let h = FakeHttp::new().text(API, r#"{"tag_name":"v1"}"#);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::NoRelease(REPO.into()))
        );
        let h = FakeHttp::new().text(API, &release_json("v1", &["notes.txt"]));
        assert_eq!(fetch(&h, dir.path()), Err(DownloadError::NoMatchingAsset));
    }

    #[test]
    fn rejects_bad_repo_without_requests() {
        let h = FakeHttp::new();
        for r in ["a", "a/b/c", "../x", "a/..", "a b/c", ""] {
            assert!(
                matches!(latest_release(&h, r), Err(DownloadError::NoRelease(_))),
                "{r}"
            );
        }
        assert!(h.requests().is_empty());
    }

    #[test]
    fn repo_casing_that_differs_from_github_still_downloads() {
        // El perfil escribe el repo con otras mayúsculas que GitHub en sus enlaces.
        let api = "https://api.github.com/repos/Acme/App/releases/latest";
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new()
            .text(api, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), fake_zip(150 * 1024));
        let got = fetch_app(
            &h,
            dir.path(),
            "app",
            "Acme/App",
            "",
            "",
            AssetMode::SingleReleaseApk,
            &mut |_, _| {},
        )
        .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(h.requests(), vec![api.to_string(), dl("a-arm64.apk")]);
    }

    #[test]
    fn downloads_and_reuses_cached_download() {
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), fake_zip(150 * 1024));
        let first = fetch(&h, dir.path()).unwrap();
        assert_eq!(
            first,
            vec![dir.path().join("app").join("v1").join("a-arm64.apk")]
        );
        assert_eq!(h.requests().len(), 2);
        let second = fetch(&h, dir.path()).unwrap();
        assert_eq!(second, first);
        // Solo se repite la consulta de la versión.
        assert_eq!(
            h.requests(),
            vec![API.to_string(), dl("a-arm64.apk"), API.to_string()]
        );
    }

    #[test]
    fn corrupt_cache_is_downloaded_again_and_tag_cannot_escape() {
        let dir = tempfile::tempdir().unwrap();
        let body = serde_json::json!({"tag_name": "../../x", "assets": [
            {"name": "a.apk", "browser_download_url": dl("a.apk"), "size": 1}]})
        .to_string();
        let h = FakeHttp::new()
            .text(API, &body)
            .bytes(&dl("a.apk"), fake_zip(150 * 1024));
        let out = fetch(&h, dir.path()).unwrap();
        assert!(out[0].starts_with(dir.path().join("app")));
        std::fs::write(&out[0], b"basura").unwrap();
        let again = fetch(&h, dir.path()).unwrap();
        assert_eq!(std::fs::metadata(&again[0]).unwrap().len(), 150 * 1024);
    }

    #[test]
    fn messages_are_spanish() {
        assert!(DownloadError::RateLimited.message_es().contains("60"));
        assert!(DownloadError::TooSmall(2048).message_es().contains("2048"));
    }
}
