//! Índice del SDK de Google: última versión estable de platform-tools.

use crate::adb::parse::AdbVersion;
use crate::http::{Http, HttpError};

pub const INDEX_URLS: [&str; 2] = [
    "https://dl.google.com/android/repository/repository2-3.xml",
    "https://dl.google.com/android/repository/repository2-1.xml",
];
pub const BASE_URL: &str = "https://dl.google.com/android/repository/";
pub const LATEST_ZIP_URL: &str =
    "https://dl.google.com/android/repository/platform-tools-latest-windows.zip";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PlatformToolsRelease {
    pub version: AdbVersion,
    pub url: String,
    pub size: Option<u64>,
    pub checksum: Option<Checksum>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SdkIndex {
    pub release: PlatformToolsRelease,
    pub license_text: Option<String>,
}

/// SHA-256 (hex) del texto de la licencia del SDK; es lo que se guarda al aceptarla.
pub fn license_sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(text.as_bytes()))
}

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("el índice no es un XML válido: {0}")]
    Xml(String),
    #[error("el índice no incluye platform-tools estable")]
    NoPlatformTools,
    #[error("platform-tools no tiene archivo para Windows")]
    NoWindowsArchive,
    #[error("el enlace de descarga no es del repositorio oficial de Google: {0}")]
    ForeignUrl(String),
    #[error(transparent)]
    Http(#[from] HttpError),
}

const STABLE_CHANNEL: &str = "channel-0";

fn child<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
}

fn child_text<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name).and_then(|n| n.text()).map(str::trim)
}

fn revision(pkg: roxmltree::Node) -> Option<AdbVersion> {
    let rev = child(pkg, "revision")?;
    let num = |name: &str| child_text(rev, name).and_then(|t| t.parse::<u32>().ok());
    Some(AdbVersion {
        major: num("major")?,
        minor: num("minor").unwrap_or(0),
        micro: num("micro").unwrap_or(0),
    })
}

fn windows_release(
    pkg: roxmltree::Node,
    version: AdbVersion,
) -> Option<Result<PlatformToolsRelease, IndexError>> {
    let archive = child(pkg, "archives")?.children().find(|a| {
        a.is_element()
            && a.tag_name().name() == "archive"
            && child_text(*a, "host-os") == Some("windows")
    })?;
    let complete = child(archive, "complete")?;
    let raw_url = child_text(complete, "url")?;
    let url = if raw_url.starts_with("http://") || raw_url.starts_with("https://") {
        raw_url.to_string()
    } else {
        format!("{BASE_URL}{raw_url}")
    };
    // Solo fuentes oficiales: el zip tiene que salir del repositorio del SDK de Google.
    if !url.starts_with(BASE_URL) {
        return Some(Err(IndexError::ForeignUrl(url)));
    }
    let size = child_text(complete, "size").and_then(|t| t.parse().ok());
    let checksum = child(complete, "checksum").and_then(|c| {
        let hex = c.text()?.trim().to_ascii_lowercase();
        if hex.is_empty() {
            return None;
        }
        match c.attribute("type").unwrap_or("sha1") {
            "sha-256" | "sha256" => Some(Checksum::Sha256(hex)),
            _ => Some(Checksum::Sha1(hex)),
        }
    });
    Some(Ok(PlatformToolsRelease {
        version,
        url,
        size,
        checksum,
    }))
}

pub fn parse_repository_xml(xml: &str) -> Result<SdkIndex, IndexError> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| IndexError::Xml(e.to_string()))?;
    let root = doc.root_element();

    let stable: Vec<_> = root
        .children()
        .filter(|n| {
            n.is_element()
                && n.tag_name().name() == "remotePackage"
                && n.attribute("path") == Some("platform-tools")
                && child(*n, "channelRef").and_then(|c| c.attribute("ref")) == Some(STABLE_CHANNEL)
        })
        .collect();
    let best = stable
        .iter()
        .filter_map(|p| revision(*p).map(|v| (v, *p)))
        .max_by_key(|(v, _)| *v)
        .ok_or(IndexError::NoPlatformTools)?;
    let (version, pkg) = best;
    let release = windows_release(pkg, version).ok_or(IndexError::NoWindowsArchive)??;

    let license_text = child(pkg, "uses-license")
        .and_then(|u| u.attribute("ref"))
        .and_then(|id| {
            root.children().find(|n| {
                n.is_element() && n.tag_name().name() == "license" && n.attribute("id") == Some(id)
            })
        })
        .and_then(|l| l.text())
        .map(|t| t.trim().to_string());

    Ok(SdkIndex {
        release,
        license_text,
    })
}

