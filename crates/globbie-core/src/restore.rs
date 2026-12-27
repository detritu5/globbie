//! Deshacer cambios del historial: cada paquete vuelve al estado de la copia original
//! (`original_snapshot.json`), leyendo antes y después el estado real del móvil. Mismas
//! reglas que la limpieza: móvil correcto, lotes de `BATCH_SIZE` y post-check tras cada lote.

use std::collections::BTreeMap;
use std::io;

use serde::{Deserialize, Serialize};

use crate::adb::{Adb, AdbError, AppOpMode, DataList, PackageState, WriteCommand};
use crate::debloat::{
    attempt, check_batch, check_device, detail_of, Attempt, StopReason, BATCH_SIZE,
};
use crate::journal::{
    ChangeEntry, ChangeStatus, InstallEntry, Journal, RestoreEntry, TweakEntry, TweakStatus,
};
use crate::profiles::{Namespace, Profile};
use crate::safety::{Action, PostCheck};
use crate::session::now_rfc3339;
use crate::snapshot::{SettingValue, Snapshot};
use crate::tweaks::{
    original_state, package_info, read_raw_state, read_setting, DataPolicy, Tweak, TweakState,
    UNCHANGED,
};

/// Qué se restaura: un cambio (`id`), un lote o todo lo que Globbie cambió.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum RestoreTarget {
    Change(u64),
    Batch(u64),
    All,
}

impl RestoreTarget {
    fn covers(&self, c: &ChangeEntry) -> bool {
        match self {
            RestoreTarget::Change(id) => c.id == *id,
            RestoreTarget::Batch(b) => c.batch == *b,
            RestoreTarget::All => true,
        }
    }
}

/// Opciones de la restauración.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RestoreOptions {
    /// «Restaurar todo» también desinstala las apps que instaló Globbie (y que no estaban en
    /// la copia original). Por defecto se quedan.
    pub uninstall_installed: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct RestoreOutcome {
    /// Paquetes y ajustes (con su frase en español) que han quedado como en la copia original.
    pub restored: Vec<String>,
    /// Paquete (o ajuste) y motivo, en español.
    pub failed: Vec<(String, String)>,
    pub postcheck: Option<PostCheck>,
    pub stopped: Option<StopReason>,
}

/// Lo que pasó al restaurar un paquete.
enum Step {
    /// Terminado: `ok` si quedó como en la copia original. `wrote`: se mandó alguna orden.
    Finished {
        ok: bool,
        detail: String,
        wrote: bool,
    },
    /// Se perdió el móvil.
    Lost,
}

fn finished(ok: bool, detail: impl Into<String>, wrote: bool) -> Step {
    Step::Finished {
        ok,
        detail: detail.into(),
        wrote,
    }
}

/// `state` coincide con `target` (el de la copia original). Si no está instalado, no hay más.
fn matches(state: PackageState, target: PackageState) -> bool {
    state.installed == target.installed && (!target.installed || state.disabled == target.disabled)
}

/// Qué decir cuando una app desinstalada en el móvil no vuelve con `install-existing`.
const NEEDS_STORE_ES: &str =
    "Hay que volver a instalarla desde una tienda (V-Appstore o Play Store)";

/// Lleva un paquete al estado de la copia original. Solo manda `install-existing` si en la
/// copia estaba instalado, y `disable-user` si en la copia estaba desactivado: nunca quita nada.
/// Un intocable del perfil (también los comunes) no se desactiva nunca, ni aunque la copia
/// original diga que estaba desactivado.
fn restore_one(adb: &Adb, profile: &Profile, original: &Snapshot, change: &ChangeEntry) -> Step {
    let pkg = change.package.as_str();
    // Manda la copia original, aunque el historial diga otra cosa.
    let Some(target) = PackageState::from_lists(&original.packages, pkg) else {
        return finished(
            false,
            "Este paquete no está en la copia original del móvil, así que no se toca.",
            false,
        );
    };
    let mut state = match adb.package_state(pkg) {
        Ok(st) => st,
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        Err(e) => {
            return finished(
                false,
                format!("No se pudo leer el estado del paquete: {e}"),
                false,
            )
        }
    };
    if matches(state, target) {
        return finished(true, "Ya estaba como en la copia original.", false);
    }

    let mut outputs = Vec::new();
    let mut wrote = false;
    let mut send = |cmd: WriteCommand, outputs: &mut Vec<String>| -> Result<PackageState, Step> {
        wrote = true;
        match attempt(adb, &cmd, outputs) {
            Attempt::State(st) => Ok(st),
            Attempt::Lost => Err(Step::Lost),
            Attempt::Unreadable(e) => Err(finished(
                false,
                format!("No se pudo leer el estado del paquete después de restaurarlo: {e}"),
                true,
            )),
        }
    };
    let package = pkg.to_string();
    if target.installed && !state.installed {
        state = match send(
            WriteCommand::InstallExisting {
                package: package.clone(),
            },
            &mut outputs,
        ) {
            Ok(st) => st,
            Err(step) => return step,
        };
    }
    if target.installed && state.installed && state.disabled != target.disabled {
        if target.disabled && profile.all_untouchable().contains(pkg) {
            // `outputs` no está vacío si ya se mandó `install-existing`.
            return finished(
                false,
                "Es una pieza vital del sistema: Globbie no la desactiva nunca, tampoco al restaurar.",
                !outputs.is_empty(),
            );
        }
        let cmd = if target.disabled {
            WriteCommand::Disable { package }
        } else {
            WriteCommand::Enable { package }
        };
        state = match send(cmd, &mut outputs) {
            Ok(st) => st,
            Err(step) => return step,
        };
    }

    if matches(state, target) {
        return finished(true, "Restaurado como en la copia original.", wrote);
    }
    let detail = if !target.installed {
        "En la copia original no estaba instalado y al restaurar no se quita nada.".to_string()
    } else if change.action == Action::UninstallOnPhone && !state.installed {
        // Android ya no guarda el APK de una app de `/data/preload` que el usuario desinstaló.
        NEEDS_STORE_ES.to_string()
    } else {
        let said = detail_of(&outputs);
        if said.is_empty() {
            "El móvil no ha vuelto al estado de la copia original.".to_string()
        } else {
            format!("El móvil no ha vuelto al estado de la copia original: {said}")
        }
    };
    finished(false, detail, wrote)
}

/// Cambios del objetivo que `restore` tocaría, del más antiguo al más nuevo: los que siguen
/// sin restaurar y en `Pending`, `Done` o `Failed` (`Protected` nunca cambió nada). Vacío si
/// no hay nada que restaurar (id desconocido, solo protegidos o ya restaurados).
pub fn restorable(journal: &Journal, target: RestoreTarget) -> Vec<ChangeEntry> {
    journal
        .changes()
        .into_iter()
        .filter(|c| target.covers(c))
        .filter(|c| {
            matches!(
                c.status,
                ChangeStatus::Pending | ChangeStatus::Done { .. } | ChangeStatus::Failed { .. }
            )
        })
        .filter(|c| !journal.restored(c.id))
        .collect()
}

