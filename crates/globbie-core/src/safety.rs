//! Verificador de seguridad: revisa cada cambio antes de tocar el móvil.
//!
//! `precheck` es la puerta por la que pasa toda escritura. La primera regla que falla gana.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::adb::{parse_package_list, Adb, AdbError, AppOp, AppOpMode, PackageState};
use crate::profiles::{MatchResult, Profile};
use crate::session::StepId;
use crate::snapshot::{SettingValue, Snapshot, Soc};
use crate::tweaks::Tweak;

/// Lo que se hace con un paquete: quitarlo para el usuario 0 o desactivarlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Uninstall,
    Disable,
    /// La desinstala el usuario en una ventana de Android (apps de `/data/preload`).
    UninstallOnPhone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeRequest {
    pub package: String,
    pub action: Action,
}

/// Todo lo que el verificador necesita saber del móvil y del perfil.
pub struct WriteContext<'a> {
    pub profile: &'a Profile,
    pub current: &'a Snapshot,
    pub original: Option<&'a Snapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    NoOriginalSnapshot,
    ReadOnlyDevice,
    Untouchable,
    NotInProfile,
    KeepTier,
    WrongAction,
    NotInOriginal,
    AppfilterOnlyDisable,
    NoOtherBrowser,
    NoOtherKeyboard,
    QualcommOnMediaTek,
    SettingNotInProfile,
    NotInstalled,
    NotAllowedHere,
    /// La capa del fabricante no deja hacerlo sin root (comprobado en un móvil real).
    RefusedByRom,
}

impl Rejection {
    pub fn message_es(&self) -> &'static str {
        match self {
            Rejection::NoOriginalSnapshot => "Falta la copia de seguridad inicial de este móvil.",
            Rejection::ReadOnlyDevice => {
                "Este móvil todavía no está confirmado: solo se puede mirar, no cambiar."
            }
            Rejection::Untouchable => "Es una pieza vital del sistema: no se toca nunca.",
            Rejection::NotInProfile => "No está en la lista de apps que Globbie sabe quitar.",
            Rejection::KeepTier => "Es una app que conviene dejar tal cual.",
            Rejection::WrongAction => "Esta app no se puede quitar de esa forma.",
            Rejection::NotInOriginal => {
                "Esta app no estaba en el móvil cuando se hizo la copia de seguridad."
            }
            Rejection::AppfilterOnlyDisable => {
                "El verificador de instalaciones de la marca solo se puede desactivar, nunca quitar."
            }
            Rejection::NoOtherBrowser => {
                "Es tu único navegador: primero instala otro navegador y vuelve a intentarlo."
            }
            Rejection::NoOtherKeyboard => {
                "Es el teclado que usas ahora: primero pon otro teclado como predeterminado."
            }
            Rejection::QualcommOnMediaTek => {
                "Es una pieza para móviles Qualcomm y este móvil lleva MediaTek."
            }
            Rejection::SettingNotInProfile => {
                "Este ajuste no está en la lista de ajustes que Globbie sabe cambiar."
            }
            Rejection::NotInstalled => "Esta app no está instalada (o está desactivada).",
            Rejection::NotAllowedHere => "Este cambio no se puede hacer en este paso.",
            Rejection::RefusedByRom => {
                "El sistema de tu móvil no deja cambiarlo sin root (comprobado en un móvil real)."
            }
        }
    }
}

const KNOWN_BROWSERS: &[&str] = &[
    "com.android.chrome",
    "org.mozilla.firefox",
    "org.mozilla.fennec_fdroid",
    "com.brave.browser",
    "com.microsoft.emmx",
    "com.opera.browser",
    "com.duckduckgo.mobile.android",
    "com.vivaldi.browser",
    "app.vanadium.browser",
    "com.sec.android.app.sbrowser",
    "com.kiwibrowser.browser",
    "io.github.forkmaintainers.iceraven",
    "org.mozilla.fenix",
    "org.mozilla.firefox_beta",
    "org.cromite.cromite",
    "org.ironfoxoss.ironfox",
];

const APPFILTER: &str = "com.vivo.appfilter";

/// Nivel (1 a 3) y acción de un paquete según el perfil. `None` si es Tier 4, `KEEP*` o
/// no está en ninguna lista. Sin `policy` se quita; con `"DISABLE"` solo se desactiva; con
/// `"UNINSTALL_ON_PHONE"` la desinstala el usuario en el móvil.
pub fn policy_action(profile: &Profile, pkg: &str) -> Option<(u8, Action)> {
    for (idx, (tier, _)) in profile.debloat.tiers().iter().enumerate().take(3) {
        if let Some(p) = tier.packages.iter().find(|p| p.package == pkg) {
            return match p.policy.as_deref() {
                None => Some((idx as u8 + 1, Action::Uninstall)),
                Some("DISABLE") => Some((idx as u8 + 1, Action::Disable)),
                Some("UNINSTALL_ON_PHONE") => Some((idx as u8 + 1, Action::UninstallOnPhone)),
                Some(_) => None,
            };
        }
    }
    None
}

/// Quitar el paquete del móvil, por ADB o con la ventana de Android.
fn is_removal(action: Action) -> bool {
    matches!(action, Action::Uninstall | Action::UninstallOnPhone)
}

fn in_tier4(profile: &Profile, pkg: &str) -> bool {
    profile
        .debloat
        .tier_4_keep_or_restrict_only
        .packages
        .iter()
        .any(|p| p.package == pkg)
}

/// Navegadores chinos cuyo nombre de paquete no dice «browser» (UC de Alibaba, QQ de Tencent).
const BROWSERS_WITHOUT_THE_WORD: &[&str] = &["com.UCMobile", "com.tencent.mtt"];

fn is_browser(pkg: &str) -> bool {
    pkg.contains("browser") || BROWSERS_WITHOUT_THE_WORD.contains(&pkg)
}

fn is_keyboard(pkg: &str) -> bool {
    pkg.split('.').any(|seg| {
        seg == "ime"
            || ["inputmethod", "honeyboard", "keyboard"]
                .iter()
                .any(|k| seg.contains(k))
    }) || pkg.contains("sogou")
        || pkg.contains("baidu.input")
}

/// Paquete del teclado predeterminado (`default_input_method` es `paquete/.Clase`).
fn default_keyboard(current: &Snapshot) -> Option<String> {
    current.settings.iter().find_map(|s| {
        if s.key != "default_input_method" {
            return None;
        }
        match &s.value {
            SettingValue::Value(v) => v.split('/').next().map(str::to_string),
            SettingValue::Absent => None,
        }
    })
}

fn usable_now(current: &Snapshot, pkg: &str) -> bool {
    current.packages.all.contains(pkg) && !current.packages.disabled.contains(pkg)
}

