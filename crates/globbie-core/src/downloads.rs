//! Descargas verificadas desde GitHub Releases oficiales (sin token: 60 consultas por hora).
//!
//! La última versión de cada repo se guarda en disco: unas horas se reutiliza sin preguntar, y
//! después se pide con `If-None-Match`. Un 304 conserva el JSON guardado (digest y tamaño
//! incluidos). El APK se sigue comprobando siempre contra esos valores.

use crate::catalog::AssetMode;
use crate::http::{Http, HttpError, TEXT_TIMEOUT};
use regex::RegexBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use time::{Duration, OffsetDateTime};

/// Un APK de verdad pesa mucho más que esto; una página de error o un archivo roto, no.
const MIN_APK_BYTES: u64 = 100 * 1024;
const ZIP_MAGIC: [u8; 4] = [b'P', b'K', 3, 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Huella que publica GitHub Releases, formato `sha256:<hex>`.
    pub digest: Option<String>,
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
    SizeMismatch {
        name: String,
        expected: u64,
        actual: u64,
    },
    /// Se cortó la descarga al pasar del tamaño anunciado.
    TooLarge {
        name: String,
        expected: u64,
    },
    DigestMismatch(String),
    MissingDigest(String),
    UnexpectedDigest(String),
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
            Self::SizeMismatch {
                name,
                expected,
                actual,
            } => format!(
                "El archivo «{name}» no tiene el tamaño que anunció GitHub ({actual} bytes en lugar de {expected}); no se instala."
            ),
            Self::TooLarge { name, expected } => format!(
                "El archivo «{name}» pesa más de lo que anunció GitHub ({expected} bytes); no se instala."
            ),
            Self::DigestMismatch(name) => format!(
                "El archivo «{name}» no coincide con la huella SHA-256 que publicó GitHub; no se instala."
            ),
            Self::MissingDigest(name) => format!(
                "GitHub no publicó la huella SHA-256 de «{name}»; sin ella no se instala."
            ),
            Self::UnexpectedDigest(name) => format!(
                "GitHub publicó una huella de «{name}» con un formato que Globbie no reconoce; no se instala."
            ),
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

fn api_latest_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases/latest")
}

/// Mientras la respuesta guardada sea más reciente, no se pregunta a GitHub.
const RELEASE_CACHE_TTL: Duration = Duration::hours(6);

/// JSON de `releases/latest` más el ETag, para reutilizarlo o pedir un 304.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ReleaseCache {
    #[serde(with = "time::serde::timestamp")]
    fetched_at: OffsetDateTime,
    etag: Option<String>,
    body: String,
}

fn release_cache_file(cache: &Path, repo: &str) -> PathBuf {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, "_"));
    cache
        .join("github-releases")
        .join(safe_component(owner))
        .join(format!("{}.json", safe_component(name)))
}

fn read_release_cache(path: &Path) -> Option<ReleaseCache> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_release_cache(path: &Path, entry: &ReleaseCache) {
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("json.part");
    let Ok(text) = serde_json::to_string(entry) else {
        return;
    };
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn cache_fresh(entry: &ReleaseCache, now: OffsetDateTime) -> bool {
    // Una fecha futura (reloj del PC cambiado) no cuenta como reciente.
    entry.fetched_at <= now && now - entry.fetched_at < RELEASE_CACHE_TTL
}

fn nonempty_etag(etag: Option<&str>) -> Option<&str> {
    etag.map(str::trim).filter(|e| !e.is_empty())
}

/// Interpreta el JSON de GitHub. El `digest` y el `size` salen de esa respuesta, no de otro sitio.
fn parse_release(repo: &str, body: &str) -> Result<Release, DownloadError> {
    let json: serde_json::Value = serde_json::from_str(body)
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
            let digest = match a.get("digest") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(s)) => Some(s.clone()),
                Some(other) => Some(other.to_string()),
            };
            Some(Asset {
                name,
                url,
                size,
                digest,
            })
        })
        .collect();
    Ok(Release { tag, assets })
}

/// Última versión publicada. Los assets cuyo enlace no sea de descarga del propio repo se descartan.
pub fn latest_release(http: &dyn Http, repo: &str) -> Result<Release, DownloadError> {
    if !valid_repo(repo) {
        return Err(DownloadError::NoRelease(repo.to_string()));
    }
    let url = api_latest_url(repo);
    let body = match http.get_text(&url) {
        Ok(b) => b,
        Err(HttpError::Status(404)) => return Err(DownloadError::NoRelease(repo.to_string())),
        Err(e) => return Err(map_http(e)),
    };
    parse_release(repo, &body)
}

