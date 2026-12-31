//! Etiquetas de seguridad de la comunidad para la limpieza (paso 6), como las de Canta.
//!
//! Salen de la lista de UAD-ng (Universal Android Debloater Next Generation). Esa lista es GPL-3,
//! así que **no va dentro de Globbie**: se descarga de su repositorio oficial al PC del usuario,
//! igual que hace Canta, y se guarda allí lo justo (paquete y nivel).
//!
//! En un móvil con perfil propio solo informan: qué se puede quitar lo deciden sus listas. En uno
//! sin perfil sirven además para saber qué sobra (`profiles/generic.rs`), siempre por debajo de
//! nuestros intocables y del verificador (`safety.rs`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::http::Http;

pub const UAD_LIST_URL: &str = "https://raw.githubusercontent.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation/main/resources/assets/uad_lists.json";

/// Con una lista más reciente que esto no se vuelve a descargar.
const MAX_AGE: Duration = Duration::hours(24);

/// Nivel de UAD-ng («removal»), de menos a más arriesgado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Removal {
    Recommended,
    Advanced,
    Expert,
    Unsafe,
}

/// Lo que se guarda en el PC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cache {
    #[serde(with = "time::serde::timestamp")]
    fetched_at: OffsetDateTime,
    packages: BTreeMap<String, Removal>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct SafetyLabels {
    /// Hay lista (recién descargada o guardada). Sin ella no se puede decir «sin clasificar».
    pub available: bool,
    /// Solo los paquetes pedidos que UAD-ng clasifica.
    pub labels: BTreeMap<String, Removal>,
}

/// Paquete → nivel. `None` si no es la lista (página de error, otro formato, vacía). Un nivel que
/// no se conoce se salta: ese paquete queda sin clasificar, nunca como seguro.
fn parse(text: &str) -> Option<BTreeMap<String, Removal>> {
    let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).ok()?;
    let packages: BTreeMap<_, _> = raw
        .into_iter()
        .filter_map(|(pkg, v)| {
            let removal = match v.get("removal")?.as_str()? {
                "Recommended" => Removal::Recommended,
                "Advanced" => Removal::Advanced,
                "Expert" => Removal::Expert,
                "Unsafe" => Removal::Unsafe,
                _ => return None,
            };
            Some((pkg, removal))
        })
        .collect();
    (!packages.is_empty()).then_some(packages)
}