/// Ajustes del objetivo que `restore` tocaría, del más antiguo al más nuevo: los que siguen sin
/// restaurar, sea cual sea su estado (el móvil pudo cambiar en `Pending` y en `Failed`).
pub fn restorable_tweaks(journal: &Journal, target: RestoreTarget) -> Vec<TweakEntry> {
    journal
        .tweaks()
        .into_iter()
        .filter(|t| match target {
            RestoreTarget::Change(id) => t.id == id,
            RestoreTarget::Batch(b) => t.batch == b,
            RestoreTarget::All => true,
        })
        .filter(|t| !journal.restored(t.id))
        .collect()
}

/// Apps instaladas por Globbie que «Restaurar todo» puede desinstalar: sin repetir, ni las que
/// ya estaban en la copia original (aunque fuera quitadas solo para el usuario 0) ni los
/// intocables del perfil, y sin restaurar. Del más nuevo al más antiguo.
pub fn restorable_installs(
    journal: &Journal,
    profile: &Profile,
    original: &Snapshot,
) -> Vec<InstallEntry> {
    let untouchable = profile.all_untouchable();
    let mut seen = std::collections::BTreeSet::new();
    journal
        .installs()
        .into_iter()
        .rev()
        .filter(|i| !journal.restored(i.id))
        .filter(|i| PackageState::from_lists(&original.packages, &i.package).is_none())
        .filter(|i| !untouchable.contains(i.package.as_str()))
        .filter(|i| seen.insert(i.package.clone()))
        .collect()
}

/// Apps que instaló Globbie en el lote `batch` y que «Restaurar» quitaría (las que se anotaron
/// con lote) sin restaurar todavía. Cuenta la última línea de cada paquete.
pub fn batch_installs(journal: &Journal, batch: u64) -> Vec<InstallEntry> {
    let mut last: BTreeMap<String, InstallEntry> = BTreeMap::new();
    for i in journal.installs() {
        last.insert(i.package.clone(), i);
    }
    last.into_values()
        .filter(|i| i.batch == Some(batch) && !journal.restored(i.id))
        .collect()
}

/// Apps que se desinstalan al restaurar `target`: con `uninstall_installed`, en «todo», todas
/// las que instaló Globbie; además, siempre, las del lote restaurado (o, en «todo», las del lote
/// de la última alerta roja), para que esa alerta se pueda resolver. Nunca una que estaba en la
/// copia original ni una intocable.
pub fn installs_to_restore(
    journal: &Journal,
    profile: &Profile,
    original: &Snapshot,
    target: RestoreTarget,
    opts: RestoreOptions,
) -> Vec<InstallEntry> {
    let mut out = if opts.uninstall_installed && target == RestoreTarget::All {
        restorable_installs(journal, profile, original)
    } else {
        Vec::new()
    };
    let batch = match target {
        RestoreTarget::Batch(b) => Some(b),
        RestoreTarget::All => journal.alert_batch(),
        RestoreTarget::Change(_) => None,
    };
    if let Some(b) = batch {
        let untouchable = profile.all_untouchable();
        for i in batch_installs(journal, b).into_iter().rev() {
            let in_original = PackageState::from_lists(&original.packages, &i.package).is_some();
            if !in_original
                && !untouchable.contains(i.package.as_str())
                && !out.iter().any(|o| o.package == i.package)
            {
                out.push(i);
            }
        }
    }
    out
}

/// Las órdenes que devuelven un ajuste a su estado original.
fn restore_commands(t: &Tweak, target: &TweakState) -> Result<Vec<WriteCommand>, String> {
    Ok(match (t, target) {
        (Tweak::Setting { namespace, key, .. }, TweakState::Setting(SettingValue::Absent)) => {
            vec![WriteCommand::SettingsDelete {
                namespace: *namespace,
                key: key.clone(),
            }]
        }
        (Tweak::Setting { namespace, key, .. }, TweakState::Setting(SettingValue::Value(v))) => {
            vec![WriteCommand::SettingsPut {
                namespace: *namespace,
                key: key.clone(),
                value: v.clone(),
            }]
        }
        (Tweak::DozeAllow { package }, TweakState::Doze { whitelisted }) => {
            let package = package.clone();
            vec![if *whitelisted {
                WriteCommand::DozeWhitelistAdd { package }
            } else {
                WriteCommand::DozeWhitelistRemove { package }
            }]
        }
        (Tweak::AppOp { package, op, .. }, TweakState::AppOp { mode }) => {
            let mode = AppOpMode::parse(mode).ok_or_else(|| {
                format!("El modo original del permiso («{mode}») no se reconoce.")
            })?;
            vec![WriteCommand::AppOpsSet {
                package: package.clone(),
                op: *op,
                mode,
            }]
        }
        (Tweak::EnableIme { id }, TweakState::Ime { enabled }) => vec![if *enabled {
            WriteCommand::ImeEnable { id: id.clone() }
        } else {
            WriteCommand::ImeDisable { id: id.clone() }
        }],
        // Primero se reactiva el teclado original y se pone como predeterminado; quitar
        // Gboard (otro ajuste, anterior en el historial) va después.
        (Tweak::DefaultIme { .. }, TweakState::DefaultIme { id: Some(orig) }) => vec![
            WriteCommand::ImeEnable { id: orig.clone() },
            WriteCommand::ImeSet { id: orig.clone() },
        ],
        (Tweak::DefaultIme { .. }, TweakState::DefaultIme { id: None }) => {
            return Err("En la copia original no había teclado predeterminado.".to_string())
        }
        (Tweak::Firewall, TweakState::Firewall { enabled }) => {
            vec![WriteCommand::FirewallChain3 { enabled: *enabled }]
        }
        (Tweak::NetworkBlock { package }, TweakState::Network { blocked }) => {
            vec![WriteCommand::PackageNetworking {
                package: package.clone(),
                enabled: !*blocked,
            }]
        }
        (Tweak::NotificationPermission { package }, TweakState::Permission { granted }) => {
            vec![WriteCommand::NotificationPermission {
                package: package.clone(),
                granted: *granted,
            }]
        }
        (Tweak::BackgroundData { uid, .. }, TweakState::BackgroundData { policy }) => {
            let set = |list, add| WriteCommand::BackgroundData {
                uid: *uid,
                list,
                add,
            };
            match policy {
                DataPolicy::Allowed => vec![set(DataList::Allowed, true)],
                DataPolicy::Denied => {
                    vec![set(DataList::Allowed, false), set(DataList::Denied, true)]
                }
                DataPolicy::Unset => vec![set(DataList::Allowed, false)],
            }
        }
        _ => return Err("El valor original guardado no corresponde a este ajuste.".to_string()),
    })
}