/// Revisa un cambio antes de hacerlo. `plan` es el lote completo del que forma parte.
pub fn precheck(
    ctx: &WriteContext,
    req: &ChangeRequest,
    plan: &[ChangeRequest],
) -> Result<(), Rejection> {
    let pkg = req.package.as_str();
    let original = ctx.original.ok_or(Rejection::NoOriginalSnapshot)?;

    let supported_here = matches!(
        &ctx.current.profile_match,
        MatchResult::Supported { profile_id, .. } if *profile_id == ctx.profile.id
    );
    if !supported_here || !ctx.profile.allows_writes() {
        return Err(Rejection::ReadOnlyDevice);
    }
    if ctx.profile.all_untouchable().contains(pkg) {
        return Err(Rejection::Untouchable);
    }
    // El verificador de instalaciones de la marca se congela aunque no esté en ningún Tier.
    if ctx.profile.verifier_freeze(pkg).is_some() {
        if is_removal(req.action) {
            return Err(Rejection::AppfilterOnlyDisable);
        }
        if PackageState::from_lists(&original.packages, pkg).is_none() {
            return Err(Rejection::NotInOriginal);
        }
        return Ok(());
    }
    if in_tier4(ctx.profile, pkg) {
        return Err(Rejection::KeepTier);
    }
    let Some((_, allowed)) = policy_action(ctx.profile, pkg) else {
        return Err(Rejection::NotInProfile);
    };
    // Quitar por ADB solo vale si el perfil lo dice; la ventana del móvil, igual. Desactivar
    // siempre se puede (es lo que pasa si el usuario no acepta la ventana).
    if (req.action == Action::Uninstall && allowed != Action::Uninstall)
        || (req.action == Action::UninstallOnPhone && allowed != Action::UninstallOnPhone)
    {
        return Err(Rejection::WrongAction);
    }
    if pkg == APPFILTER && is_removal(req.action) {
        return Err(Rejection::AppfilterOnlyDisable);
    }
    if PackageState::from_lists(&original.packages, pkg).is_none() {
        return Err(Rejection::NotInOriginal);
    }
    if is_browser(pkg) {
        let other = KNOWN_BROWSERS.iter().any(|b| {
            *b != pkg && usable_now(ctx.current, b) && !plan.iter().any(|r| r.package == *b)
        });
        if !other {
            return Err(Rejection::NoOtherBrowser);
        }
    }
    // El teclado predeterminado no se toca nunca, se llame como se llame.
    if default_keyboard(ctx.current).as_deref() == Some(pkg) {
        return Err(Rejection::NoOtherKeyboard);
    }
    if is_keyboard(pkg) {
        // Hace falta un teclado predeterminado que siga siendo utilizable después del cambio.
        // Sin ajuste legible no se puede demostrar, así que también se rechaza.
        let blocked = match default_keyboard(ctx.current) {
            None => true,
            Some(def) => {
                def == pkg
                    || plan.iter().any(|r| r.package == def)
                    || !usable_now(ctx.current, &def)
            }
        };
        if blocked {
            return Err(Rejection::NoOtherKeyboard);
        }
    }
    if (pkg.starts_with("com.qti.") || pkg.starts_with("com.qualcomm."))
        && ctx.current.device.soc == Soc::MediaTek
    {
        return Err(Rejection::QualcommOnMediaTek);
    }
    Ok(())
}

/// Revisa un ajuste antes de hacerlo. Las reglas no dependen del nivel. Los cambios que solo
/// usa la restauración (`Deny`, `Default`) no pasan por aquí.
pub fn precheck_tweak(ctx: &WriteContext, t: &Tweak, step: StepId) -> Result<(), Rejection> {
    ctx.original.ok_or(Rejection::NoOriginalSnapshot)?;
    let supported_here = matches!(
        &ctx.current.profile_match,
        MatchResult::Supported { profile_id, .. } if *profile_id == ctx.profile.id
    );
    if !supported_here || !ctx.profile.allows_writes() {
        return Err(Rejection::ReadOnlyDevice);
    }
    match t {
        Tweak::Setting {
            namespace,
            key,
            value,
        } => {
            let listed =
                ctx.profile.settings.installer_bypass_flags.iter().any(|f| {
                    f.namespace == *namespace && f.key == *key && f.target_value == *value
                });
            if listed && step == StepId::InstallerBypass {
                Ok(())
            } else {
                Err(Rejection::SettingNotInProfile)
            }
        }
        // Solo del paso 7. La hibernación se evita con `ignore`; `allow` haría lo contrario.
        Tweak::NotificationPermission { package }
        | Tweak::BackgroundData { package, .. }
        | Tweak::AppOp {
            package,
            op: AppOp::UseFullScreenIntent | AppOp::ScheduleExactAlarm,
            mode: AppOpMode::Allow,
        }
        | Tweak::AppOp {
            package,
            op: AppOp::AutoRevokePermissionsIfUnused,
            mode: AppOpMode::Ignore,
        } => {
            if step != StepId::Notifications {
                return Err(Rejection::NotAllowedHere);
            }
            if usable_now(ctx.current, package) {
                Ok(())
            } else {
                Err(Rejection::NotInstalled)
            }
        }
        Tweak::AppOp {
            op: AppOp::AutoRevokePermissionsIfUnused,
            ..
        } => Err(Rejection::NotAllowedHere),
        Tweak::DozeAllow { package }
        | Tweak::AppOp {
            package,
            mode: AppOpMode::Allow,
            ..
        } => {
            if !usable_now(ctx.current, package) {
                return Err(Rejection::NotInstalled);
            }
            if matches!(step, StepId::InstallerBypass | StepId::Notifications) {
                Ok(())
            } else {
                Err(Rejection::NotAllowedHere)
            }
        }
        Tweak::AppOp {
            package,
            op,
            mode: AppOpMode::Ignore,
        } => {
            if step != StepId::Debloat
                || !matches!(op, AppOp::RunInBackground | AppOp::RunAnyInBackground)
            {
                return Err(Rejection::NotAllowedHere);
            }
            if ctx.profile.all_untouchable().contains(package.as_str()) {
                return Err(Rejection::Untouchable);
            }
            match policy_action(ctx.profile, package) {
                Some(_) => Ok(()),
                None => Err(Rejection::NotInProfile),
            }
        }
        Tweak::AppOp { .. } => Err(Rejection::NotAllowedHere),
        Tweak::EnableIme { id } | Tweak::DefaultIme { id } => {
            let pkg = id.split('/').next().unwrap_or_default();
            if step != StepId::InstallApps || !pkg.ends_with(GBOARD_SUFFIX) {
                return Err(Rejection::NotAllowedHere);
            }
            // Instalado y activo: un Gboard desactivado no puede hacer de teclado.
            if usable_now(ctx.current, pkg) {
                Ok(())
            } else {
                Err(Rejection::NotInstalled)
            }
        }
        // Cortar internet no toca ningún paquete (ni el instalador del sistema, que es
        // intocable): solo vale en el paso 5 y para lo que el perfil nombra.
        Tweak::Firewall => {
            if step == StepId::InstallerBypass
                && !ctx.profile.settings.installer_network_block.is_empty()
            {
                Ok(())
            } else {
                Err(Rejection::NotAllowedHere)
            }
        }
        Tweak::NetworkBlock { package } => {
            if step != StepId::InstallerBypass || !ctx.profile.blocks_network_of(package) {
                return Err(Rejection::NotAllowedHere);
            }
            if usable_now(ctx.current, package) {
                Ok(())
            } else {
                Err(Rejection::NotInstalled)
            }
        }
    }
}

/// Gboard oficial o el modificado: cualquier paquete que termine así.
pub const GBOARD_SUFFIX: &str = "com.google.android.inputmethod.latin";