/// Como [`latest_release`], reutilizando la respuesta guardada en `cache` si sigue valiendo.
///
/// Si GitHub agota el límite, una respuesta guardada solo sirve para conocer tag, digest y tamaño:
/// [`fetch_app`] sigue comprobando el APK. Sin respuesta guardada se informa del límite.
fn latest_release_cached(
    http: &dyn Http,
    cache: &Path,
    repo: &str,
    now: OffsetDateTime,
) -> Result<Release, DownloadError> {
    if !valid_repo(repo) {
        return Err(DownloadError::NoRelease(repo.to_string()));
    }
    let path = release_cache_file(cache, repo);
    let cached = read_release_cache(&path);
    if let Some(entry) = &cached {
        if cache_fresh(entry, now) {
            if let Ok(release) = parse_release(repo, &entry.body) {
                return Ok(release);
            }
        }
    }
    let url = api_latest_url(repo);
    let inm = cached
        .as_ref()
        .and_then(|c| nonempty_etag(c.etag.as_deref()));
    match http.get_conditional(&url, inm, TEXT_TIMEOUT) {
        Ok(resp) if resp.not_modified => {
            let Some(entry) = cached else {
                return Err(DownloadError::Network(
                    "GitHub respondió 304 sin una versión guardada".into(),
                ));
            };
            let release = parse_release(repo, &entry.body)?;
            write_release_cache(
                &path,
                &ReleaseCache {
                    fetched_at: now,
                    etag: resp.etag.filter(|e| !e.trim().is_empty()).or(entry.etag),
                    body: entry.body,
                },
            );
            Ok(release)
        }
        Ok(resp) => {
            let release = parse_release(repo, &resp.body)?;
            write_release_cache(
                &path,
                &ReleaseCache {
                    fetched_at: now,
                    etag: resp.etag.filter(|e| !e.trim().is_empty()),
                    body: resp.body,
                },
            );
            Ok(release)
        }
        Err(HttpError::Status(404)) => Err(DownloadError::NoRelease(repo.to_string())),
        Err(e @ (HttpError::Status(403) | HttpError::Status(429))) => {
            // Una caché caducada no se da por buena para saltarse la integridad: solo aporta
            // el JSON de GitHub. El APK se comprueba después contra ese digest y ese tamaño.
            if let Some(entry) = cached {
                if let Ok(release) = parse_release(repo, &entry.body) {
                    return Ok(release);
                }
            }
            Err(map_http(e))
        }
        Err(e) => Err(map_http(e)),
    }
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

/// SHA-256 en hex minúsculas del formato `sha256:<hex>` que publica GitHub.
/// Sin huella o con un formato distinto no se acepta el archivo: lo desconocido no es seguro.
fn expected_sha256_hex(asset: &Asset) -> Result<String, DownloadError> {
    let Some(raw) = asset
        .digest
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(DownloadError::MissingDigest(asset.name.clone()));
    };
    let Some(hex) = raw.strip_prefix("sha256:") else {
        return Err(DownloadError::UnexpectedDigest(asset.name.clone()));
    };
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(DownloadError::UnexpectedDigest(asset.name.clone()));
    }
    Ok(hex.to_ascii_lowercase())
}