/// Lleva un ajuste a su valor original (el de la copia inicial; para AppOps, el de la primera
/// vez que Globbie lo cambió), leyendo antes y después el estado real del móvil.
fn restore_tweak(adb: &Adb, original: &Snapshot, journal: &Journal, entry: &TweakEntry) -> Step {
    let t = &entry.tweak;
    let target = original_state(t, original, journal).unwrap_or_else(|| entry.original.clone());
    // El móvil no llegó a guardar este permiso. Si ahora tiene otro valor lo eligió el usuario en
    // Ajustes (mismo sitio, la identidad de la app): no se le quita.
    if let (Tweak::AppOp { op, .. }, TweakStatus::Failed { detail }) = (t, &entry.status) {
        if op.per_uid() && detail == UNCHANGED {
            return finished(true, "El móvil no llegó a aplicar este ajuste.", false);
        }
    }
    // Android borra estos dos ajustes al desinstalar la app. Si se reinstaló, el UID antiguo
    // puede ser ya de otra app: no se toca.
    if let Tweak::NotificationPermission { package } | Tweak::BackgroundData { package, .. } = t {
        match package_info(adb, package) {
            Ok(None) => return finished(true, "La app ya no está instalada.", false),
            Ok(Some(i)) => {
                if matches!(t, Tweak::BackgroundData { uid, .. } if *uid != i.uid) {
                    return finished(
                        true,
                        "La app se ha reinstalado: Android ya borró este ajuste.",
                        false,
                    );
                }
            }
            Err(AdbError::DeviceLost(_)) => return Step::Lost,
            Err(e) => {
                return finished(
                    false,
                    format!("No se pudo leer el estado del ajuste: {e}"),
                    false,
                )
            }
        }
    }
    let now = match read_raw_state(adb, t) {
        Ok(s) => s,
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        Err(e) => {
            return finished(
                false,
                format!("No se pudo leer el estado del ajuste: {e}"),
                false,
            )
        }
    };
    if now == target {
        return finished(true, "Ya estaba como en la copia original.", false);
    }
    // Quitar un teclado que sigue siendo el predeterminado dejaría el móvil sin teclado.
    if let (Tweak::EnableIme { id }, TweakState::Ime { enabled: false }) = (t, &target) {
        match read_setting(adb, Namespace::Secure, "default_input_method") {
            Ok(SettingValue::Value(v)) if v == *id => {
                return finished(
                    false,
                    "Es el teclado predeterminado: antes hay que devolver el teclado original.",
                    false,
                )
            }
            Ok(_) => {}
            Err(AdbError::DeviceLost(_)) => return Step::Lost,
            Err(e) => {
                return finished(
                    false,
                    format!("No se pudo leer el teclado predeterminado: {e}"),
                    false,
                )
            }
        }
    }
    let commands = match restore_commands(t, &target) {
        Ok(c) => c,
        Err(detail) => return finished(false, detail, false),
    };
    let mut said = Vec::new();
    for cmd in &commands {
        match adb.shell_write(cmd) {
            Ok(out) => said.push(format!("{} {}", out.stdout.trim(), out.stderr.trim())),
            Err(AdbError::DeviceLost(_)) => return Step::Lost,
            Err(e) => said.push(e.to_string()),
        }
    }
    match read_raw_state(adb, t) {
        Ok(s) if s == target => finished(true, "Restaurado como en la copia original.", true),
        Ok(_) => finished(
            false,
            failure_detail("El móvil no ha vuelto al valor de la copia original", &said),
            true,
        ),
        Err(AdbError::DeviceLost(_)) => Step::Lost,
        Err(e) => finished(
            false,
            format!("No se pudo leer el estado del ajuste después de restaurarlo: {e}"),
            true,
        ),
    }
}

/// `base` y, si el móvil dijo algo, lo que dijo.
fn failure_detail(base: &str, said: &[String]) -> String {
    let said = detail_of(said);
    if said.is_empty() {
        format!("{base}.")
    } else {
        format!("{base}: {said}")
    }
}

/// Desinstala una app que instaló Globbie y comprueba que ha desaparecido.
fn restore_install(adb: &Adb, entry: &InstallEntry) -> Step {
    let pkg = entry.package.as_str();
    let read = |adb: &Adb| match adb.package_state(pkg) {
        Ok(st) => Ok(st),
        Err(AdbError::DeviceLost(_)) => Err(Step::Lost),
        Err(e) => Err(finished(
            false,
            format!("No se pudo leer el estado del paquete: {e}"),
            false,
        )),
    };
    let state = match read(adb) {
        Ok(st) => st,
        Err(step) => return step,
    };
    if !state.installed {
        return finished(true, "La app ya no estaba instalada.", false);
    }
    let mut said = Vec::new();
    match adb.shell_write(&WriteCommand::UninstallApp {
        package: pkg.to_string(),
    }) {
        Ok(out) => said.push(format!("{} {}", out.stdout.trim(), out.stderr.trim())),
        Err(AdbError::DeviceLost(_)) => return Step::Lost,
        Err(e) => said.push(e.to_string()),
    }
    match read(adb) {
        Ok(st) if !st.installed => finished(true, "App desinstalada.", true),
        Ok(_) => finished(false, failure_detail("La app sigue instalada", &said), true),
        Err(step) => match step {
            Step::Finished { detail, .. } => finished(false, detail, true),
            lost => lost,
        },
    }
}

/// Un elemento de la restauración.
enum Item {
    Change(ChangeEntry),
    Tweak(TweakEntry),
    Install(InstallEntry),
}

impl Item {
    fn id(&self) -> u64 {
        match self {
            Item::Change(c) => c.id,
            Item::Tweak(t) => t.id,
            Item::Install(i) => i.id,
        }
    }

    /// Cómo se llama en el resultado: paquete, o frase del ajuste.
    fn name(&self) -> String {
        match self {
            Item::Change(c) => c.package.clone(),
            Item::Tweak(t) => t.tweak.label_es(),
            Item::Install(i) => i.package.clone(),
        }
    }
}