/// ¿El valor de `default_input_method` (`<paquete>/<servicio>`) es un Gboard? Vale el oficial y
/// los modificados cuyo paquete termina igual (decisión D1).
pub(crate) fn is_gboard_ime(value: &str) -> bool {
    value
        .split('/')
        .next()
        .is_some_and(|p| p.ends_with(GBOARD_SUFFIX))
}

/// Procesos cuya caída después de los cambios se toma como alerta roja. Más estricto que
/// «crashes repetidos»: una alerta de más solo cuesta restaurar un lote.
pub const WATCHED_PROCESSES: &[&str] = &[
    "system_server",
    "com.android.systemui",
    "com.android.packageinstaller",
    "com.google.android.packageinstaller",
    "com.android.permissioncontroller",
    "com.google.android.permissioncontroller",
    "com.vivo.upslide",
    "com.sec.android.app.launcher",
];

/// Proceso de un crash Java cuyo bloque no dice cuál es: se trata como alerta.
pub const UNKNOWN_PROCESS: &str = "desconocido";

/// Un cierre brusco leído de `logcat -d -b crash`.
#[derive(Debug, Clone, PartialEq)]
pub struct CrashEntry {
    pub process: String,
    /// Línea completa que abre el bloque; lleva la hora y distingue un crash nuevo de uno viejo.
    pub header: String,
}

/// Una entrada por bloque Java (`FATAL EXCEPTION`) o nativo (`>>> nombre <<<`).
pub fn parse_crashes(log: &str) -> Vec<CrashEntry> {
    let lines: Vec<&str> = log.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.contains("FATAL EXCEPTION IN SYSTEM PROCESS") {
            out.push(CrashEntry {
                process: "system_server".into(),
                header: line.trim_end().to_string(),
            });
        } else if line.contains("FATAL EXCEPTION") {
            // La búsqueda para en el siguiente bloque: no se toma su `Process:` prestado.
            let process = lines
                .iter()
                .skip(i + 1)
                .take(6)
                .take_while(|l| !l.contains("FATAL EXCEPTION"))
                .find_map(|l| {
                    let rest = l.split_once("Process: ")?.1;
                    let name = rest.split(',').next()?.trim();
                    (!name.is_empty()).then(|| name.to_string())
                })
                .unwrap_or_else(|| UNKNOWN_PROCESS.to_string());
            out.push(CrashEntry {
                process,
                header: line.trim_end().to_string(),
            });
        } else if let Some((_, rest)) = line.split_once(">>>") {
            if let Some((name, _)) = rest.split_once("<<<") {
                let name = name.trim();
                if !name.is_empty() {
                    out.push(CrashEntry {
                        process: name.to_string(),
                        header: line.trim_end().to_string(),
                    });
                }
            }
        }
    }
    out
}

/// Qué ha salido mal en el móvil después de un lote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum Problem {
    VitalMissing(String),
    VitalDisabled(String),
    SystemUiDown,
    KeyboardInvalid(String),
    NewCrash { process: String, count: usize },
    DeviceLost,
}

impl Problem {
    pub fn message_es(&self) -> String {
        match self {
            Problem::VitalMissing(pkg) => {
                format!("Ha desaparecido una pieza vital del sistema: {pkg}.")
            }
            Problem::VitalDisabled(pkg) => {
                format!("Se ha desactivado una pieza vital del sistema: {pkg}.")
            }
            Problem::SystemUiDown => {
                "La pantalla del sistema (barra de estado y ajustes rápidos) no está funcionando."
                    .to_string()
            }
            Problem::KeyboardInvalid(pkg) => format!(
                "El teclado que usas ({pkg}) ya no está disponible, así que no podrías escribir."
            ),
            Problem::NewCrash { process, count } => {
                let veces = if *count == 1 { "vez" } else { "veces" };
                format!("{process} se ha cerrado de golpe {count} {veces} después de los cambios.")
            }
            Problem::DeviceLost => "Se perdió la conexión con el móvil.".to_string(),
        }
    }
}

/// Resultado de la comprobación después de un lote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostCheck {
    pub problems: Vec<Problem>,
}

impl PostCheck {
    pub fn ok(&self) -> bool {
        self.problems.is_empty()
    }
}

fn lost() -> PostCheck {
    PostCheck {
        problems: vec![Problem::DeviceLost],
    }
}

/// Lectura que vale como «no hay salida» cuando la orden falla sin perder el móvil
/// (`pm path` y `pidof` salen con 1 si no encuentran nada). `Err` = no se puede comprobar.
fn read_or_empty(adb: &Adb, argv: &[&str]) -> Result<String, ()> {
    match adb.shell_read(argv) {
        Ok(s) => Ok(s),
        Err(AdbError::Failed { .. }) => Ok(String::new()),
        Err(_) => Err(()),
    }
}