/// Prueba los índices en orden; si ninguno sirve, devuelve el enlace fijo
/// con versión 0.0.0 ("desconocida").
pub fn fetch_index(http: &dyn Http) -> SdkIndex {
    for url in INDEX_URLS {
        if let Ok(body) = http.get_text(url) {
            if let Ok(idx) = parse_repository_xml(&body) {
                return idx;
            }
        }
    }
    SdkIndex {
        release: PlatformToolsRelease {
            version: AdbVersion {
                major: 0,
                minor: 0,
                micro: 0,
            },
            url: LATEST_ZIP_URL.to_string(),
            size: None,
            checksum: None,
        },
        license_text: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{FakeHttp, HttpError, ReqwestHttp};

    const SAMPLE: &str = include_str!("../../tests/fixtures/sdk/repository2-sample.xml");
    const SHA256: &str = include_str!("../../tests/fixtures/sdk/repository2-sha256.xml");

    #[test]
    fn picks_stable_windows_archive() {
        let idx = parse_repository_xml(SAMPLE).unwrap();
        let r = idx.release;
        assert_eq!(
            r.version,
            AdbVersion {
                major: 37,
                minor: 0,
                micro: 3
            }
        );
        assert_eq!(r.url, format!("{BASE_URL}platform-tools_r37.0.3-win.zip"));
        assert_eq!(r.size, Some(9000000));
        match r.checksum {
            Some(Checksum::Sha1(h)) => {
                assert_eq!(h.len(), 40);
                assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
                assert!(h.starts_with("aaaa"));
            }
            other => panic!("checksum inesperado: {other:?}"),
        }
    }

    #[test]
    fn reads_sha256_type() {
        let r = parse_repository_xml(SHA256).unwrap().release;
        assert_eq!(
            r.version,
            AdbVersion {
                major: 38,
                minor: 1,
                micro: 0
            }
        );
        assert_eq!(r.url, format!("{BASE_URL}platform-tools_r38.1.0-win.zip"));
        assert_eq!(r.checksum, Some(Checksum::Sha256("e".repeat(64))));
    }

    #[test]
    fn rejects_download_url_outside_google_repository() {
        for url in [
            "https://example.invalid/pt-38.1.0-win.zip",
            "http://dl.google.com/android/repository/platform-tools_r38.1.0-win.zip",
            "https://dl.google.com.evil.example/android/repository/pt.zip",
            "https://dl.google.com/otra/pt.zip",
        ] {
            let xml = SHA256.replace(
                "https://dl.google.com/android/repository/platform-tools_r38.1.0-win.zip",
                url,
            );
            assert!(
                matches!(parse_repository_xml(&xml), Err(IndexError::ForeignUrl(ref u)) if u == url),
                "{url}"
            );
        }
    }

    #[test]
    fn license_text_follows_uses_license() {
        let text = parse_repository_xml(SAMPLE).unwrap().license_text.unwrap();
        assert!(text.starts_with("Android Software Development Kit License Agreement"));
        assert!(!text.contains("Arm"));
    }

    #[test]
    fn rejects_xml_without_platform_tools() {
        let xml = r#"<sdk:sdk-repository xmlns:sdk="x"><channel id="channel-0">stable</channel></sdk:sdk-repository>"#;
        assert!(matches!(
            parse_repository_xml(xml),
            Err(IndexError::NoPlatformTools)
        ));
        assert!(matches!(
            parse_repository_xml("<no<xml"),
            Err(IndexError::Xml(_))
        ));
    }

    #[test]
    fn falls_back_to_second_index_then_fixed_url() {
        let http = FakeHttp::new()
            .fail(INDEX_URLS[0], HttpError::Status(503))
            .text(INDEX_URLS[1], SAMPLE);
        let idx = fetch_index(&http);
        assert_eq!(idx.release.version.major, 37);
        assert_eq!(http.requests(), vec![INDEX_URLS[0], INDEX_URLS[1]]);

        let http = FakeHttp::new()
            .fail(INDEX_URLS[0], HttpError::Status(503))
            .text(INDEX_URLS[1], "<html>portal cautivo</html>");
        let idx = fetch_index(&http);
        assert_eq!(idx.release.url, LATEST_ZIP_URL);
        assert_eq!(
            idx.release.version,
            AdbVersion {
                major: 0,
                minor: 0,
                micro: 0
            }
        );
        assert_eq!(idx.release.checksum, None);
        assert_eq!(idx.release.size, None);
        assert_eq!(idx.license_text, None);
    }

    #[test]
    #[ignore]
    fn live_index_parses() {
        let http = ReqwestHttp::new();
        let body = http.get_text(INDEX_URLS[0]).unwrap();
        let idx = parse_repository_xml(&body).unwrap();
        assert!(idx.release.version.major >= 37, "{:?}", idx.release);
    }
}