fn sha256_file(path: &Path) -> Result<String, DownloadError> {
    let io = |e: std::io::Error| DownloadError::Network(e.to_string());
    let mut f = std::fs::File::open(path).map_err(io)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Comprueba que el archivo es un ZIP real, pesa más de 100 KB, coincide con el
/// tamaño anunciado y con la huella SHA-256 de GitHub.
fn verify_apk(path: &Path, asset: &Asset) -> Result<(), DownloadError> {
    let io = |e: std::io::Error| DownloadError::Network(e.to_string());
    let mut f = std::fs::File::open(path).map_err(io)?;
    let size = f.metadata().map_err(io)?.len();
    let mut magic = [0u8; 4];
    let is_zip = f.read_exact(&mut magic).is_ok() && magic == ZIP_MAGIC;
    if !is_zip {
        return Err(DownloadError::NotAnApk(asset.name.clone()));
    }
    if size <= MIN_APK_BYTES {
        return Err(DownloadError::TooSmall(size));
    }
    if size != asset.size {
        return Err(DownloadError::SizeMismatch {
            name: asset.name.clone(),
            expected: asset.size,
            actual: size,
        });
    }
    let expected = expected_sha256_hex(asset)?;
    let actual = sha256_file(path)?;
    if actual != expected {
        return Err(DownloadError::DigestMismatch(asset.name.clone()));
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
    let release = latest_release_cached(http, cache, repo, OffsetDateTime::now_utc())?;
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
        // Sin huella reconocible no se usa la caché ni se descarga.
        expected_sha256_hex(&asset)?;
        let dest = dir.join(safe_component(&asset.name));
        if dest.is_file() && verify_apk(&dest, &asset).is_ok() {
            out.push(dest);
            continue;
        }
        let part = dest.with_extension("part");
        if let Err(e) = http.download(&asset.url, &part, Some(asset.size), progress) {
            let err = match e {
                // Lo ya descargado dice si era una página de error en lugar de un APK.
                HttpError::TooLarge(_) => match verify_apk(&part, &asset) {
                    Err(e @ DownloadError::NotAnApk(_)) => e,
                    _ => DownloadError::TooLarge {
                        name: asset.name.clone(),
                        expected: asset.size,
                    },
                },
                e => map_http(e),
            };
            let _ = std::fs::remove_file(&part);
            return Err(err);
        }
        if let Err(e) = verify_apk(&part, &asset) {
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
    use crate::http::{FakeHttp, HttpError};
    use sha2::Digest;

    const REPO: &str = "acme/app";
    const API: &str = "https://api.github.com/repos/acme/app/releases/latest";

    fn dl(name: &str) -> String {
        format!("https://github.com/acme/app/releases/download/v1/{name}")
    }

    fn fake_zip(len: usize) -> Vec<u8> {
        let mut v = vec![0u8; len];
        v[..4].copy_from_slice(&ZIP_MAGIC);
        v
    }

    fn sha256_digest(bytes: &[u8]) -> String {
        format!("sha256:{}", hex::encode(sha2::Sha256::digest(bytes)))
    }

    fn apk_bytes() -> Vec<u8> {
        fake_zip(150 * 1024)
    }

    fn release_json(tag: &str, names: &[&str]) -> String {
        release_json_with(tag, names, &apk_bytes(), None)
    }

    fn release_json_with(tag: &str, names: &[&str], bytes: &[u8], digest: Option<&str>) -> String {
        let digest = digest
            .map(|d| d.to_string())
            .unwrap_or_else(|| sha256_digest(bytes));
        let assets: Vec<_> = names
            .iter()
            .map(|n| {
                serde_json::json!({
                    "name": n,
                    "browser_download_url": dl(n),
                    "size": bytes.len(),
                    "digest": digest,
                })
            })
            .collect();
        serde_json::json!({"tag_name": tag, "assets": assets}).to_string()
    }

    fn release_json_without_digest(tag: &str, names: &[&str], bytes: &[u8]) -> String {
        let assets: Vec<_> = names
            .iter()
            .map(|n| {
                serde_json::json!({
                    "name": n,
                    "browser_download_url": dl(n),
                    "size": bytes.len(),
                })
            })
            .collect();
        serde_json::json!({"tag_name": tag, "assets": assets}).to_string()
    }

    fn cached_apk(dir: &Path, name: &str) -> PathBuf {
        dir.join("app").join("v1").join(name)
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
                    digest: None,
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

    fn release_cache_path(dir: &Path) -> PathBuf {
        dir.join("github-releases").join("acme").join("app.json")
    }

    fn expire_release_cache(dir: &Path) {
        let path = release_cache_path(dir);
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        v["fetched_at"] = serde_json::json!(1_577_836_800i64);
        std::fs::write(&path, v.to_string()).unwrap();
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
    fn matching_digest_and_size_are_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), bytes);
        let got = fetch(&h, dir.path()).unwrap();
        assert_eq!(got, vec![cached_apk(dir.path(), "a-arm64.apk")]);
        assert!(got[0].is_file());
    }

    #[test]
    fn wrong_digest_is_rejected_and_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let wrong = format!("sha256:{}", "ab".repeat(32));
        let h = FakeHttp::new()
            .text(
                API,
                &release_json_with("v1", &["a.apk"], &bytes, Some(&wrong)),
            )
            .bytes(&dl("a.apk"), bytes);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::DigestMismatch("a.apk".into()))
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        assert!(!dir.path().join("app").join("v1").join("a.part").exists());
    }

    #[test]
    fn wrong_size_is_rejected_and_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let body = serde_json::json!({"tag_name": "v1", "assets": [{
            "name": "a.apk",
            "browser_download_url": dl("a.apk"),
            "size": bytes.len() as u64 + 1,
            "digest": sha256_digest(&bytes),
        }]})
        .to_string();
        let h = FakeHttp::new().text(API, &body).bytes(&dl("a.apk"), bytes);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::SizeMismatch {
                name: "a.apk".into(),
                expected: 150 * 1024 + 1,
                actual: 150 * 1024,
            })
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        assert!(!dir.path().join("app").join("v1").join("a.part").exists());
    }

    #[test]
    fn bigger_than_announced_is_cut_and_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let body = release_json_with("v1", &["a.apk"], &bytes, Some(&sha256_digest(&bytes)));
        let mut bigger = bytes.clone();
        bigger.extend_from_slice(&[0; 4096]);
        let h = FakeHttp::new().text(API, &body).bytes(&dl("a.apk"), bigger);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::TooLarge {
                name: "a.apk".into(),
                expected: bytes.len() as u64,
            })
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        assert!(!dir.path().join("app").join("v1").join("a.part").exists());
    }

    #[test]
    fn missing_digest_is_rejected_and_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let h = FakeHttp::new()
            .text(API, &release_json_without_digest("v1", &["a.apk"], &bytes))
            .bytes(&dl("a.apk"), bytes.clone());
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::MissingDigest("a.apk".into()))
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        // Sin huella no se descarga: lo desconocido no se instala.
        assert_eq!(h.requests(), vec![API.to_string()]);

        let body = serde_json::json!({"tag_name": "v1", "assets": [{
            "name": "a.apk",
            "browser_download_url": dl("a.apk"),
            "size": bytes.len(),
            "digest": null,
        }]})
        .to_string();
        let h = FakeHttp::new().text(API, &body).bytes(&dl("a.apk"), bytes);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::MissingDigest("a.apk".into()))
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
    }

    #[test]
    fn unexpected_digest_format_is_rejected_and_not_kept() {
        let bytes = apk_bytes();
        for digest in [
            "md5:d41d8cd98f00b204e9800998ecf8427e",
            "sha256:not-a-hash",
            "sha256:abcd",
            "41bd41104bf8abc7eb7231ae1aa7eabceaf8b639a4eb1282dba526dd553f0060",
            "SHA256:41bd41104bf8abc7eb7231ae1aa7eabceaf8b639a4eb1282dba526dd553f0060",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let h = FakeHttp::new()
                .text(
                    API,
                    &release_json_with("v1", &["a.apk"], &bytes, Some(digest)),
                )
                .bytes(&dl("a.apk"), bytes.clone());
            assert_eq!(
                fetch(&h, dir.path()),
                Err(DownloadError::UnexpectedDigest("a.apk".into())),
                "{digest}"
            );
            assert!(!cached_apk(dir.path(), "a.apk").exists(), "{digest}");
            assert_eq!(h.requests(), vec![API.to_string()], "{digest}");
        }
    }

    #[test]
    fn cached_file_with_wrong_digest_is_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let dest = cached_apk(dir.path(), "a-arm64.apk");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        // El archivo en caché es un ZIP válido, pero no es el de esta versión.
        let mut other = apk_bytes();
        other[10] = 1;
        std::fs::write(&dest, &other).unwrap();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), bytes.clone());
        let got = fetch(&h, dir.path()).unwrap();
        assert_eq!(std::fs::read(&got[0]).unwrap(), bytes);
        assert_eq!(h.requests(), vec![API.to_string(), dl("a-arm64.apk")]);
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
            .bytes(&dl("a-arm64.apk"), apk_bytes());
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
            .bytes(&dl("a-arm64.apk"), apk_bytes());
        let first = fetch(&h, dir.path()).unwrap();
        assert_eq!(
            first,
            vec![dir.path().join("app").join("v1").join("a-arm64.apk")]
        );
        assert_eq!(h.requests().len(), 2);
        let second = fetch(&h, dir.path()).unwrap();
        assert_eq!(second, first);
        // La segunda vez vale la versión guardada y el APK ya comprobado: no se pregunta otra vez.
        assert_eq!(h.requests(), vec![API.to_string(), dl("a-arm64.apk")]);
    }

    #[test]
    fn second_query_reuses_fresh_release_cache() {
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), apk_bytes());
        fetch(&h, dir.path()).unwrap();
        assert!(release_cache_path(dir.path()).is_file());
        std::fs::remove_file(cached_apk(dir.path(), "a-arm64.apk")).unwrap();
        let again = fetch(&h, dir.path()).unwrap();
        assert!(again[0].is_file());
        // Sin APK en disco se vuelve a bajar, pero la versión sale de la caché.
        assert_eq!(
            h.requests(),
            vec![API.to_string(), dl("a-arm64.apk"), dl("a-arm64.apk")]
        );
        assert_eq!(h.conditionals(), vec![None]);
    }

    #[test]
    fn expired_release_cache_queries_github_again() {
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new()
            .text_etag(API, &release_json("v1", &["a-arm64.apk"]), "\"v1\"")
            .bytes(&dl("a-arm64.apk"), apk_bytes());
        fetch(&h, dir.path()).unwrap();
        expire_release_cache(dir.path());
        h.replace_text(API, &release_json("v2", &["a-arm64.apk"]), Some("\"v2\""));
        let got = fetch(&h, dir.path()).unwrap();
        assert_eq!(
            got,
            vec![dir.path().join("app").join("v2").join("a-arm64.apk")]
        );
        assert_eq!(
            h.requests(),
            vec![
                API.to_string(),
                dl("a-arm64.apk"),
                API.to_string(),
                dl("a-arm64.apk")
            ]
        );
        assert_eq!(h.conditionals(), vec![None, Some("\"v1\"".into())]);
    }

    #[test]
    fn not_modified_keeps_cached_release() {
        let dir = tempfile::tempdir().unwrap();
        let body = release_json("v1", &["a-arm64.apk"]);
        let h = FakeHttp::new()
            .text_etag(API, &body, "\"abc\"")
            .bytes(&dl("a-arm64.apk"), apk_bytes());
        fetch(&h, dir.path()).unwrap();
        expire_release_cache(dir.path());
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(release_cache_path(dir.path())).unwrap())
                .unwrap();
        assert_eq!(saved["body"].as_str(), Some(body.as_str()));
        let got = fetch(&h, dir.path()).unwrap();
        assert_eq!(got, vec![cached_apk(dir.path(), "a-arm64.apk")]);
        // Caducada: se pregunta con If-None-Match; el 304 no tira el JSON guardado.
        assert_eq!(
            h.requests(),
            vec![API.to_string(), dl("a-arm64.apk"), API.to_string()]
        );
        assert_eq!(h.conditionals(), vec![None, Some("\"abc\"".into())]);
        let after: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(release_cache_path(dir.path())).unwrap())
                .unwrap();
        assert_eq!(after["body"].as_str(), Some(body.as_str()));
        assert_eq!(after["etag"].as_str(), Some("\"abc\""));
        assert_ne!(after["fetched_at"], saved["fetched_at"]);
    }

    #[test]
    fn cached_release_still_rejects_wrong_digest() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a.apk"]))
            .bytes(&dl("a.apk"), bytes.clone());
        fetch(&h, dir.path()).unwrap();
        std::fs::remove_file(cached_apk(dir.path(), "a.apk")).unwrap();
        let mut other = apk_bytes();
        other[10] = 1;
        let h = FakeHttp::new().bytes(&dl("a.apk"), other);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::DigestMismatch("a.apk".into()))
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        // La versión salió de la caché: no se volvió a preguntar a GitHub.
        assert_eq!(h.requests(), vec![dl("a.apk")]);
    }

    #[test]
    fn cached_release_still_rejects_wrong_size() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let body = serde_json::json!({"tag_name": "v1", "assets": [{
            "name": "a.apk",
            "browser_download_url": dl("a.apk"),
            "size": bytes.len() as u64 + 7,
            "digest": sha256_digest(&bytes),
        }]})
        .to_string();
        let path = release_cache_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let entry = serde_json::json!({
            "fetched_at": OffsetDateTime::now_utc().unix_timestamp(),
            "etag": null,
            "body": body,
        });
        std::fs::write(&path, entry.to_string()).unwrap();
        let h = FakeHttp::new().bytes(&dl("a.apk"), bytes);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::SizeMismatch {
                name: "a.apk".into(),
                expected: 150 * 1024 + 7,
                actual: 150 * 1024,
            })
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        assert_eq!(h.requests(), vec![dl("a.apk")]);
    }

    #[test]
    fn cached_release_still_rejects_missing_digest() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let path = release_cache_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let entry = serde_json::json!({
            "fetched_at": OffsetDateTime::now_utc().unix_timestamp(),
            "etag": null,
            "body": release_json_without_digest("v1", &["a.apk"], &bytes),
        });
        std::fs::write(&path, entry.to_string()).unwrap();
        let h = FakeHttp::new().bytes(&dl("a.apk"), bytes);
        assert_eq!(
            fetch(&h, dir.path()),
            Err(DownloadError::MissingDigest("a.apk".into()))
        );
        assert!(h.requests().is_empty());
    }

    #[test]
    fn rate_limit_without_saved_release_does_not_install() {
        let dir = tempfile::tempdir().unwrap();
        let h = FakeHttp::new().fail(API, HttpError::Status(403));
        assert_eq!(fetch(&h, dir.path()), Err(DownloadError::RateLimited));
        assert!(!release_cache_path(dir.path()).exists());
    }

    #[test]
    fn rate_limit_with_saved_release_still_verifies_the_apk() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let h = FakeHttp::new()
            .text_etag(API, &release_json("v1", &["a.apk"]), "\"v1\"")
            .bytes(&dl("a.apk"), bytes);
        fetch(&h, dir.path()).unwrap();
        expire_release_cache(dir.path());
        std::fs::remove_file(cached_apk(dir.path(), "a.apk")).unwrap();
        let mut other = apk_bytes();
        other[11] = 2;
        let limited = FakeHttp::new()
            .fail(API, HttpError::Status(429))
            .bytes(&dl("a.apk"), other);
        assert_eq!(
            fetch(&limited, dir.path()),
            Err(DownloadError::DigestMismatch("a.apk".into()))
        );
        assert!(!cached_apk(dir.path(), "a.apk").exists());
        // Se preguntó (caché caducada), GitHub limitó, y aun así no se instaló el APK distinto.
        assert_eq!(limited.requests(), vec![API.to_string(), dl("a.apk")]);
    }

    #[test]
    fn cached_apk_is_rechecked_against_digest_from_cached_release() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let h = FakeHttp::new()
            .text(API, &release_json("v1", &["a-arm64.apk"]))
            .bytes(&dl("a-arm64.apk"), bytes.clone());
        fetch(&h, dir.path()).unwrap();
        let dest = cached_apk(dir.path(), "a-arm64.apk");
        let mut other = apk_bytes();
        other[10] = 1;
        std::fs::write(&dest, &other).unwrap();
        // El archivo en caché ya no coincide; al no haber red de descarga, se rechaza.
        let offline = FakeHttp::new();
        assert_eq!(
            fetch(&offline, dir.path()),
            Err(DownloadError::Network(HttpError::Status(404).to_string()))
        );
        // Si la descarga trae el APK bueno, se acepta tras comprobar digest y tamaño.
        let good = FakeHttp::new().bytes(&dl("a-arm64.apk"), bytes.clone());
        let got = fetch(&good, dir.path()).unwrap();
        assert_eq!(std::fs::read(&got[0]).unwrap(), bytes);
        assert_eq!(good.requests(), vec![dl("a-arm64.apk")]);
    }

    #[test]
    fn corrupt_cache_is_downloaded_again_and_tag_cannot_escape() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = apk_bytes();
        let body = serde_json::json!({"tag_name": "../../x", "assets": [
            {"name": "a.apk", "browser_download_url": dl("a.apk"), "size": bytes.len(),
             "digest": sha256_digest(&bytes)}]})
        .to_string();
        let h = FakeHttp::new().text(API, &body).bytes(&dl("a.apk"), bytes);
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
        assert!(DownloadError::DigestMismatch("a.apk".into())
            .message_es()
            .contains("SHA-256"));
        assert!(DownloadError::MissingDigest("a.apk".into())
            .message_es()
            .contains("no se instala"));
        assert!(DownloadError::UnexpectedDigest("a.apk".into())
            .message_es()
            .contains("no reconoce"));
        assert!(DownloadError::SizeMismatch {
            name: "a.apk".into(),
            expected: 10,
            actual: 9,
        }
        .message_es()
        .contains("tamaño"));
    }
}