fn read_cache(path: &Path) -> Option<Cache> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Sin poder guardarla se sigue igual: se descargará la próxima vez.
fn write_cache(path: &Path, cache: &Cache) {
    let tmp = path.with_extension("json.part");
    let Ok(text) = serde_json::to_string(cache) else {
        return;
    };
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// La lista guardada en el PC, tenga la edad que tenga. No usa internet.
pub fn saved_list(cache_path: &Path) -> Option<BTreeMap<String, Removal>> {
    read_cache(cache_path).map(|c| c.packages)
}

/// Paquete → nivel de toda la lista. Sin internet vale la guardada, aunque sea vieja; sin ninguna
/// de las dos, `None`. Se descarga entera, así que a GitHub no se le dice qué apps hay en el móvil.
pub fn uad_list(
    http: &dyn Http,
    cache_path: &Path,
    now: OffsetDateTime,
) -> Option<BTreeMap<String, Removal>> {
    let cached = read_cache(cache_path);
    // Una fecha futura (reloj del PC cambiado) no cuenta como reciente.
    let fresh = |c: &Cache| c.fetched_at <= now && now - c.fetched_at < MAX_AGE;
    let list = match cached {
        Some(c) if fresh(&c) => Some(c),
        old => match http.get_text(UAD_LIST_URL).ok().and_then(|t| parse(&t)) {
            Some(packages) => {
                let new = Cache {
                    fetched_at: now,
                    packages,
                };
                write_cache(cache_path, &new);
                Some(new)
            }
            None => old,
        },
    };
    list.map(|c| c.packages)
}

/// Etiquetas de `packages`. Nunca falla: sin lista, `available` es `false`.
pub fn safety_labels(
    http: &dyn Http,
    cache_path: &Path,
    now: OffsetDateTime,
    packages: &[String],
) -> SafetyLabels {
    let Some(list) = uad_list(http, cache_path, now) else {
        return SafetyLabels::default();
    };
    SafetyLabels {
        available: true,
        labels: packages
            .iter()
            .filter_map(|p| Some((p.clone(), *list.get(p)?)))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{FakeHttp, HttpError};

    // Paquetes inventados: la lista real no se copia aquí (GPL-3).
    const LIST: &str = r#"{
        "com.example.a": {"list": "Oem", "description": "x", "removal": "Recommended"},
        "com.example.b": {"removal": "Advanced"},
        "com.example.c": {"removal": "Expert"},
        "com.example.d": {"removal": "Unsafe"},
        "com.example.new": {"removal": "AlgoNuevo"},
        "com.example.bad": {"description": "sin nivel"}
    }"#;

    const T0: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn pkgs(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| format!("com.example.{n}")).collect()
    }

    fn offline() -> FakeHttp {
        FakeHttp::new().fail(UAD_LIST_URL, HttpError::Network("sin red".into()))
    }

    #[test]
    fn returns_the_four_levels_and_only_for_the_asked_packages() {
        let tmp = tempfile::tempdir().unwrap();
        let http = FakeHttp::new().text(UAD_LIST_URL, LIST);
        let r = safety_labels(
            &http,
            &tmp.path().join("l.json"),
            T0,
            &pkgs(&["a", "b", "c", "d", "missing"]),
        );
        assert!(r.available);
        let got: Vec<_> = r.labels.values().copied().collect();
        assert_eq!(
            got,
            [
                Removal::Recommended,
                Removal::Advanced,
                Removal::Expert,
                Removal::Unsafe
            ]
        );
        let r = safety_labels(&http, &tmp.path().join("l.json"), T0, &pkgs(&["b"]));
        assert_eq!(r.labels.len(), 1);
    }

    #[test]
    fn an_unknown_or_missing_level_is_not_labelled() {
        let tmp = tempfile::tempdir().unwrap();
        let http = FakeHttp::new().text(UAD_LIST_URL, LIST);
        let r = safety_labels(
            &http,
            &tmp.path().join("l.json"),
            T0,
            &pkgs(&["new", "bad"]),
        );
        assert!(r.available);
        assert!(r.labels.is_empty());
    }

    #[test]
    fn a_recent_list_is_reused_and_an_old_one_is_updated() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("l.json");
        let a = pkgs(&["a"]);
        safety_labels(&FakeHttp::new().text(UAD_LIST_URL, LIST), &path, T0, &a);
        let changed =
            FakeHttp::new().text(UAD_LIST_URL, r#"{"com.example.a":{"removal":"Unsafe"}}"#);
        let level = |now| safety_labels(&changed, &path, now, &a).labels["com.example.a"];
        assert_eq!(level(T0 + Duration::hours(23)), Removal::Recommended);
        assert_eq!(level(T0 + Duration::hours(24)), Removal::Unsafe);
    }

    #[test]
    fn a_list_dated_in_the_future_is_updated() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("l.json");
        let a = pkgs(&["a"]);
        let later = T0 + Duration::days(400);
        safety_labels(&FakeHttp::new().text(UAD_LIST_URL, LIST), &path, later, &a);
        let changed =
            FakeHttp::new().text(UAD_LIST_URL, r#"{"com.example.a":{"removal":"Unsafe"}}"#);
        let r = safety_labels(&changed, &path, T0, &a);
        assert_eq!(r.labels["com.example.a"], Removal::Unsafe);
    }

    #[test]
    fn without_network_or_with_an_error_page_the_saved_list_is_used() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("l.json");
        let a = pkgs(&["a"]);
        safety_labels(&FakeHttp::new().text(UAD_LIST_URL, LIST), &path, T0, &a);
        let later = T0 + Duration::days(90);
        for http in [
            offline(),
            FakeHttp::new().text(UAD_LIST_URL, "<html>error</html>"),
            FakeHttp::new().text(UAD_LIST_URL, "{}"),
        ] {
            let r = safety_labels(&http, &path, later, &a);
            assert!(r.available);
            assert_eq!(r.labels["com.example.a"], Removal::Recommended);
            assert_eq!(saved_list(&path).unwrap().len(), 4);
        }
    }

    #[test]
    fn without_network_nor_saved_list_there_are_no_labels() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("l.json");
        let none = SafetyLabels::default();
        assert_eq!(uad_list(&offline(), &path, T0), None);
        assert_eq!(saved_list(&path), None);
        assert_eq!(safety_labels(&offline(), &path, T0, &pkgs(&["a"])), none);
        // Un archivo guardado roto no estorba.
        std::fs::write(&path, "roto").unwrap();
        assert_eq!(safety_labels(&offline(), &path, T0, &pkgs(&["a"])), none);
    }

    /// La lista real sigue donde estaba y con el mismo formato (`cargo test -- --ignored live_`).
    #[test]
    #[ignore]
    fn live_uad_list_still_parses() {
        let text = crate::http::ReqwestHttp::new()
            .get_text(UAD_LIST_URL)
            .unwrap();
        assert!(parse(&text).unwrap().len() > 1000);
    }
}