/// Comprueba el móvil después de un lote. `crash_baseline` es la salida de
/// `logcat -d -b crash` guardada antes de empezar.
pub fn postcheck(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    crash_baseline: &str,
) -> PostCheck {
    let mut problems = Vec::new();

    // 1. Piezas vitales que estaban instaladas y ya no están.
    let vital: BTreeSet<&str> = profile
        .untouchable
        .critical_bootloop_and_permissions
        .iter()
        .chain(&profile.common_untouchable.critical_bootloop_and_permissions)
        .map(|p| p.package.as_str())
        .filter(|p| original.packages.all.contains(*p))
        // Nombres sin punto (`android`) no se pueden consultar con `pm path`.
        .filter(|p| crate::adb::guard::is_package(p))
        .collect();
    for pkg in vital {
        match read_or_empty(adb, &["pm", "path", pkg]) {
            Ok(out) if out.trim().is_empty() => problems.push(Problem::VitalMissing(pkg.into())),
            Ok(_) => {}
            Err(()) => return lost(),
        }
    }

    // 2. Intocables desactivados (los que ya venían desactivados de fábrica no cuentan).
    let Ok(disabled_out) = adb.shell_read(&["pm", "list", "packages", "-d"]) else {
        return lost();
    };
    let disabled = parse_package_list(&disabled_out);
    for pkg in profile.all_untouchable() {
        if disabled.contains(&pkg) && !original.packages.disabled.contains(&pkg) {
            problems.push(Problem::VitalDisabled(pkg));
        }
    }

    // 3. La interfaz del sistema sigue viva.
    match read_or_empty(adb, &["pidof", "com.android.systemui"]) {
        Ok(out) if out.trim().is_empty() => problems.push(Problem::SystemUiDown),
        Ok(_) => {}
        Err(()) => return lost(),
    }

    // 4. El teclado predeterminado sigue instalado y activo.
    let Ok(ime) = adb.shell_read(&["settings", "get", "secure", "default_input_method"]) else {
        return lost();
    };
    let ime = ime.trim();
    let pkg_of = |v: &str| {
        v.split('/')
            .next()
            .filter(|k| !k.is_empty() && *k != "null")
            .map(str::to_string)
    };
    let was = default_keyboard(original).and_then(|v| pkg_of(&v));
    match pkg_of(ime) {
        Some(kb) => {
            let Ok(all) = adb.shell_read(&["pm", "list", "packages"]) else {
                return lost();
            };
            if !parse_package_list(&all).contains(&kb) || disabled.contains(&kb) {
                problems.push(Problem::KeyboardInvalid(kb));
            }
        }
        // Sin teclado predeterminado ahora, pero la copia original tenía uno.
        None => {
            if let Some(kb) = was {
                problems.push(Problem::KeyboardInvalid(kb));
            }
        }
    }

    // 5. Crashes nuevos de procesos vigilados.
    let Ok(log) = adb.shell_read(&["logcat", "-d", "-b", "crash"]) else {
        return lost();
    };
    let old: BTreeSet<String> = parse_crashes(crash_baseline)
        .into_iter()
        .map(|c| c.header)
        .collect();
    let mut seen = BTreeSet::new();
    let new: Vec<CrashEntry> = parse_crashes(&log)
        .into_iter()
        .filter(|c| !old.contains(&c.header) && seen.insert(c.header.clone()))
        .collect();
    for process in WATCHED_PROCESSES.iter().chain(&[UNKNOWN_PROCESS]) {
        let count = new.iter().filter(|c| c.process == *process).count();
        if count > 0 {
            problems.push(Problem::NewCrash {
                process: (*process).into(),
                count,
            });
        }
    }

    PostCheck { problems }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::DebloatPackage;
    use crate::snapshot::SettingSnapshot;
    use crate::test_support::{a57_snapshot, bundled_profile, vivo_profile, x500_snapshot};

    use Action::{Disable, Uninstall, UninstallOnPhone};

    const RUBIN: &str = "com.samsung.android.rubin.app";

    fn req(package: &str, action: Action) -> ChangeRequest {
        ChangeRequest {
            package: package.into(),
            action,
        }
    }

    /// Perfil, copia actual y copia original del A57 real.
    struct Fixture {
        profile: Profile,
        current: Snapshot,
        original: Option<Snapshot>,
    }

    impl Fixture {
        fn a57() -> Fixture {
            let s = a57_snapshot();
            Fixture {
                profile: bundled_profile("samsung-oneui"),
                original: Some(s.clone()),
                current: s,
            }
        }

        fn x500() -> Fixture {
            let s = x500_snapshot();
            Fixture {
                profile: vivo_profile(),
                original: Some(s.clone()),
                current: s,
            }
        }

        fn ctx(&self) -> WriteContext<'_> {
            WriteContext {
                profile: &self.profile,
                current: &self.current,
                original: self.original.as_ref(),
            }
        }

        fn check(&self, r: &ChangeRequest, plan: &[ChangeRequest]) -> Result<(), Rejection> {
            precheck(&self.ctx(), r, plan)
        }

        /// Mete un paquete en el Tier 1 del perfil y en el móvil (actual y original).
        fn add_to_tier1(&mut self, pkg: &str, policy: Option<&str>) {
            self.profile
                .debloat
                .tier_1_telemetry_and_active_cn_bloat
                .packages
                .push(DebloatPackage {
                    package: pkg.into(),
                    policy: policy.map(str::to_string),
                    ..Default::default()
                });
            self.install(pkg);
        }

        fn install(&mut self, pkg: &str) {
            self.current.packages.all.insert(pkg.into());
            if let Some(o) = self.original.as_mut() {
                o.packages.all.insert(pkg.into());
            }
        }

        fn set_default_keyboard(&mut self, value: &str) {
            for s in &mut self.current.settings {
                if s.key == "default_input_method" {
                    s.value = SettingValue::Value(value.into());
                    return;
                }
            }
            panic!("la copia no trae default_input_method");
        }
    }

    #[test]
    fn a57_baseline_accepts_a_disable_package() {
        let f = Fixture::a57();
        assert_eq!(f.check(&req(RUBIN, Disable), &[]), Ok(()));
    }

    #[test]
    fn rejects_without_original() {
        let mut f = Fixture::a57();
        f.original = None;
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::NoOriginalSnapshot)
        );
    }

    #[test]
    fn rejects_read_only_profile() {
        let mut f = Fixture::a57();
        f.profile.match_rules.models.clear();
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
    }

    #[test]
    fn rejects_when_the_phone_matched_another_profile() {
        let mut f = Fixture::a57();
        f.profile = bundled_profile("vivo-originos7");
        f.profile.match_rules.models.push("X500".into());
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
        f.profile = bundled_profile("samsung-oneui");
        f.current.profile_match = MatchResult::NoProfile;
        assert_eq!(
            f.check(&req(RUBIN, Disable), &[]),
            Err(Rejection::ReadOnlyDevice)
        );
    }

    #[test]
    fn rejects_untouchable() {
        let mut f = Fixture::a57();
        let pkg = "com.samsung.android.kgclient";
        assert_eq!(
            f.check(&req(pkg, Disable), &[]),
            Err(Rejection::Untouchable)
        );
        // Aunque se meta a mano en un tier.
        f.add_to_tier1(pkg, None);
        assert_eq!(
            f.check(&req(pkg, Uninstall), &[]),
            Err(Rejection::Untouchable)
        );
    }

    #[test]
    fn rejects_tier4_and_unknown() {
        let f = Fixture::a57();
        let keep = f.profile.debloat.tier_4_keep_or_restrict_only.packages[0]
            .package
            .clone();
        assert_eq!(f.check(&req(&keep, Disable), &[]), Err(Rejection::KeepTier));
        assert_eq!(
            f.check(&req("com.example.nada", Disable), &[]),
            Err(Rejection::NotInProfile)
        );
    }

    #[test]
    fn disable_policy_cannot_be_uninstalled() {
        let f = Fixture::a57();
        assert!(matches!(
            policy_action(&f.profile, RUBIN),
            Some((_, Disable))
        ));
        assert_eq!(
            f.check(&req(RUBIN, Uninstall), &[]),
            Err(Rejection::WrongAction)
        );
        assert_eq!(f.check(&req(RUBIN, Disable), &[]), Ok(()));
    }

    #[test]
    fn uninstall_policy_may_fall_back_to_disable() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.bloat", None);
        assert_eq!(
            policy_action(&f.profile, "com.example.bloat"),
            Some((1, Uninstall))
        );
        assert_eq!(f.check(&req("com.example.bloat", Uninstall), &[]), Ok(()));
        assert_eq!(f.check(&req("com.example.bloat", Disable), &[]), Ok(()));
    }

    #[test]
    fn policy_action_ignores_tier4_keep_and_unknown() {
        let f = Fixture::a57();
        let keep = &f.profile.debloat.tier_4_keep_or_restrict_only.packages[0].package;
        assert_eq!(policy_action(&f.profile, keep), None);
        assert_eq!(policy_action(&f.profile, "com.example.nada"), None);
    }

    #[test]
    fn vivo_appfilter_only_disable() {
        let mut f = Fixture::a57();
        f.add_to_tier1(APPFILTER, None);
        assert_eq!(
            f.check(&req(APPFILTER, Uninstall), &[]),
            Err(Rejection::AppfilterOnlyDisable)
        );
        assert_eq!(f.check(&req(APPFILTER, Disable), &[]), Ok(()));
    }

    #[test]
    fn browser_needs_another_browser() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.vivo.browser", None);
        // El A57 trae Chrome: se quita para probar el caso del único navegador.
        f.current.packages.all.remove("com.android.chrome");
        let r = req("com.vivo.browser", Uninstall);
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherBrowser));

        f.install("com.android.chrome");
        assert_eq!(f.check(&r, &[]), Ok(()));

        // Chrome en el mismo plan: no cuenta.
        let plan = [r.clone(), req("com.android.chrome", Disable)];
        assert_eq!(f.check(&r, &plan), Err(Rejection::NoOtherBrowser));

        // Chrome desactivado: tampoco cuenta.
        f.current
            .packages
            .disabled
            .insert("com.android.chrome".into());
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherBrowser));
    }

    #[test]
    fn chinese_browsers_without_the_word_need_another_browser() {
        for pkg in ["com.UCMobile", "com.tencent.mtt"] {
            let mut f = Fixture::a57();
            f.add_to_tier1(pkg, None);
            f.current.packages.all.remove("com.android.chrome");
            let r = req(pkg, Uninstall);
            assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherBrowser), "{pkg}");
            f.install("com.android.chrome");
            assert_eq!(f.check(&r, &[]), Ok(()), "{pkg}");
        }
    }

    fn setting(key: &str, value: &str) -> Tweak {
        Tweak::Setting {
            namespace: crate::profiles::Namespace::Global,
            key: key.into(),
            value: value.into(),
        }
    }

    fn appop(package: &str, op: AppOp, mode: AppOpMode) -> Tweak {
        Tweak::AppOp {
            package: package.into(),
            op,
            mode,
        }
    }

    #[test]
    fn tweak_setting_only_profile_flags() {
        let f = Fixture::x500();
        let ok = setting("package_verifier_enable", "0");
        assert_eq!(
            precheck_tweak(&f.ctx(), &ok, StepId::InstallerBypass),
            Ok(())
        );
        let wrong_value = setting("package_verifier_enable", "2");
        assert_eq!(
            precheck_tweak(&f.ctx(), &wrong_value, StepId::InstallerBypass),
            Err(Rejection::SettingNotInProfile)
        );
        assert_eq!(
            precheck_tweak(&f.ctx(), &ok, StepId::Notifications),
            Err(Rejection::SettingNotInProfile)
        );
    }

    #[test]
    fn tweak_common_rules() {
        let mut f = Fixture::x500();
        let t = setting("package_verifier_enable", "0");
        f.original = None;
        assert_eq!(
            precheck_tweak(&f.ctx(), &t, StepId::InstallerBypass),
            Err(Rejection::NoOriginalSnapshot)
        );
        let mut f = Fixture::x500();
        f.profile.match_rules.models.clear();
        assert_eq!(
            precheck_tweak(&f.ctx(), &t, StepId::InstallerBypass),
            Err(Rejection::ReadOnlyDevice)
        );
    }

    #[test]
    fn network_block_only_in_step_5_and_only_what_the_profile_lists() {
        let f = Fixture::x500();
        let block = |p: &str| Tweak::NetworkBlock { package: p.into() };
        const INSTALLER: &str = "com.android.packageinstaller";
        // Intocable como paquete, pero cortarle internet no lo cambia.
        assert!(f.profile.all_untouchable().contains(INSTALLER));
        assert_eq!(
            precheck_tweak(&f.ctx(), &block(INSTALLER), StepId::InstallerBypass),
            Ok(())
        );
        assert_eq!(
            precheck_tweak(&f.ctx(), &Tweak::Firewall, StepId::InstallerBypass),
            Ok(())
        );
        for step in [StepId::Debloat, StepId::Notifications, StepId::InstallApps] {
            assert_eq!(
                precheck_tweak(&f.ctx(), &block(INSTALLER), step),
                Err(Rejection::NotAllowedHere)
            );
            assert_eq!(
                precheck_tweak(&f.ctx(), &Tweak::Firewall, step),
                Err(Rejection::NotAllowedHere)
            );
        }
        // Una app que el perfil no nombra, no.
        assert_eq!(
            precheck_tweak(&f.ctx(), &block("com.iqoo.secure"), StepId::InstallerBypass),
            Err(Rejection::NotAllowedHere)
        );
        // Sin bloqueos en el perfil, tampoco se enciende el cortafuegos.
        let mut f = Fixture::x500();
        f.profile.settings.installer_network_block.clear();
        assert_eq!(
            precheck_tweak(&f.ctx(), &Tweak::Firewall, StepId::InstallerBypass),
            Err(Rejection::NotAllowedHere)
        );
    }

    #[test]
    fn tweak_extras_only_in_step_7() {
        let f = Fixture::x500();
        // Los extra del paso 7 solo valen en el paso 7 y para apps activas.
        let installed = "com.rosan.installer.x.revived";
        let extras = |p: &str| {
            [
                Tweak::NotificationPermission { package: p.into() },
                Tweak::BackgroundData {
                    package: p.into(),
                    uid: 10500,
                },
                appop(p, AppOp::UseFullScreenIntent, AppOpMode::Allow),
                appop(p, AppOp::ScheduleExactAlarm, AppOpMode::Allow),
                appop(p, AppOp::AutoRevokePermissionsIfUnused, AppOpMode::Ignore),
            ]
        };
        for t in extras(installed) {
            assert_eq!(
                precheck_tweak(&f.ctx(), &t, StepId::Notifications),
                Ok(()),
                "{t:?}"
            );
            for step in [StepId::InstallerBypass, StepId::Debloat] {
                assert_eq!(
                    precheck_tweak(&f.ctx(), &t, step),
                    Err(Rejection::NotAllowedHere),
                    "{t:?}"
                );
            }
        }
        for t in extras("com.example.nada") {
            assert_eq!(
                precheck_tweak(&f.ctx(), &t, StepId::Notifications),
                Err(Rejection::NotInstalled)
            );
        }
        // `allow` haría lo contrario, y en la limpieza no se usan estas operaciones.
        for (op, mode) in [
            (AppOp::AutoRevokePermissionsIfUnused, AppOpMode::Allow),
            (AppOp::UseFullScreenIntent, AppOpMode::Ignore),
        ] {
            for step in [StepId::Notifications, StepId::Debloat] {
                assert_eq!(
                    precheck_tweak(&f.ctx(), &appop(installed, op, mode), step),
                    Err(Rejection::NotAllowedHere)
                );
            }
        }
    }

    #[test]
    fn tweak_doze_needs_installed_app() {
        let f = Fixture::x500();
        let doze = |p: &str| Tweak::DozeAllow { package: p.into() };
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &doze("com.rosan.installer.x.revived"),
                StepId::Notifications
            ),
            Ok(())
        );
        assert_eq!(
            precheck_tweak(&f.ctx(), &doze("com.whatsapp"), StepId::Notifications),
            Err(Rejection::NotInstalled)
        );
        // Solo en los pasos 5 y 7.
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &doze("com.rosan.installer.x.revived"),
                StepId::Debloat
            ),
            Err(Rejection::NotAllowedHere)
        );
        // Desactivada = como no instalada.
        let mut f = Fixture::x500();
        f.current
            .packages
            .disabled
            .insert("com.rosan.installer.x.revived".into());
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &doze("com.rosan.installer.x.revived"),
                StepId::Notifications
            ),
            Err(Rejection::NotInstalled)
        );
        // AppOps `allow` sigue la misma regla.
        let f = Fixture::x500();
        let allow = appop(
            "com.rosan.installer.x.revived",
            AppOp::WakeLock,
            AppOpMode::Allow,
        );
        assert_eq!(
            precheck_tweak(&f.ctx(), &allow, StepId::Notifications),
            Ok(())
        );
    }

    #[test]
    fn tweak_ignore_only_listed_in_debloat() {
        let f = Fixture::x500();
        let ignore = |p: &str, op| appop(p, op, AppOpMode::Ignore);
        let epm = ignore("com.vivo.epm", AppOp::RunInBackground);
        assert_eq!(precheck_tweak(&f.ctx(), &epm, StepId::Debloat), Ok(()));
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &ignore("com.vivo.epm", AppOp::RunAnyInBackground),
                StepId::Debloat
            ),
            Ok(())
        );
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &ignore("com.vivo.abe", AppOp::RunInBackground),
                StepId::Debloat
            ),
            Err(Rejection::Untouchable)
        );
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &ignore("com.example.nada", AppOp::RunInBackground),
                StepId::Debloat
            ),
            Err(Rejection::NotInProfile)
        );
        assert_eq!(
            precheck_tweak(&f.ctx(), &epm, StepId::Notifications),
            Err(Rejection::NotAllowedHere)
        );
        assert_eq!(
            precheck_tweak(
                &f.ctx(),
                &ignore("com.vivo.epm", AppOp::WakeLock),
                StepId::Debloat
            ),
            Err(Rejection::NotAllowedHere)
        );
        // `deny` y `default` solo los usa la restauración.
        for mode in [AppOpMode::Deny, AppOpMode::Default] {
            assert_eq!(
                precheck_tweak(
                    &f.ctx(),
                    &appop("com.vivo.epm", AppOp::RunInBackground, mode),
                    StepId::Debloat
                ),
                Err(Rejection::NotAllowedHere)
            );
        }
    }

    #[test]
    fn tweak_ime_only_gboard() {
        let mut f = Fixture::x500();
        let vivo_ime = "com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService";
        for t in [
            Tweak::DefaultIme {
                id: vivo_ime.into(),
            },
            Tweak::EnableIme {
                id: vivo_ime.into(),
            },
        ] {
            assert_eq!(
                precheck_tweak(&f.ctx(), &t, StepId::InstallApps),
                Err(Rejection::NotAllowedHere)
            );
        }
        let gboard = "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME";
        let t = Tweak::DefaultIme { id: gboard.into() };
        // Gboard todavía no está en el móvil.
        assert_eq!(
            precheck_tweak(&f.ctx(), &t, StepId::InstallApps),
            Err(Rejection::NotInstalled)
        );
        f.current
            .packages
            .all
            .insert("com.google.android.inputmethod.latin".into());
        assert_eq!(precheck_tweak(&f.ctx(), &t, StepId::InstallApps), Ok(()));
        // Instalado pero desactivado no vale: no se puede usar de teclado.
        f.current
            .packages
            .disabled
            .insert("com.google.android.inputmethod.latin".into());
        assert_eq!(
            precheck_tweak(&f.ctx(), &t, StepId::InstallApps),
            Err(Rejection::NotInstalled)
        );
        f.current
            .packages
            .disabled
            .remove("com.google.android.inputmethod.latin");
        assert_eq!(
            precheck_tweak(&f.ctx(), &t, StepId::Notifications),
            Err(Rejection::NotAllowedHere)
        );
        // El Gboard modificado termina igual.
        f.current
            .packages
            .all
            .insert("mod.gboard.com.google.android.inputmethod.latin".into());
        let modded = Tweak::EnableIme {
            id: "mod.gboard.com.google.android.inputmethod.latin/.LatinIME".into(),
        };
        assert_eq!(
            precheck_tweak(&f.ctx(), &modded, StepId::InstallApps),
            Ok(())
        );
    }

    #[test]
    fn appfilter_freeze_is_allowed_only_as_disable() {
        let f = Fixture::x500();
        assert_eq!(f.check(&req(APPFILTER, Disable), &[]), Ok(()));
        assert_eq!(
            f.check(&req(APPFILTER, Uninstall), &[]),
            Err(Rejection::AppfilterOnlyDisable)
        );
        // Sin la regla del perfil (Samsung), no está en ningún Tier: no se toca.
        let a = Fixture::a57();
        assert_eq!(
            a.check(&req(APPFILTER, Disable), &[]),
            Err(Rejection::NotInProfile)
        );
    }

    #[test]
    fn policy_uninstall_on_phone() {
        let f = Fixture::x500();
        assert_eq!(
            policy_action(&f.profile, "com.taobao.taobao"),
            Some((2, UninstallOnPhone))
        );
        // Desinstalar por ADB no vale para ellas: OriginOS 7 lo rechaza.
        assert_eq!(
            f.check(&req("com.taobao.taobao", Uninstall), &[]),
            Err(Rejection::WrongAction)
        );
        // Desactivarla (lo que pasa si el usuario no acepta) sí está permitido.
        assert_eq!(f.check(&req("com.taobao.taobao", Disable), &[]), Ok(()));
        assert_eq!(
            f.check(&req("com.taobao.taobao", UninstallOnPhone), &[]),
            Ok(())
        );
        // Mismas reglas que Uninstall: un intocable nunca.
        assert_eq!(
            f.check(&req("com.vivo.pem", UninstallOnPhone), &[]),
            Err(Rejection::Untouchable)
        );
        // Una app que no es de /data/preload no admite esta acción.
        assert_eq!(
            f.check(&req("com.vivo.epm", UninstallOnPhone), &[]),
            Err(Rejection::WrongAction)
        );
        assert_eq!(
            serde_json::to_string(&UninstallOnPhone).unwrap(),
            "\"uninstall_on_phone\""
        );
    }

    #[test]
    fn vivo_preload_apps_are_all_uninstalled_on_the_phone() {
        let f = Fixture::x500();
        let n = f
            .profile
            .debloat
            .tiers()
            .iter()
            .flat_map(|(t, _)| &t.packages)
            .filter(|p| {
                p.notes
                    .as_deref()
                    .is_some_and(|n| n.contains("/data/preload"))
            })
            .inspect(|p| {
                assert_eq!(
                    policy_action(&f.profile, &p.package).map(|(_, a)| a),
                    Some(UninstallOnPhone),
                    "{}",
                    p.package
                )
            })
            .count();
        assert_eq!(n, 44);
    }

    #[test]
    fn uninstall_on_phone_keeps_browser_and_keyboard_rules() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.chinabrowser", Some("UNINSTALL_ON_PHONE"));
        // El A57 trae Chrome: se quita para probar el caso del único navegador.
        f.current.packages.all.remove("com.android.chrome");
        assert_eq!(
            f.check(&req("com.example.chinabrowser", UninstallOnPhone), &[]),
            Err(Rejection::NoOtherBrowser)
        );
        f.add_to_tier1("com.sohu.inputmethod.sogou", Some("UNINSTALL_ON_PHONE"));
        f.install("com.sohu.inputmethod.sogou");
        f.set_default_keyboard("com.sohu.inputmethod.sogou/.SogouIME");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", UninstallOnPhone), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn x500_real_phone_accepts_its_lists() {
        let f = Fixture::x500();
        assert_eq!(f.check(&req("com.vivo.epm", Uninstall), &[]), Ok(()));
        // Iceraven cuenta como otro navegador.
        assert_eq!(f.check(&req("com.vivo.browser", Uninstall), &[]), Ok(()));
        // Las apps chinas preinstaladas (/data/preload) las desinstala el usuario en el móvil.
        assert_eq!(
            f.check(&req("com.taobao.taobao", UninstallOnPhone), &[]),
            Ok(())
        );
        assert_eq!(
            f.check(&req("com.vivo.vhome", UninstallOnPhone), &[]),
            Ok(())
        );
        // Teclado predeterminado de Vivo y paquetes sin clasificar: nunca.
        assert_eq!(
            f.check(&req("com.vivo.ai.ime.nex", Disable), &[]),
            Err(Rejection::NotInProfile)
        );
        assert_eq!(
            f.check(&req("com.vivo.pem", Disable), &[]),
            Err(Rejection::Untouchable)
        );
    }

    #[test]
    fn keyboard_rule_accepts_modified_gboard() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.install("dev.jason.com.google.android.inputmethod.latin");
        f.set_default_keyboard("dev.jason.com.google.android.inputmethod.latin/.LatinIME");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Ok(())
        );
    }

    #[test]
    fn keyboard_rule_blocks_removing_the_default() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.set_default_keyboard("com.sohu.inputmethod.sogou/.SogouIME");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn keyboard_rule_blocks_when_the_default_is_in_the_plan_or_unusable() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.install("dev.jason.com.google.android.inputmethod.latin");
        f.set_default_keyboard("dev.jason.com.google.android.inputmethod.latin/.LatinIME");
        let r = req("com.sohu.inputmethod.sogou", Uninstall);
        let plan = [
            r.clone(),
            req("dev.jason.com.google.android.inputmethod.latin", Disable),
        ];
        assert_eq!(f.check(&r, &plan), Err(Rejection::NoOtherKeyboard));

        f.current
            .packages
            .disabled
            .insert("dev.jason.com.google.android.inputmethod.latin".into());
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherKeyboard));

        f.current
            .packages
            .all
            .remove("dev.jason.com.google.android.inputmethod.latin");
        assert_eq!(f.check(&r, &[]), Err(Rejection::NoOtherKeyboard));
    }

    #[test]
    fn keyboard_rule_blocks_the_default_even_without_a_keyboard_name() {
        let mut f = Fixture::a57();
        // Un teclado con un nombre que no parece de teclado, puesto como predeterminado.
        f.add_to_tier1("com.example.typing", None);
        f.set_default_keyboard("com.example.typing/.Service");
        assert_eq!(
            f.check(&req("com.example.typing", Uninstall), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
        assert_eq!(
            f.check(&req("com.example.typing", Disable), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn keyboard_rule_blocks_when_the_default_is_unknown() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.sohu.inputmethod.sogou", None);
        f.current
            .settings
            .retain(|s: &SettingSnapshot| s.key != "default_input_method");
        assert_eq!(
            f.check(&req("com.sohu.inputmethod.sogou", Uninstall), &[]),
            Err(Rejection::NoOtherKeyboard)
        );
    }

    #[test]
    fn qualcomm_skipped_on_mediatek() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.qualcomm.qti.example", None);
        f.add_to_tier1("com.qti.example", None);
        f.current.device.soc = Soc::Qualcomm;
        assert_eq!(
            f.check(&req("com.qualcomm.qti.example", Uninstall), &[]),
            Ok(())
        );
        f.current.device.soc = Soc::MediaTek;
        assert_eq!(
            f.check(&req("com.qualcomm.qti.example", Uninstall), &[]),
            Err(Rejection::QualcommOnMediaTek)
        );
        assert_eq!(
            f.check(&req("com.qti.example", Uninstall), &[]),
            Err(Rejection::QualcommOnMediaTek)
        );
    }

    #[test]
    fn package_missing_from_original_is_rejected() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.nuevo", None);
        f.original
            .as_mut()
            .unwrap()
            .packages
            .all
            .remove("com.example.nuevo");
        assert_eq!(
            f.check(&req("com.example.nuevo", Uninstall), &[]),
            Err(Rejection::NotInOriginal)
        );
    }

    #[test]
    fn package_uninstalled_for_user0_in_original_is_known_to_it() {
        let mut f = Fixture::a57();
        f.add_to_tier1("com.example.viejo", None);
        let o = f.original.as_mut().unwrap();
        o.packages.all.remove("com.example.viejo");
        o.packages
            .uninstalled_user0
            .insert("com.example.viejo".into());
        assert_eq!(f.check(&req("com.example.viejo", Disable), &[]), Ok(()));
    }

    #[test]
    fn from_lists_reports_state() {
        let f = Fixture::a57();
        let l = &f.current.packages;
        let disabled = l.disabled.iter().next().unwrap();
        let st = PackageState::from_lists(l, disabled).unwrap();
        assert!(st.installed && st.disabled);
        assert_eq!(PackageState::from_lists(l, "com.example.nada"), None);
        let mut l2 = l.clone();
        l2.uninstalled_user0.insert("com.example.fuera".into());
        let st = PackageState::from_lists(&l2, "com.example.fuera").unwrap();
        assert!(!st.installed && !st.disabled);
    }

    // --- post-check ---

    use crate::runner::{CommandOutput, FakeRunner};
    use crate::test_support::{fixture_runner, fx_in, key, SERIAL};
    use std::path::PathBuf;

    fn a57_runner(overrides: &[(&str, CommandOutput)]) -> FakeRunner {
        let r = fixture_runner(
            "a57",
            "samsung-oneui",
            &fx_in("a57", "getprop.txt"),
            true,
            overrides,
        );
        if !overrides
            .iter()
            .any(|(a, _)| *a == "pidof com.android.systemui")
        {
            r.on_ok(&key("pidof com.android.systemui"), "1234\n");
        }
        r
    }

    fn run_postcheck(r: &FakeRunner, baseline: &str) -> PostCheck {
        let adb = Adb::new(r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let profile = bundled_profile("samsung-oneui");
        postcheck(&adb, &profile, &a57_snapshot(), baseline)
    }

    fn crash_log(name: &str) -> String {
        fx_in("crash", name)
    }

    #[test]
    fn parses_java_and_native_crashes() {
        let java = parse_crashes(&crash_log("systemui_java.txt"));
        assert_eq!(java.len(), 1);
        assert_eq!(java[0].process, "com.android.systemui");
        assert!(java[0].header.contains("FATAL EXCEPTION: main"));
        let native = parse_crashes(&crash_log("system_server_native.txt"));
        assert_eq!(native.len(), 1);
        assert_eq!(native[0].process, "system_server");
        assert!(native[0].header.contains(">>> system_server <<<"));
        let both = format!(
            "{}{}",
            crash_log("systemui_java.txt"),
            crash_log("system_server_native.txt")
        );
        let procs: Vec<_> = parse_crashes(&both)
            .into_iter()
            .map(|c| c.process)
            .collect();
        assert_eq!(procs, ["com.android.systemui", "system_server"]);
        let sys = "12-13 20:00:00.000  900  900 E AndroidRuntime: *** FATAL EXCEPTION IN SYSTEM PROCESS: main\n";
        assert_eq!(parse_crashes(sys)[0].process, "system_server");
    }

    #[test]
    fn real_a57_crash_log_parses() {
        assert!(parse_crashes(&fx_in("a57", "logcat_crash.txt")).is_empty());
    }

    #[test]
    fn postcheck_passes_on_clean_a57() {
        let r = a57_runner(&[]);
        let pc = run_postcheck(&r, &fx_in("a57", "logcat_crash.txt"));
        assert_eq!(pc.problems, vec![]);
        assert!(pc.ok());
    }

    #[test]
    fn postcheck_flags_new_systemui_crash() {
        let r = a57_runner(&[(
            "logcat -d -b crash",
            CommandOutput::ok(&crash_log("systemui_java.txt")),
        )]);
        let pc = run_postcheck(&r, "");
        assert_eq!(
            pc.problems,
            vec![Problem::NewCrash {
                process: "com.android.systemui".into(),
                count: 1
            }]
        );
        assert!(!pc.ok());
    }

    #[test]
    fn old_crashes_do_not_count() {
        let log = crash_log("systemui_java.txt");
        let r = a57_runner(&[("logcat -d -b crash", CommandOutput::ok(&log))]);
        assert!(run_postcheck(&r, &log).ok());
    }

    #[test]
    fn unwatched_new_crash_is_ignored() {
        let log = crash_log("systemui_java.txt").replace("com.android.systemui", "com.example.app");
        let r = a57_runner(&[("logcat -d -b crash", CommandOutput::ok(&log))]);
        assert!(run_postcheck(&r, "").ok());
    }

    #[test]
    fn postcheck_flags_missing_vital() {
        let r = a57_runner(&[("pm path com.android.systemui", CommandOutput::ok(""))]);
        let pc = run_postcheck(&r, "");
        assert_eq!(
            pc.problems,
            vec![Problem::VitalMissing("com.android.systemui".into())]
        );
        // `pm path` sale con 1 cuando no existe el paquete.
        let r = a57_runner(&[("pm path com.android.systemui", CommandOutput::fail(1, ""))]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![Problem::VitalMissing("com.android.systemui".into())]
        );
    }

    #[test]
    fn postcheck_flags_disabled_vital_and_dead_systemui() {
        let d = format!(
            "{}package:com.android.systemui\n",
            fx_in("a57", "pm_list_d.txt")
        );
        let r = a57_runner(&[
            ("pm list packages -d", CommandOutput::ok(&d)),
            ("pidof com.android.systemui", CommandOutput::fail(1, "")),
        ]);
        let pc = run_postcheck(&r, "");
        assert_eq!(
            pc.problems,
            vec![
                Problem::VitalDisabled("com.android.systemui".into()),
                Problem::SystemUiDown
            ]
        );
    }

    #[test]
    fn postcheck_flags_bad_keyboard() {
        let d = format!(
            "{}package:com.example.userapp083\n",
            fx_in("a57", "pm_list_d.txt")
        );
        let r = a57_runner(&[("pm list packages -d", CommandOutput::ok(&d))]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![Problem::KeyboardInvalid("com.example.userapp083".into())]
        );
        let r = a57_runner(&[(
            "settings get secure default_input_method",
            CommandOutput::ok("com.example.fantasma/.Ime\n"),
        )]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![Problem::KeyboardInvalid("com.example.fantasma".into())]
        );
    }

    #[test]
    fn postcheck_device_lost() {
        for args in ["pm path com.android.systemui", "logcat -d -b crash"] {
            let r = a57_runner(&[(args, CommandOutput::fail(1, "error: device offline"))]);
            assert_eq!(run_postcheck(&r, "").problems, vec![Problem::DeviceLost]);
        }
    }

    #[test]
    fn problem_serializes_adjacently_and_has_spanish_text() {
        let p = Problem::NewCrash {
            process: "system_server".into(),
            count: 2,
        };
        assert_eq!(
            serde_json::to_string(&p).unwrap(),
            r#"{"kind":"new_crash","detail":{"process":"system_server","count":2}}"#
        );
        assert_eq!(
            serde_json::to_string(&Problem::SystemUiDown).unwrap(),
            r#"{"kind":"system_ui_down"}"#
        );
        assert_eq!(
            p.message_es(),
            "system_server se ha cerrado de golpe 2 veces después de los cambios."
        );
        assert!(Problem::NewCrash {
            process: "x".into(),
            count: 1
        }
        .message_es()
        .contains("1 vez "));
        assert_eq!(
            Problem::VitalMissing("a.b".into()).message_es(),
            "Ha desaparecido una pieza vital del sistema: a.b."
        );
        let pc = PostCheck {
            problems: vec![Problem::DeviceLost],
        };
        let back: PostCheck = serde_json::from_str(&serde_json::to_string(&pc).unwrap()).unwrap();
        assert_eq!(back, pc);
    }

    #[test]
    fn crash_block_without_process_is_unknown_and_red() {
        let log = "12-13 20:00:00.000  9  9 E AndroidRuntime: FATAL EXCEPTION: main\n12-13 20:00:00.001  9  9 E AndroidRuntime: java.lang.Error\n";
        let c = parse_crashes(log);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].process, UNKNOWN_PROCESS);
        let r = a57_runner(&[("logcat -d -b crash", CommandOutput::ok(log))]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![Problem::NewCrash {
                process: "desconocido".into(),
                count: 1
            }]
        );
    }

    #[test]
    fn consecutive_blocks_do_not_borrow_process() {
        let log = "12-13 20:00:00.000  9  9 E AndroidRuntime: FATAL EXCEPTION: a\n12-13 20:00:01.000  9  9 E AndroidRuntime: FATAL EXCEPTION: main\n12-13 20:00:01.001  9  9 E AndroidRuntime: Process: com.android.systemui, PID: 9\n";
        let c: Vec<_> = parse_crashes(log).into_iter().map(|c| c.process).collect();
        assert_eq!(c, ["desconocido", "com.android.systemui"]);
        let r = a57_runner(&[("logcat -d -b crash", CommandOutput::ok(log))]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![
                Problem::NewCrash {
                    process: "com.android.systemui".into(),
                    count: 1
                },
                Problem::NewCrash {
                    process: "desconocido".into(),
                    count: 1
                }
            ]
        );
    }

    #[test]
    fn empty_keyboard_is_red_only_if_original_had_one() {
        let r = a57_runner(&[(
            "settings get secure default_input_method",
            CommandOutput::ok("null\n"),
        )]);
        assert_eq!(
            run_postcheck(&r, "").problems,
            vec![Problem::KeyboardInvalid("com.example.userapp083".into())]
        );
        // Original sin teclado: no hay nada que exigir.
        let mut orig = a57_snapshot();
        orig.settings.retain(|s| s.key != "default_input_method");
        let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        let profile = bundled_profile("samsung-oneui");
        assert!(postcheck(&adb, &profile, &orig, "").ok());
    }

    #[test]
    fn serializes_as_plain_strings() {
        assert_eq!(serde_json::to_string(&Uninstall).unwrap(), "\"uninstall\"");
        assert_eq!(
            serde_json::to_string(&Rejection::NoOtherKeyboard).unwrap(),
            "\"no_other_keyboard\""
        );
        for r in [
            Rejection::NoOriginalSnapshot,
            Rejection::ReadOnlyDevice,
            Rejection::Untouchable,
            Rejection::NotInProfile,
            Rejection::KeepTier,
            Rejection::WrongAction,
            Rejection::NotInOriginal,
            Rejection::AppfilterOnlyDisable,
            Rejection::NoOtherBrowser,
            Rejection::NoOtherKeyboard,
            Rejection::QualcommOnMediaTek,
        ] {
            assert!(!r.message_es().is_empty());
        }
    }
}
