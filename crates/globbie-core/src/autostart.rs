//! Inicio automático e inicio asociado de la capa de la marca (en Vivo, OriginOS). Solo se
//! leen: Globbie no los cambia, guía al usuario para que los active en el móvil.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError};

/// Los dos proveedores de contenido que guardan cada permiso, y la acción que abre la
/// pantalla donde se activan. Las URIs deben estar en `adb::guard::READABLE_CONTENT_URIS`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutostartProviders {
    pub autostart_uri: String,
    pub associated_uri: String,
}

/// Estado de una app. `None`: no se pudo leer, o la app no sale en la tabla del móvil.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutostartState {
    pub package: String,
    pub autostart: Option<bool>,
    pub associated: Option<bool>,
}

/// Lee las filas `Row: N clave=valor, …` de `content query`. En OriginOS `currentstate=0` es
/// permitido y `1` bloqueado. Devuelve paquete → permitido.
pub fn parse_rows(out: &str) -> BTreeMap<String, bool> {
    let mut map = BTreeMap::new();
    for line in out.lines() {
        let Some(rest) = line.trim().strip_prefix("Row:") else {
            continue;
        };
        let mut pkg = None;
        let mut state = None;
        for field in rest.split(", ") {
            let field = field.trim();
            // El primer campo lleva delante el número de fila («0 setbyuser=0»).
            let field = field.rsplit(' ').next().unwrap_or(field);
            match field.split_once('=') {
                Some(("pkgname", v)) => pkg = Some(v.trim().to_string()),
                Some(("currentstate", v)) => state = v.trim().parse::<u8>().ok(),
                _ => {}
            }
        }
        if let (Some(p), Some(s)) = (pkg, state) {
            map.insert(p, s == 0);
        }
    }
    map
}

fn read_table(adb: &Adb, uri: &str) -> Result<Option<BTreeMap<String, bool>>, AdbError> {
    match adb.shell_read(&["content", "query", "--uri", uri]) {
        Ok(out) => Ok(Some(parse_rows(&out))),
        Err(AdbError::DeviceLost(m)) => Err(AdbError::DeviceLost(m)),
        // Sin permiso o sin proveedor: se queda en «no se sabe».
        Err(_) => Ok(None),
    }
}

/// Lee los dos permisos de cada app. Solo falla si se pierde el móvil.
pub fn read_autostart(
    adb: &Adb,
    providers: &AutostartProviders,
    packages: &[String],
) -> Result<Vec<AutostartState>, AdbError> {
    let auto = read_table(adb, &providers.autostart_uri)?;
    let assoc = read_table(adb, &providers.associated_uri)?;
    let get =
        |t: &Option<BTreeMap<String, bool>>, p: &str| t.as_ref().and_then(|m| m.get(p).copied());
    Ok(packages
        .iter()
        .map(|p| AutostartState {
            package: p.clone(),
            autostart: get(&auto, p),
            associated: get(&assoc, p),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adb::guard::READABLE_CONTENT_URIS;
    use crate::runner::{CommandOutput, FakeRunner};
    use std::path::PathBuf;

    const AUTO: &str = "content://com.vivo.permissionmanager.provider.permission/bg_start_up_apps";
    const ASSOC: &str =
        "content://com.vivo.permissionmanager.provider.permission/start_bg_activity";

    fn providers() -> AutostartProviders {
        AutostartProviders {
            autostart_uri: AUTO.into(),
            associated_uri: ASSOC.into(),
        }
    }

    #[test]
    fn rows_of_the_real_x500_are_parsed() {
        // Formato real del Vivo X500 (15 dic 2026).
        let out = "Row: 0 setbyuser=0, pkguid=10348, pkgname=com.alibaba.aliexpresshd, _id=1, currentstate=1\n\
                   Row: 1 setbyuser=1, pkguid=10452, pkgname=com.whatsapp, _id=2, hasnotified=0, currentstate=0\n\
                   Row: 2 setbyuser=0, pkguid=1, _id=3, currentstate=0\n";
        let m = parse_rows(out);
        assert_eq!(m.get("com.alibaba.aliexpresshd"), Some(&false));
        assert_eq!(m.get("com.whatsapp"), Some(&true));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn states_come_from_both_tables_and_unknown_stays_none() {
        let r = FakeRunner::new();
        r.on_ok(
            &format!("adb shell content query --uri {AUTO}"),
            "Row: 0 setbyuser=1, pkgname=com.whatsapp, currentstate=0\n",
        );
        r.on(
            &format!("adb shell content query --uri {ASSOC}"),
            CommandOutput::fail(1, "Permission Denial"),
        );
        let adb = Adb::new(&r, PathBuf::from("adb"));
        let s = read_autostart(
            &adb,
            &providers(),
            &["com.whatsapp".into(), "com.a.b".into()],
        )
        .unwrap();
        assert_eq!(
            s,
            vec![
                AutostartState {
                    package: "com.whatsapp".into(),
                    autostart: Some(true),
                    associated: None,
                },
                AutostartState {
                    package: "com.a.b".into(),
                    autostart: None,
                    associated: None,
                },
            ]
        );
    }

    #[test]
    fn a_lost_phone_is_an_error() {
        let r = FakeRunner::new();
        r.on(
            &format!("adb shell content query --uri {AUTO}"),
            CommandOutput::fail(1, "error: device 'X' not found"),
        );
        let adb = Adb::new(&r, PathBuf::from("adb"));
        assert!(matches!(
            read_autostart(&adb, &providers(), &["com.whatsapp".into()]),
            Err(AdbError::DeviceLost(_))
        ));
    }

    #[test]
    fn the_vivo_profile_only_names_readable_uris() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles");
        let profile = crate::profiles::load_profiles(&dir)
            .unwrap()
            .into_iter()
            .find(|p| p.id == "vivo-originos7")
            .unwrap();
        let p = profile
            .settings
            .autostart
            .expect("el perfil de Vivo lee el inicio automático");
        assert!(READABLE_CONTENT_URIS.contains(&p.autostart_uri.as_str()));
        assert!(READABLE_CONTENT_URIS.contains(&p.associated_uri.as_str()));
    }
}