/// Restaura los cambios del objetivo que siguen sin restaurar (`Pending`, `Done` o `Failed`:
/// en los tres el móvil pudo cambiar; `Protected` nunca cambió nada), del más
/// nuevo al más antiguo: primero los paquetes, luego los ajustes (por `id` descendente, así el
/// teclado original vuelve antes de quitar Gboard) y, solo en «Restaurar todo» con
/// `uninstall_installed`, las apps que instaló Globbie. En lotes de `BATCH_SIZE` con post-check después de cada lote. Cada
/// paquete vuelve al estado de `original`, leyendo antes el estado real del móvil.
///
/// Se para como la limpieza: otro móvil o una copia de otro móvil → `WrongDevice` sin escribir
/// nada; móvil perdido → `DeviceLost`; post-check con problemas → `RedAlert`. Si el historial no
/// se puede escribir, se hace antes el post-check de lo ya mandado y se para con
/// `JournalFailed` (o con la alerta roja si el post-check falla); se devuelve `Ok` con lo hecho.
pub fn restore(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    journal: &mut Journal,
    target: RestoreTarget,
    opts: RestoreOptions,
) -> io::Result<RestoreOutcome> {
    let mut outcome = RestoreOutcome::default();

    // El móvil conectado es el de la copia original, y nadie más.
    if let Some(reason) = check_device(adb, &original.serial) {
        outcome.stopped = Some(reason);
        return Ok(outcome);
    }
    // Crashes de antes, para que el post-check solo cuente los nuevos.
    let Ok(baseline) = adb.shell_read(&["logcat", "-d", "-b", "crash"]) else {
        outcome.stopped = Some(StopReason::DeviceLost);
        return Ok(outcome);
    };

    let mut todo: Vec<Item> = restorable(journal, target)
        .into_iter()
        .rev()
        .map(Item::Change)
        .collect();
    todo.extend(
        restorable_tweaks(journal, target)
            .into_iter()
            .rev()
            .map(Item::Tweak),
    );
    todo.extend(
        installs_to_restore(journal, profile, original, target, opts)
            .into_iter()
            .map(Item::Install),
    );
    // Una alerta roja al restaurar cubre todo el historial: hay que restaurarlo entero.
    let alert_batch = journal
        .changes()
        .iter()
        .map(|c| c.batch)
        .chain(journal.tweaks().iter().map(|t| t.batch))
        .chain(journal.installs().iter().filter_map(|i| i.batch))
        .max()
        .unwrap_or(0);

    for chunk in todo.chunks(BATCH_SIZE) {
        let mut wrote = false;
        for change in chunk {
            let step = match change {
                Item::Change(c) => restore_one(adb, profile, original, c),
                Item::Tweak(t) => restore_tweak(adb, original, journal, t),
                Item::Install(i) => restore_install(adb, i),
            };
            let (ok, detail, w) = match step {
                Step::Finished { ok, detail, wrote } => (ok, detail, wrote),
                Step::Lost => {
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
            };
            wrote |= w;
            let name = change.name();
            if ok {
                outcome.restored.push(name);
            } else {
                outcome.failed.push((name, detail.clone()));
            }
            let entry = RestoreEntry {
                of: change.id(),
                ts: now_rfc3339(),
                ok,
                detail,
            };
            if let Err(error) = journal.record_restore(&entry) {
                // Lo ya mandado en este lote se comprueba antes de parar.
                if wrote {
                    let (pc, stop) =
                        check_batch(adb, profile, original, &baseline, journal, alert_batch);
                    outcome.postcheck = Some(pc);
                    if stop.is_some() {
                        outcome.stopped = stop;
                        return Ok(outcome);
                    }
                }
                outcome.stopped = Some(StopReason::JournalFailed(error.to_string()));
                return Ok(outcome);
            }
        }
        let (pc, stop) = check_batch(adb, profile, original, &baseline, journal, alert_batch);
        outcome.postcheck = Some(pc);
        if stop.is_some() {
            outcome.stopped = stop;
            return Ok(outcome);
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::adb::PackageState;
    use crate::debloat::tests::{break_journal_on_first_write, Env, OMC, RUBIN, TEN};
    use crate::journal::{ChangeEntry, ChangeStatus};
    use crate::runner::CommandOutput;
    use crate::safety::{Action, Problem};
    use crate::test_support::{
        devices_ready, fx_in, key, SERIAL, VERB_INSTALL_EXISTING, VERB_UNINSTALL,
    };

    const MAPS: &str = "com.google.android.apps.maps";
    const MAPSAGENT: &str = "com.samsung.android.mapsagent";
    const CCINFO: &str = "com.sec.android.CcInfo";

    const ON: PackageState = PackageState {
        installed: true,
        disabled: false,
    };
    const OFF: PackageState = PackageState {
        installed: true,
        disabled: true,
    };
    const GONE: PackageState = PackageState {
        installed: false,
        disabled: false,
    };

    impl Env {
        fn restore(&self, target: RestoreTarget) -> RestoreOutcome {
            self.restore_from(&self.snap, target)
        }

        /// Restaura tomando `original` como copia original.
        fn restore_from(&self, original: &Snapshot, target: RestoreTarget) -> RestoreOutcome {
            let adb = Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
            let mut journal = self.journal();
            restore(
                &adb,
                &self.profile,
                original,
                &mut journal,
                target,
                RestoreOptions::default(),
            )
            .unwrap()
        }

        /// Escribe a mano un cambio en el historial (como si la app se hubiera cerrado).
        fn record(&self, id: u64, batch: u64, pkg: &str, action: Action, status: ChangeStatus) {
            let mut journal = self.journal();
            journal
                .record_change(&ChangeEntry {
                    id,
                    batch,
                    ts: "2026-12-13T12:00:00Z".into(),
                    session: "20261213-120000".into(),
                    package: pkg.into(),
                    name: None,
                    action,
                    original: ON,
                    status,
                })
                .unwrap();
        }
    }

    fn writes_after(env: &Env, n: usize) -> Vec<String> {
        env.sim.writes()[n..].to_vec()
    }

    #[test]
    fn restore_reinstalls_and_matches_original() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        assert_eq!(env.sim.state_of(RUBIN), Some(OFF));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(out.postcheck, Some(PostCheck { problems: vec![] }));
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        assert_eq!(
            writes_after(&env, n),
            [
                format!("pm enable --user 0 {RUBIN}"),
                format!("cmd package install-existing --user 0 {OMC}"),
            ]
        );
        let journal = env.journal();
        assert!(journal.changes().iter().all(|c| journal.restored(c.id)));

        // Lo restaurado ya no se vuelve a tocar.
        let n = env.sim.writes().len();
        let again = env.restore(RestoreTarget::All);
        assert!(again.restored.is_empty() && again.failed.is_empty());
        assert_eq!(env.sim.writes().len(), n);
    }

    #[test]
    fn restore_keeps_originally_disabled_package_disabled() {
        let env = Env::a57();
        // Maps venía desactivado de fábrica y su acción es quitarlo.
        assert!(env.snap.packages.disabled.contains(MAPS));
        env.apply(&[MAPS]);
        assert_eq!(env.sim.state_of(MAPS).map(|s| s.installed), Some(false));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPS.to_string()]);
        // Al volver, Android lo trae activado: hay que desactivarlo como estaba.
        assert_eq!(
            writes_after(&env, n),
            [
                format!("cmd package install-existing --user 0 {MAPS}"),
                format!("pm disable-user --user 0 {MAPS}"),
            ]
        );
        assert_eq!(env.sim.state_of(MAPS), Some(OFF));
    }

    #[test]
    fn restore_sends_disable_only_when_original_was_disabled() {
        let env = Env::a57();
        // OMC no se deja quitar y se desactiva (capa 2); mapsagent se quita.
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.apply(&[OMC, MAPSAGENT]);
        assert_eq!(env.sim.state_of(OMC), Some(OFF));
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored.len(), 2);
        let w = writes_after(&env, n);
        assert_eq!(
            w,
            [
                format!("cmd package install-existing --user 0 {MAPSAGENT}"),
                format!("pm enable --user 0 {OMC}"),
            ]
        );
        assert!(!w.iter().any(|c| c.starts_with("pm disable-user")));

        // Manda la copia original, no lo que diga el historial: si en ella estaba
        // desactivado, se deja desactivado.
        let env = Env::a57();
        env.apply(&[MAPSAGENT]);
        let mut original = env.snap.clone();
        original.packages.disabled.insert(MAPSAGENT.into());
        let n = env.sim.writes().len();
        let out = env.restore_from(&original, RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPSAGENT.to_string()]);
        assert_eq!(
            writes_after(&env, n),
            [
                format!("cmd package install-existing --user 0 {MAPSAGENT}"),
                format!("pm disable-user --user 0 {MAPSAGENT}"),
            ]
        );
    }

    #[test]
    fn restore_never_disables_an_untouchable() {
        const SYSUI: &str = "com.android.systemui";
        let env = Env::a57();
        assert!(env.profile.all_untouchable().contains(SYSUI));
        // Una copia original rara con systemui desactivado, y un cambio suyo en el historial:
        // restaurar no lo desactiva nunca.
        let mut original = env.snap.clone();
        original.packages.disabled.insert(SYSUI.into());
        env.record(1, 1, SYSUI, Action::Disable, ChangeStatus::Pending);
        let out = env.restore_from(&original, RestoreTarget::All);
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert_eq!(out.failed[0].0, SYSUI);
        assert!(out.failed[0].1.contains("vital"), "{}", out.failed[0].1);
        assert!(env.sim.writes().is_empty());
        assert_eq!(env.sim.state_of(SYSUI), Some(ON));
        let journal = env.journal();
        assert!(!journal.restored(1) && journal.restore_failed(1));
    }

    #[test]
    fn restore_skips_package_missing_from_original() {
        let env = Env::a57();
        env.apply(&[OMC]);
        let mut original = env.snap.clone();
        original.packages.all.remove(OMC);
        let n = env.sim.writes().len();
        let out = env.restore_from(&original, RestoreTarget::All);
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert_eq!(out.failed[0].0, OMC);
        assert!(
            out.failed[0].1.contains("copia original"),
            "{}",
            out.failed[0].1
        );
        assert_eq!(env.sim.writes().len(), n);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        let journal = env.journal();
        assert!(!journal.restored(journal.changes()[0].id));
    }

    #[test]
    fn restore_pending_change_works() {
        let env = Env::a57();
        // La app se cerró: OMC llegó a quitarse; con RUBIN la orden nunca salió.
        env.record(1, 1, OMC, Action::Uninstall, ChangeStatus::Pending);
        env.record(2, 1, RUBIN, Action::Disable, ChangeStatus::Pending);
        env.sim.set_state(OMC, GONE);

        let out = env.restore(RestoreTarget::Batch(1));
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert_eq!(
            env.sim.writes(),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        let journal = env.journal();
        assert!(journal.restored(1) && journal.restored(2));
    }

    #[test]
    fn restore_failed_change_returns_to_original() {
        let env = Env::a57();
        let failed = || ChangeStatus::Failed {
            detail: "adb tardó demasiado".into(),
        };
        // La orden llegó y OMC sí se quitó; la de RUBIN no cambió nada.
        env.record(1, 1, OMC, Action::Uninstall, failed());
        env.record(2, 1, RUBIN, Action::Disable, failed());
        env.sim.set_state(OMC, GONE);

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![RUBIN.to_string(), OMC.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(
            env.sim.writes(),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert_eq!(env.sim.state_of(RUBIN), Some(ON));
        let journal = env.journal();
        assert!(journal.restored(1) && journal.restored(2));
    }

    const STORE_TEXT: &str =
        "Hay que volver a instalarla desde una tienda (V-Appstore o Play Store)";

    fn removed_on_phone(env: &Env) {
        let done = ChangeStatus::Done {
            after: GONE,
            fallback: false,
        };
        env.record(1, 1, OMC, Action::UninstallOnPhone, done);
        env.sim.set_state(OMC, GONE);
    }

    #[test]
    fn restore_phone_uninstall_needs_store() {
        let env = Env::a57();
        removed_on_phone(&env);
        // Android ya no tiene el APK: `install-existing` no la trae de vuelta.
        env.sim.refuse(
            OMC,
            VERB_INSTALL_EXISTING,
            "Failure: package com.samsung.android.app.omcagent not found\n",
        );
        let out = env.restore(RestoreTarget::All);
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert_eq!(out.failed[0].0, OMC);
        assert_eq!(out.failed[0].1, STORE_TEXT);
        assert_eq!(
            env.sim.writes(),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
        assert!(env.journal().restore_failed(1));
    }

    #[test]
    fn restore_phone_uninstall_works_when_android_still_has_the_app() {
        let env = Env::a57();
        removed_on_phone(&env);
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(env.sim.state_of(OMC), Some(ON));
        assert!(env.journal().restored(1));
    }

    #[test]
    fn restore_skipped_phone_uninstall_enables_again() {
        let env = Env::a57();
        // El usuario no aceptó: la app se volvió a desactivar (`fallback`).
        let done = ChangeStatus::Done {
            after: OFF,
            fallback: true,
        };
        env.record(1, 1, OMC, Action::UninstallOnPhone, done);
        env.sim.set_state(OMC, OFF);
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert_eq!(env.sim.writes(), [format!("pm enable --user 0 {OMC}")]);
    }

    #[test]
    fn restore_never_picks_protected_changes() {
        let env = Env::a57();
        env.record(
            1,
            1,
            OMC,
            Action::Uninstall,
            ChangeStatus::Protected {
                detail: "Failure [-1000]".into(),
            },
        );
        // Aunque el estado real no coincida, un protegido no se toca.
        env.sim.set_state(OMC, GONE);
        let out = env.restore(RestoreTarget::All);
        assert!(out.restored.is_empty() && out.failed.is_empty());
        assert!(env.sim.writes().is_empty());
        assert!(!env.journal().restored(1));
    }

    #[test]
    fn restore_is_noop_when_already_original() {
        let env = Env::a57();
        env.apply(&[OMC]);
        // Alguien lo volvió a instalar a mano.
        env.sim.set_state(OMC, ON);
        let n = env.sim.writes().len();
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert_eq!(env.sim.writes().len(), n);
        let journal = env.journal();
        assert!(journal.restored(journal.changes()[0].id));
    }

    #[test]
    fn restore_batch_only_touches_that_batch() {
        let env = Env::a57();
        let applied = env.apply(&TEN);
        let (first, second) = (applied.batches[0], applied.batches[1]);
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::Batch(second));
        assert_eq!(out.restored, vec![TEN[9].to_string(), TEN[8].to_string()]);
        let w = writes_after(&env, n);
        assert_eq!(w.len(), 2);
        for pkg in &TEN[..8] {
            assert!(!w.iter().any(|c| c.ends_with(&format!(" {pkg}"))), "{pkg}");
        }
        let journal = env.journal();
        for c in journal.changes() {
            assert_eq!(journal.restored(c.id), c.batch == second, "{}", c.package);
        }

        // Un solo cambio del primer lote.
        let id = journal
            .changes()
            .into_iter()
            .find(|c| c.batch == first && c.package == OMC)
            .unwrap()
            .id;
        let n = env.sim.writes().len();
        let out = env.restore(RestoreTarget::Change(id));
        assert_eq!(out.restored, vec![OMC.to_string()]);
        assert_eq!(
            writes_after(&env, n),
            [format!("cmd package install-existing --user 0 {OMC}")]
        );
    }

    #[test]
    fn restore_all_goes_in_reverse_order() {
        let env = Env::a57();
        env.apply(&TEN);
        let n = env.sim.writes().len();
        let checks = env.postchecks();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, None);
        let reversed: Vec<String> = TEN.iter().rev().map(|s| s.to_string()).collect();
        assert_eq!(out.restored, reversed);
        let order: Vec<String> = writes_after(&env, n)
            .iter()
            .map(|c| c.rsplit(' ').next().unwrap().to_string())
            .collect();
        assert_eq!(order, reversed);
        // Diez cambios: dos lotes, dos post-checks.
        assert_eq!(env.postchecks() - checks, 2);
        for pkg in TEN {
            assert_eq!(env.sim.state_of(pkg), Some(ON), "{pkg}");
        }
    }

    #[test]
    fn restore_never_touches_unjournaled_packages() {
        // Ya quitado (CcInfo) y ya desactivado (rubin) antes de Globbie.
        let env = Env::with(&devices_ready(SERIAL), &[], |_, snap| {
            snap.packages.all.remove(CCINFO);
            snap.packages.uninstalled_user0.insert(CCINFO.into());
            snap.packages.disabled.insert(RUBIN.into());
        });
        env.apply(&[OMC, CCINFO, RUBIN, MAPSAGENT]);
        assert_eq!(env.journal().changes().len(), 2);
        let n = env.sim.writes().len();

        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.restored, vec![MAPSAGENT.to_string(), OMC.to_string()]);
        let w = writes_after(&env, n);
        assert_eq!(w.len(), 2);
        assert!(!w.iter().any(|c| c.contains(CCINFO) || c.contains(RUBIN)));
        assert_eq!(env.sim.state_of(CCINFO), Some(GONE));
        assert_eq!(env.sim.state_of(RUBIN), Some(OFF));
    }

    #[test]
    fn restore_stops_on_red_alert_after_batch() {
        let env = Env::a57();
        env.apply(&TEN);
        let n = env.sim.writes().len();
        // La base de crashes de la restauración sale limpia; el post-check del lote 1, no.
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&fx_in("crash", "systemui_java.txt")),
        );
        let out = env.restore(RestoreTarget::All);
        let Some(StopReason::RedAlert(pc)) = &out.stopped else {
            panic!("{:?}", out.stopped);
        };
        assert_eq!(
            pc.problems,
            vec![Problem::NewCrash {
                process: "com.android.systemui".into(),
                count: 1
            }]
        );
        assert_eq!(out.postcheck.as_ref(), Some(pc));
        assert_eq!(out.restored.len(), 8);
        assert_eq!(writes_after(&env, n).len(), 8);
        // Los dos primeros de la limpieza (los últimos al restaurar) no se tocan.
        for pkg in &TEN[..2] {
            assert_ne!(env.sim.state_of(pkg), Some(ON), "{pkg}");
        }
        // La alerta cubre todos los lotes del historial: hay que restaurarlo todo.
        let journal = env.journal();
        let newest = journal.changes().iter().map(|c| c.batch).max();
        assert_eq!(journal.alert_batch(), newest);
    }

    #[test]
    fn restore_with_wrong_device_writes_nothing() {
        let env = Env::new(&devices_ready("RFOTHER999"), &[]);
        let done = ChangeStatus::Done {
            after: GONE,
            fallback: false,
        };
        env.record(1, 1, OMC, Action::Uninstall, done);
        env.sim.set_state(OMC, GONE);
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert!(out.restored.is_empty());
        assert!(env.sim.writes().is_empty());
        assert!(!env.journal().restored(1));

        // Copia original de otro móvil, aunque el conectado sea el del historial.
        let env = Env::a57();
        env.apply(&[OMC]);
        let n = env.sim.writes().len();
        let mut other = env.snap.clone();
        other.serial = "RFOTHER999".into();
        let out = env.restore_from(&other, RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert_eq!(env.sim.writes().len(), n);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
    }

    #[test]
    fn restore_device_lost_stops_without_postcheck() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        let checks = env.postchecks();
        env.sim.lose_on(&format!("pm enable --user 0 {RUBIN}"));
        let out = env.restore(RestoreTarget::All);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert!(out.restored.is_empty());
        assert_eq!(env.postchecks(), checks);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
        let journal = env.journal();
        assert!(journal.changes().iter().all(|c| !journal.restored(c.id)));
    }

    #[test]
    fn journal_failure_after_restore_write_still_runs_postcheck() {
        let env = Env::a57();
        env.apply(&[OMC, RUBIN]);
        let (n, checks) = (env.sim.writes().len(), env.postchecks());
        break_journal_on_first_write(&env);
        let out = env.restore(RestoreTarget::All);
        assert!(
            matches!(out.stopped, Some(StopReason::JournalFailed(_))),
            "{:?}",
            out.stopped
        );
        assert_eq!(env.postchecks() - checks, 1);
        assert_eq!(out.postcheck, Some(PostCheck { problems: vec![] }));
        // RUBIN sí volvió (el móvil manda); OMC ya no se toca.
        assert_eq!(out.restored, vec![RUBIN.to_string()]);
        assert_eq!(writes_after(&env, n).len(), 1);
        assert_eq!(env.sim.state_of(OMC), Some(GONE));
    }

    // --- ajustes y apps instaladas (x500) ---

    use crate::journal::InstallEntry;
    use crate::profiles::Namespace;
    use crate::runner::FakeRunner;
    use crate::safety::WriteContext;
    use crate::session::{SessionStore, StepId};
    use crate::snapshot::SettingSnapshot;
    use crate::test_support::{fixture_runner, fx, vivo_profile, x500_snapshot, PhoneSim};
    use crate::tweaks::{apply_tweaks, TweakResult};

    const VIVO_IME: &str = "com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService";
    const GBOARD: &str = "com.google.android.inputmethod.latin";
    const GBOARD_IME: &str =
        "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME";
    const CONSENT: &str = "package_verifier_user_consent";

    /// Un Vivo X500 simulado con su copia original.
    struct Vivo {
        profile: crate::profiles::Profile,
        snap: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Vivo {
        fn new() -> Vivo {
            let base: FakeRunner =
                fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(
                &format!("adb -s {SERIAL} devices -l"),
                &devices_ready(SERIAL),
            );
            let snap = x500_snapshot();
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            Vivo {
                profile: vivo_profile(),
                snap,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        fn adb(&self) -> Adb<'_> {
            Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string())
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        /// Aplica ajustes de verdad (con historial y copia original).
        fn apply(&self, step: StepId, tweaks: &[Tweak]) {
            let ctx = WriteContext {
                profile: &self.profile,
                current: &self.snap,
                original: Some(&self.snap),
            };
            let mut journal = self.journal();
            let out = apply_tweaks(
                &self.adb(),
                &ctx,
                &mut journal,
                "20261214-160000",
                step,
                tweaks,
                &mut |_| {},
            )
            .unwrap();
            assert_eq!(out.stopped, None);
            for (t, r) in &out.results {
                assert_eq!(*r, TweakResult::Applied, "{t:?}");
            }
        }

        /// Un ajuste anotado a mano, como si el móvil ya lo tuviera hecho.
        fn record_tweak(&self, id: u64, tweak: Tweak, original: TweakState, status: TweakStatus) {
            self.journal()
                .record_tweak(&TweakEntry {
                    id,
                    batch: 1,
                    ts: "2026-12-14T16:00:00Z".into(),
                    session: "20261214-160000".into(),
                    step: StepId::InstallerBypass,
                    tweak,
                    original,
                    status,
                })
                .unwrap();
        }

        fn record_install(&self, id: u64, pkg: &str) {
            self.journal()
                .record_install(&InstallEntry {
                    id,
                    ts: "2026-12-14T16:00:00Z".into(),
                    session: "20261214-160000".into(),
                    package: pkg.into(),
                    source: "github:test/test".into(),
                    version: None,
                    batch: None,
                })
                .unwrap();
        }

        fn restore(
            &self,
            original: &Snapshot,
            target: RestoreTarget,
            opts: RestoreOptions,
        ) -> RestoreOutcome {
            let mut journal = self.journal();
            restore(
                &self.adb(),
                &self.profile,
                original,
                &mut journal,
                target,
                opts,
            )
            .unwrap()
        }

        fn restore_all(&self) -> RestoreOutcome {
            self.restore(&self.snap, RestoreTarget::All, RestoreOptions::default())
        }

        fn state(&self, t: &Tweak) -> TweakState {
            crate::tweaks::read_state(&self.adb(), t).unwrap()
        }
    }

    fn setting(key: &str, ns: Namespace, value: &str) -> Tweak {
        Tweak::Setting {
            namespace: ns,
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn restore_all_puts_keyboard_back_before_disabling_gboard() {
        let env = Vivo::new();
        // Gboard ya instalado; Globbie lo activa y lo pone de predeterminado (ids 1 y 2).
        env.sim.set_state(GBOARD, ON);
        env.apply(
            StepId::InstallApps,
            &[
                Tweak::EnableIme {
                    id: GBOARD_IME.into(),
                },
                Tweak::DefaultIme {
                    id: GBOARD_IME.into(),
                },
            ],
        );
        let default = Tweak::DefaultIme { id: String::new() };
        assert_eq!(
            env.state(&default),
            TweakState::DefaultIme {
                id: Some(GBOARD_IME.into())
            }
        );
        let n = env.sim.writes().len();

        let out = env.restore_all();
        assert_eq!(out.stopped, None);
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(out.restored.len(), 2);
        // Primero el teclado original, y solo después se quita Gboard.
        assert_eq!(
            writes_after_sim(&env.sim, n),
            [
                format!("ime enable '{VIVO_IME}'"),
                format!("ime set '{VIVO_IME}'"),
                format!("ime disable '{GBOARD_IME}'"),
            ]
        );
        assert_eq!(
            env.state(&default),
            TweakState::DefaultIme {
                id: Some(VIVO_IME.into())
            }
        );
        assert_eq!(
            env.state(&Tweak::EnableIme {
                id: GBOARD_IME.into()
            }),
            TweakState::Ime { enabled: false }
        );
    }

    #[test]
    fn restore_never_disables_the_keyboard_that_is_still_default() {
        let env = Vivo::new();
        env.sim.set_state(GBOARD, ON);
        env.apply(
            StepId::InstallApps,
            &[
                Tweak::EnableIme {
                    id: GBOARD_IME.into(),
                },
                Tweak::DefaultIme {
                    id: GBOARD_IME.into(),
                },
            ],
        );
        let n = env.sim.writes().len();
        // Solo el «activar teclado» (id 1): Gboard sigue siendo el predeterminado.
        let out = env.restore(
            &env.snap,
            RestoreTarget::Change(1),
            RestoreOptions::default(),
        );
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert!(
            out.failed[0].1.contains("predeterminado"),
            "{}",
            out.failed[0].1
        );
        assert_eq!(env.sim.writes().len(), n);
    }

    #[test]
    fn restore_setting_absent_deletes() {
        let env = Vivo::new();
        let t = setting(CONSENT, Namespace::Secure, "-1");
        env.apply(StepId::InstallerBypass, std::slice::from_ref(&t));
        let n = env.sim.writes().len();
        let out = env.restore_all();
        assert_eq!(out.restored, vec![t.label_es()]);
        assert_eq!(
            writes_after_sim(&env.sim, n),
            [format!("settings delete secure {CONSENT}")]
        );
        assert_eq!(env.state(&t), TweakState::Setting(SettingValue::Absent));
        assert!(env.journal().restored(1));
    }

    #[test]
    fn restore_setting_with_original_value_puts_it_back() {
        let env = Vivo::new();
        let t = setting(CONSENT, Namespace::Secure, "-1");
        // La copia inicial guardó `1`.
        let mut original = env.snap.clone();
        original.settings.retain(|s| s.key != CONSENT);
        original.settings.push(SettingSnapshot {
            namespace: Namespace::Secure,
            key: CONSENT.into(),
            value: SettingValue::Value("1".into()),
        });
        env.sim.set_setting("secure", CONSENT, Some("-1"));
        env.record_tweak(
            1,
            t.clone(),
            TweakState::Setting(SettingValue::Value("1".into())),
            TweakStatus::Done,
        );
        let out = env.restore(&original, RestoreTarget::All, RestoreOptions::default());
        assert_eq!(out.restored, vec![t.label_es()]);
        assert_eq!(
            env.sim.writes(),
            [format!("settings put secure {CONSENT} 1")]
        );
    }

    #[test]
    fn restore_doze_keeps_original_entries() {
        let env = Vivo::new();
        const GMS: &str = "com.google.android.gms";
        const INSTALLER: &str = "com.rosan.installer.x.revived";
        let gms = Tweak::DozeAllow {
            package: GMS.into(),
        };
        let installer = Tweak::DozeAllow {
            package: INSTALLER.into(),
        };
        // El móvil ya tenía gms en la lista; Globbie añadió el instalador.
        env.record_tweak(
            1,
            gms.clone(),
            TweakState::Doze { whitelisted: true },
            TweakStatus::Done,
        );
        env.apply(StepId::Notifications, std::slice::from_ref(&installer));
        let n = env.sim.writes().len();

        let out = env.restore_all();
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(out.restored.len(), 2);
        // Solo se quita el que añadió Globbie.
        assert_eq!(
            writes_after_sim(&env.sim, n),
            [format!("dumpsys deviceidle whitelist -{INSTALLER}")]
        );
        assert_eq!(env.state(&gms), TweakState::Doze { whitelisted: true });
        assert_eq!(
            env.state(&installer),
            TweakState::Doze { whitelisted: false }
        );
    }

    #[test]
    fn android17_allow_counts_as_done_and_restores_to_what_was_saved() {
        let env = Vivo::new();
        env.sim.appops_like_android17();
        let allow = |pkg: &str| Tweak::AppOp {
            package: pkg.into(),
            op: crate::adb::AppOp::RunInBackground,
            mode: AppOpMode::Allow,
        };
        // Sin modo guardado y por defecto «allow»: ya está como se quería (no se anota).
        assert_eq!(
            env.state(&allow("com.whatsapp")),
            TweakState::AppOp {
                mode: "allow".into()
            }
        );
        // Con «ignore» guardado: se aplica, aunque Android no guarde nada después.
        env.sim.set_appop(
            "com.rosan.installer.x.revived",
            "RUN_IN_BACKGROUND",
            "ignore",
        );
        let t = allow("com.rosan.installer.x.revived");
        env.apply(StepId::Notifications, std::slice::from_ref(&t));
        let n = env.sim.writes().len();
        let out = env.restore_all();
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(
            writes_after_sim(&env.sim, n),
            ["cmd appops set com.rosan.installer.x.revived RUN_IN_BACKGROUND ignore"]
        );
    }

    #[test]
    fn restore_appop_goes_back_to_first_original() {
        let env = Vivo::new();
        let t = Tweak::AppOp {
            package: "com.vivo.epm".into(),
            op: crate::adb::AppOp::RunInBackground,
            mode: AppOpMode::Ignore,
        };
        env.apply(StepId::Debloat, std::slice::from_ref(&t));
        // Alguien lo cambia a mano y se repite el paso: el original sigue siendo el primero.
        env.sim
            .set_appop("com.vivo.epm", "RUN_IN_BACKGROUND", "allow");
        env.apply(StepId::Debloat, std::slice::from_ref(&t));
        let n = env.sim.writes().len();
        let out = env.restore_all();
        assert_eq!(out.restored.len(), 2);
        assert_eq!(
            writes_after_sim(&env.sim, n),
            ["cmd appops set com.vivo.epm RUN_IN_BACKGROUND default"]
        );
    }

    #[test]
    fn restore_gives_internet_back_to_the_installer() {
        let env = Vivo::new();
        const INSTALLER: &str = "com.android.packageinstaller";
        let block = Tweak::NetworkBlock {
            package: INSTALLER.into(),
        };
        env.apply(StepId::InstallerBypass, &[Tweak::Firewall, block.clone()]);
        assert_eq!(env.state(&block), TweakState::Network { blocked: true });
        let n = env.sim.writes().len();
        let out = env.restore_all();
        assert!(out.failed.is_empty(), "{:?}", out.failed);
        assert_eq!(
            writes_after_sim(&env.sim, n),
            [
                format!("cmd connectivity set-package-networking-enabled true {INSTALLER}"),
                "cmd connectivity set-chain3-enabled false".to_string(),
            ]
        );
        assert_eq!(env.state(&block), TweakState::Network { blocked: false });
    }

    #[test]
    fn restore_keeps_a_firewall_that_was_already_on() {
        let env = Vivo::new();
        // ShizuWall ya lo tenía encendido para otras apps.
        env.sim.set_firewall(true, &["com.example.game"]);
        let block = Tweak::NetworkBlock {
            package: "com.android.packageinstaller".into(),
        };
        env.apply(StepId::InstallerBypass, &[block]);
        let n = env.sim.writes().len();
        env.restore_all();
        let after = writes_after_sim(&env.sim, n);
        assert!(
            after.iter().all(|w| !w.contains("set-chain3-enabled")),
            "{after:?}"
        );
        assert!(env.sim.firewall().0);
    }

    #[test]
    fn restore_installed_apps_only_when_asked() {
        let env = Vivo::new();
        const SOLCUBE: &str = "com.herrkaizer.solcube";
        const SHEVERY: &str = "com.hamondev.shevery";
        // Solcube no estaba en la copia original; Shevery sí.
        assert!(env.snap.packages.all.contains(SHEVERY));
        assert!(!env.snap.packages.all.contains(SOLCUBE));
        env.sim.set_state(SOLCUBE, ON);
        env.record_install(1, SOLCUBE);
        env.record_install(2, SHEVERY);

        let out = env.restore_all();
        assert!(out.restored.is_empty() && out.failed.is_empty());
        assert!(env.sim.writes().is_empty());

        let out = env.restore(
            &env.snap,
            RestoreTarget::All,
            RestoreOptions {
                uninstall_installed: true,
            },
        );
        assert_eq!(out.stopped, None);
        assert_eq!(out.restored, vec![SOLCUBE.to_string()]);
        assert!(out.failed.is_empty());
        assert_eq!(
            env.sim.writes(),
            [format!("pm uninstall --user 0 {SOLCUBE}")]
        );
        assert_eq!(env.sim.state_of(SOLCUBE).map(|s| s.installed), Some(false));
        assert_eq!(env.sim.state_of(SHEVERY), Some(ON));

        // Ya desinstalada: no se vuelve a tocar.
        let n = env.sim.writes().len();
        let out = env.restore(
            &env.snap,
            RestoreTarget::All,
            RestoreOptions {
                uninstall_installed: true,
            },
        );
        assert!(out.restored.is_empty());
        assert_eq!(env.sim.writes().len(), n);
    }

    #[test]
    fn uninstall_that_does_not_stick_is_a_failure() {
        let env = Vivo::new();
        const SOLCUBE: &str = "com.herrkaizer.solcube";
        env.sim.set_state(SOLCUBE, ON);
        env.sim.refuse(
            SOLCUBE,
            VERB_UNINSTALL,
            "Failure [DELETE_FAILED_INTERNAL_ERROR]\n",
        );
        env.record_install(1, SOLCUBE);
        let out = env.restore(
            &env.snap,
            RestoreTarget::All,
            RestoreOptions {
                uninstall_installed: true,
            },
        );
        assert!(out.restored.is_empty());
        assert_eq!(out.failed.len(), 1);
        assert!(
            out.failed[0].1.contains("sigue instalada"),
            "{}",
            out.failed[0].1
        );
    }

    #[test]
    fn restore_pending_tweak_after_disconnect() {
        let env = Vivo::new();
        let t = setting("package_verifier_enable", Namespace::Global, "0");
        // La orden salió, pero el móvil se desconectó antes de confirmarla.
        env.sim
            .set_setting("global", "package_verifier_enable", Some("0"));
        env.record_tweak(
            1,
            t.clone(),
            TweakState::Setting(SettingValue::Absent),
            TweakStatus::Pending,
        );
        let out = env.restore(
            &env.snap,
            RestoreTarget::Batch(1),
            RestoreOptions::default(),
        );
        assert_eq!(out.restored, vec![t.label_es()]);
        assert_eq!(env.state(&t), TweakState::Setting(SettingValue::Absent));
    }

    fn writes_after_sim(sim: &PhoneSim, n: usize) -> Vec<String> {
        sim.writes()[n..].to_vec()
    }

    #[test]
    fn target_serializes_with_kind_and_detail() {
        assert_eq!(
            serde_json::to_value(RestoreTarget::Change(3)).unwrap(),
            serde_json::json!({"kind": "change", "detail": 3})
        );
        assert_eq!(
            serde_json::to_value(RestoreTarget::All).unwrap(),
            serde_json::json!({"kind": "all"})
        );
        assert_eq!(
            serde_json::from_value::<RestoreTarget>(
                serde_json::json!({"kind": "batch", "detail": 2})
            )
            .unwrap(),
            RestoreTarget::Batch(2)
        );
    }

    #[test]
    fn restore_background_data_to_denied_removes_whitelist_before_blacklist() {
        let cmds = restore_commands(
            &Tweak::BackgroundData {
                package: "com.whatsapp".into(),
                uid: 10200,
            },
            &TweakState::BackgroundData {
                policy: DataPolicy::Denied,
            },
        )
        .unwrap();
        assert_eq!(
            cmds,
            vec![
                WriteCommand::BackgroundData {
                    uid: 10200,
                    list: DataList::Allowed,
                    add: false,
                },
                WriteCommand::BackgroundData {
                    uid: 10200,
                    list: DataList::Denied,
                    add: true,
                },
            ]
        );
    }
}
