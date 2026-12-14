//! Motor de limpieza: propone el plan a partir de la copia y lo aplica en lotes, con el
//! verificador antes de cada cambio, el historial escrito antes de cada orden y el post-check
//! después de cada lote (alerta roja).

use std::collections::BTreeSet;
use std::io;

use serde::Serialize;

use crate::adb::{Adb, AdbError, AppOp, AppOpMode, PackageState, WriteCommand};
use crate::device::{connection_state, ConnectionState};
use crate::journal::{AlertEntry, ChangeEntry, ChangeStatus, Journal};
use crate::profiles::{DebloatPackage, Profile};
use crate::safety::{
    policy_action, postcheck, precheck, Action, ChangeRequest, PostCheck, Problem, Rejection,
    WriteContext,
};
use crate::session::{now_rfc3339, StepId};
use crate::settings::Level;
use crate::snapshot::Snapshot;
use crate::tweaks::{apply_tweaks, Tweak, TweakOutcome};

/// Cambios como máximo entre dos post-checks.
pub const BATCH_SIZE: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum ItemStatus {
    Proposed { selected: bool },
    NotPresent,
    AlreadyDone,
    Blocked(Rejection),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanItem {
    pub package: String,
    pub name: Option<String>,
    pub notes: Option<String>,
    pub tier: u8,
    pub action: Action,
    pub status: ItemStatus,
    pub command: String,
    pub undo: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DebloatPlan {
    pub items: Vec<PlanItem>,
    /// Paquetes del Tier 4 presentes en el móvil: se dejan tal cual.
    pub kept: Vec<PlanItem>,
    /// Intocables presentes en el móvil.
    pub protected_count: usize,
}

/// Orden que hace la acción y la que la deshace.
fn commands(action: Action, pkg: &str) -> (WriteCommand, WriteCommand) {
    let package = pkg.to_string();
    match action {
        Action::Uninstall => (
            WriteCommand::Uninstall {
                package: package.clone(),
            },
            WriteCommand::InstallExisting { package },
        ),
        Action::Disable => (
            WriteCommand::Disable {
                package: package.clone(),
            },
            WriteCommand::Enable { package },
        ),
    }
}

fn plan_item(p: &DebloatPackage, tier: u8, action: Action, status: ItemStatus) -> PlanItem {
    let (cmd, undo) = commands(action, &p.package);
    PlanItem {
        package: p.package.clone(),
        name: p.name.clone(),
        notes: p.notes.clone(),
        tier,
        action,
        status,
        command: cmd.display(),
        undo: undo.display(),
    }
}

/// Propone la limpieza a partir de la copia actual. No toca el móvil.
pub fn plan_debloat(ctx: &WriteContext, level: Level) -> DebloatPlan {
    let lists = &ctx.current.packages;
    let max_tier = if level == Level::Novato { 2 } else { 3 };
    let mut seen = BTreeSet::new();
    let mut candidates: Vec<(&DebloatPackage, u8, Action)> = Vec::new();
    for (idx, (tier, _)) in ctx.profile.debloat.tiers().iter().enumerate().take(3) {
        for p in &tier.packages {
            // El nivel y la acción salen de `policy_action`, igual que al aplicar.
            let Some((t, action)) = policy_action(ctx.profile, &p.package) else {
                continue;
            };
            if t as usize == idx + 1 && t <= max_tier && seen.insert(p.package.as_str()) {
                candidates.push((p, t, action));
            }
        }
    }
    // El plan con el que se revisa cada cambio: todo lo que se podría proponer.
    let plan: Vec<ChangeRequest> = candidates
        .iter()
        .filter(|(p, _, _)| lists.all.contains(&p.package))
        .map(|(p, _, action)| ChangeRequest {
            package: p.package.clone(),
            action: *action,
        })
        .collect();

    let items = candidates
        .iter()
        .map(|(p, tier, action)| {
            let pkg = p.package.as_str();
            let status = if !lists.all.contains(pkg) && !lists.uninstalled_user0.contains(pkg) {
                ItemStatus::NotPresent
            } else if !lists.all.contains(pkg)
                || (*action == Action::Disable && lists.disabled.contains(pkg))
                // Desactivado ya antes de Globbie: se deja así, aunque la acción sea quitar.
                || ctx.original.is_some_and(|o| o.packages.disabled.contains(pkg))
            {
                ItemStatus::AlreadyDone
            } else {
                let req = ChangeRequest {
                    package: pkg.to_string(),
                    action: *action,
                };
                match precheck(ctx, &req, &plan) {
                    Err(r) => ItemStatus::Blocked(r),
                    Ok(()) => ItemStatus::Proposed {
                        selected: *tier <= 2,
                    },
                }
            };
            plan_item(p, *tier, *action, status)
        })
        .collect();

    let kept = ctx
        .profile
        .debloat
        .tier_4_keep_or_restrict_only
        .packages
        .iter()
        .filter(|p| lists.all.contains(&p.package))
        .map(|p| {
            plan_item(
                p,
                4,
                Action::Disable,
                ItemStatus::Blocked(Rejection::KeepTier),
            )
        })
        .collect();

    DebloatPlan {
        items,
        kept,
        protected_count: ctx
            .profile
            .all_untouchable()
            .intersection(&lists.all)
            .count(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum ItemResult {
    Uninstalled,
    Disabled,
    DisabledFallback,
    Protected(String),
    AlreadyDone,
    NotPresent,
    Rejected(Rejection),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum StopReason {
    RedAlert(PostCheck),
    DeviceLost,
    WrongDevice,
    /// No se pudo escribir el historial en el PC. Lleva el error de E/S.
    JournalFailed(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApplyOutcome {
    pub results: Vec<(String, ItemResult)>,
    pub batches: Vec<u64>,
    pub stopped: Option<StopReason>,
    pub last_postcheck: Option<PostCheck>,
    /// Capa 3: segundo plano restringido a los «Protegidos por el sistema» de los Tier 1 a 3.
    /// `None` si no hubo ninguno o si la limpieza se paró.
    pub layer3: Option<TweakOutcome>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub batch: usize,
    pub batches: usize,
    pub done: usize,
    pub total: usize,
    pub package: String,
}

/// Lo que pasó con un paquete que había que cambiar.
enum Step {
    Result(ItemResult),
    /// Se perdió el móvil: el cambio se queda en `Pending` en el historial.
    Lost,
    /// No se pudo escribir el historial. `wrote`: ya se había mandado alguna orden al móvil
    /// (el `Pending` sí quedó escrito y falló la línea del resultado).
    JournalFailed {
        error: io::Error,
        wrote: bool,
    },
}

/// Resultado de una orden seguida de la lectura del estado real del paquete.
pub(crate) enum Attempt {
    State(PackageState),
    Lost,
    Unreadable(String),
}

/// Ejecuta `cmd`, guarda su salida en `outputs` y vuelve a leer el estado del paquete.
pub(crate) fn attempt(adb: &Adb, cmd: &WriteCommand, outputs: &mut Vec<String>) -> Attempt {
    match adb.shell_write(cmd) {
        Ok(out) => outputs.push(format!("{}{}", out.stdout, out.stderr)),
        Err(AdbError::DeviceLost(_)) => return Attempt::Lost,
        // Sin respuesta clara (tiempo agotado…): decide el estado que se lee ahora.
        Err(e) => outputs.push(e.to_string()),
    }
    let Some(pkg) = cmd.package() else {
        return Attempt::Unreadable("la orden no afecta a un paquete".into());
    };
    match adb.package_state(pkg) {
        Ok(st) => Attempt::State(st),
        Err(AdbError::DeviceLost(_)) => Attempt::Lost,
        Err(e) => Attempt::Unreadable(e.to_string()),
    }
}

/// Primeros 300 caracteres de lo que contestó el móvil, sin espacios a los lados.
pub(crate) fn detail_of(outputs: &[String]) -> String {
    outputs
        .iter()
        .map(|o| o.trim())
        .filter(|o| !o.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(300)
        .collect()
}

/// Capas 1 (quitar), 2 (desactivar) y 4 (protegido) para un paquete que hay que cambiar.
/// `entry` llega en `Pending` y se escribe en el historial antes de la primera orden: si
/// eso falla, no se manda ninguna.
fn apply_one(
    adb: &Adb,
    journal: &mut Journal,
    entry: &mut ChangeEntry,
    before: PackageState,
) -> Step {
    if let Err(error) = journal.record_change(entry) {
        return Step::JournalFailed {
            error,
            wrote: false,
        };
    }
    finish(journal, entry, run_layers(adb, entry, before))
}

/// Lo que se anota en el historial al terminar con un paquete.
enum Layers {
    Status(ChangeStatus, ItemResult),
    Lost,
}

/// Manda las órdenes y decide el resultado leyendo el estado real.
fn run_layers(adb: &Adb, entry: &ChangeEntry, before: PackageState) -> Layers {
    let package = entry.package.clone();
    let mut outputs = Vec::new();
    let mut fallback = false;
    let failed = |e: String| {
        Layers::Status(
            ChangeStatus::Failed { detail: e.clone() },
            ItemResult::Failed(e),
        )
    };

    let first = match entry.action {
        Action::Uninstall => WriteCommand::Uninstall {
            package: package.clone(),
        },
        Action::Disable => WriteCommand::Disable {
            package: package.clone(),
        },
    };
    let mut state = match attempt(adb, &first, &mut outputs) {
        Attempt::State(st) => st,
        Attempt::Lost => return Layers::Lost,
        Attempt::Unreadable(e) => return failed(e),
    };
    if entry.action == Action::Uninstall && state.installed && !state.disabled {
        // Capa 2: el sistema no deja quitarlo, se prueba a desactivarlo.
        fallback = true;
        state = match attempt(adb, &WriteCommand::Disable { package }, &mut outputs) {
            Attempt::State(st) => st,
            Attempt::Lost => return Layers::Lost,
            Attempt::Unreadable(e) => return failed(e),
        };
    }

    if state == before {
        // Capa 4: no cambió nada. El sistema lo protege; no es un error.
        let detail = detail_of(&outputs);
        return Layers::Status(
            ChangeStatus::Protected {
                detail: detail.clone(),
            },
            ItemResult::Protected(detail),
        );
    }
    let fallback = fallback && state.installed;
    let result = if !state.installed {
        ItemResult::Uninstalled
    } else if fallback {
        ItemResult::DisabledFallback
    } else {
        ItemResult::Disabled
    };
    Layers::Status(
        ChangeStatus::Done {
            after: state,
            fallback,
        },
        result,
    )
}

/// Anota el resultado. Tras perder el móvil no se anota nada: el cambio sigue en `Pending`.
fn finish(journal: &mut Journal, entry: &mut ChangeEntry, layers: Layers) -> Step {
    let Layers::Status(status, result) = layers else {
        return Step::Lost;
    };
    entry.status = status;
    match journal.record_change(entry) {
        Ok(()) => Step::Result(result),
        Err(error) => Step::JournalFailed { error, wrote: true },
    }
}

/// Alerta roja, o móvil perdido si el post-check no pudo hablar con él.
fn red_or_lost(pc: PostCheck) -> StopReason {
    if pc.problems.contains(&Problem::DeviceLost) {
        StopReason::DeviceLost
    } else {
        StopReason::RedAlert(pc)
    }
}

/// Post-check tras un lote (o tras lo ya mandado antes de parar). Si sale con problemas,
/// también la parada: móvil perdido, o alerta roja anotada en el historial como del lote
/// `alert_batch`, para que el informe no la olvide aunque una restauración posterior salga
/// limpia (sus crashes ya están en la base de la siguiente pasada).
pub(crate) fn check_batch(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    baseline: &str,
    journal: &mut Journal,
    alert_batch: u64,
) -> (PostCheck, Option<StopReason>) {
    let pc = postcheck(adb, profile, original, baseline);
    if pc.ok() {
        return (pc, None);
    }
    let stop = red_or_lost(pc.clone());
    if matches!(stop, StopReason::RedAlert(_)) {
        // Si el historial tampoco se puede escribir, la alerta sigue en pantalla y en la
        // comprobación guardada: se para igual.
        let _ = journal.record_alert(&AlertEntry {
            batch: alert_batch,
            ts: now_rfc3339(),
        });
    }
    (pc, Some(stop))
}

/// El único móvil conectado es `serial` y `adb` apunta a él. Si no, por qué hay que parar:
/// otro móvil (o varios) → `WrongDevice`; ninguno o sin respuesta → `DeviceLost`.
pub(crate) fn check_device(adb: &Adb, serial: &str) -> Option<StopReason> {
    let Ok(devices) = adb.devices() else {
        return Some(StopReason::DeviceLost);
    };
    match connection_state(&devices) {
        ConnectionState::Ready { serial: s, .. } if s == serial => {}
        ConnectionState::Ready { .. } | ConnectionState::Multiple { .. } => {
            return Some(StopReason::WrongDevice)
        }
        _ => return Some(StopReason::DeviceLost),
    }
    if adb.serial().is_some_and(|s| s != serial) {
        return Some(StopReason::WrongDevice);
    }
    None
}

/// Parada antes de escribir nada.
fn stopped(reason: StopReason) -> ApplyOutcome {
    ApplyOutcome {
        results: Vec::new(),
        batches: Vec::new(),
        stopped: Some(reason),
        last_postcheck: None,
        layer3: None,
    }
}

/// Aplica la selección en lotes de `BATCH_SIZE`. Ver los pasos en la documentación del plan:
/// móvil correcto, base de crashes, verificador, historial antes de cada orden, capas 1, 2 y
/// 4, y post-check después de cada lote.
///
/// El verificador no usa `ctx.current` tal cual (puede ser de antes de una pasada anterior):
/// se vuelven a leer del móvil los paquetes y el teclado predeterminado. Si esa lectura falla,
/// se para con `DeviceLost` sin escribir nada.
///
/// Si el historial no se puede escribir, se para ahí y devuelve `Ok` con lo hecho hasta
/// entonces: si en el lote ya se mandó alguna orden, antes se hace el post-check
/// (`last_postcheck`), y si este falla gana `RedAlert` (o `DeviceLost`); si no,
/// `JournalFailed` con el error. Nunca se manda una orden cuyo `Pending` no se pudo escribir.
pub fn apply_debloat(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    selection: &[String],
    progress: &mut dyn FnMut(&Progress),
) -> io::Result<ApplyOutcome> {
    let serial = ctx.current.serial.as_str();

    // 1. El móvil conectado es el de la copia, y nadie más.
    if let Some(reason) = check_device(adb, serial) {
        return Ok(stopped(reason));
    }
    if ctx.original.is_some_and(|o| o.serial != serial) {
        return Ok(stopped(StopReason::WrongDevice));
    }

    // 2. Crashes de antes, para que el post-check solo cuente los nuevos.
    let Ok(baseline) = adb.shell_read(&["logcat", "-d", "-b", "crash"]) else {
        return Ok(stopped(StopReason::DeviceLost));
    };

    // El verificador mira el estado real del móvil, no la copia `current`.
    let Ok(fresh) = ctx.current.refreshed(adb) else {
        return Ok(stopped(StopReason::DeviceLost));
    };
    let ctx = &WriteContext {
        profile: ctx.profile,
        current: &fresh,
        original: ctx.original,
    };

    // 3. Verificador con la selección entera como plan.
    let mut unique = BTreeSet::new();
    let requests: Vec<ChangeRequest> = selection
        .iter()
        .filter(|p| unique.insert(p.as_str()))
        .map(|p| ChangeRequest {
            package: p.clone(),
            // Sin acción en el perfil, el verificador lo rechaza por sí mismo. El filtro de
            // instalación de Vivo (paso 5) no está en ningún nivel y solo se congela.
            action: policy_action(ctx.profile, p).map_or_else(
                || {
                    let freeze = ctx.profile.settings.vivo_appfilter_freeze.as_ref();
                    if freeze.is_some_and(|f| f.package == *p) {
                        Action::Disable
                    } else {
                        Action::Uninstall
                    }
                },
                |(_, a)| a,
            ),
        })
        .collect();
    let checks: Vec<(&ChangeRequest, Result<(), Rejection>)> = requests
        .iter()
        .map(|req| (req, precheck(ctx, req, &requests)))
        .collect();
    // Sin copia original o con un móvil de solo lectura no se aplica ninguno.
    let whole_run = checks.iter().find_map(|(_, c)| match c {
        Err(r @ (Rejection::NoOriginalSnapshot | Rejection::ReadOnlyDevice)) => Some(*r),
        _ => None,
    });
    let original = match (ctx.original, whole_run) {
        (Some(o), None) => o,
        (_, r) => {
            let r = r.unwrap_or(Rejection::NoOriginalSnapshot);
            let results = checks
                .iter()
                .map(|(req, c)| {
                    let own = c.err().unwrap_or(r);
                    (req.package.clone(), ItemResult::Rejected(own))
                })
                .collect();
            return Ok(ApplyOutcome {
                results,
                batches: Vec::new(),
                stopped: None,
                last_postcheck: None,
                layer3: None,
            });
        }
    };
    let mut results = Vec::new();
    let mut accepted = Vec::new();
    for (req, c) in checks {
        match c {
            Ok(()) => accepted.push(req),
            Err(r) => results.push((req.package.clone(), ItemResult::Rejected(r))),
        }
    }

    // 4 y 5. Lotes con post-check.
    let total = accepted.len();
    let n_batches = total.div_ceil(BATCH_SIZE);
    let first_batch = journal.next_batch();
    let mut outcome = ApplyOutcome {
        results,
        batches: Vec::new(),
        stopped: None,
        last_postcheck: None,
        layer3: None,
    };
    for (b, chunk) in accepted.chunks(BATCH_SIZE).enumerate() {
        let batch = first_batch + b as u64;
        // `recorded`: hay líneas de este lote en el historial; `wrote`: se mandó alguna orden.
        let (mut recorded, mut wrote) = (false, false);
        for (i, req) in chunk.iter().enumerate() {
            let pkg = req.package.as_str();
            progress(&Progress {
                batch: b + 1,
                batches: n_batches,
                done: b * BATCH_SIZE + i,
                total,
                package: pkg.to_string(),
            });
            let before = match adb.package_state(pkg) {
                Ok(st) => st,
                Err(AdbError::DeviceLost(_)) => {
                    if recorded {
                        outcome.batches.push(batch);
                    }
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
                Err(e) => {
                    outcome
                        .results
                        .push((pkg.to_string(), ItemResult::Failed(e.to_string())));
                    continue;
                }
            };
            let done_already =
                !before.installed || (req.action == Action::Disable && before.disabled);
            if done_already {
                let known = PackageState::from_lists(&original.packages, pkg).is_some()
                    || ctx.current.packages.uninstalled_user0.contains(pkg);
                let r = if known {
                    ItemResult::AlreadyDone
                } else {
                    ItemResult::NotPresent
                };
                outcome.results.push((pkg.to_string(), r));
                continue;
            }
            let Some(orig_state) = PackageState::from_lists(&original.packages, pkg) else {
                // El verificador ya lo impide (`NotInOriginal`); por si acaso, no se toca.
                outcome.results.push((
                    pkg.to_string(),
                    ItemResult::Rejected(Rejection::NotInOriginal),
                ));
                continue;
            };
            let mut entry = ChangeEntry {
                id: journal.next_id(),
                batch,
                ts: now_rfc3339(),
                session: session.to_string(),
                package: pkg.to_string(),
                name: package_name(ctx, pkg),
                action: req.action,
                original: orig_state,
                status: ChangeStatus::Pending,
            };
            match apply_one(adb, journal, &mut entry, before) {
                Step::Result(r) => {
                    recorded = true;
                    wrote = true;
                    outcome.results.push((pkg.to_string(), r));
                }
                Step::Lost => {
                    outcome.batches.push(batch);
                    outcome.stopped = Some(StopReason::DeviceLost);
                    return Ok(outcome);
                }
                Step::JournalFailed { error, wrote: w } => {
                    if recorded || w {
                        outcome.batches.push(batch);
                    }
                    // Lo ya mandado en este lote se comprueba antes de parar.
                    if wrote || w {
                        let (pc, stop) =
                            check_batch(adb, ctx.profile, original, &baseline, journal, batch);
                        outcome.last_postcheck = Some(pc);
                        if stop.is_some() {
                            outcome.stopped = stop;
                            return Ok(outcome);
                        }
                    }
                    outcome.stopped = Some(StopReason::JournalFailed(error.to_string()));
                    return Ok(outcome);
                }
            }
        }
        if recorded {
            outcome.batches.push(batch);
        }
        let (pc, stop) = check_batch(adb, ctx.profile, original, &baseline, journal, batch);
        outcome.last_postcheck = Some(pc);
        if stop.is_some() {
            outcome.stopped = stop;
            return Ok(outcome);
        }
    }

    // Capa 3: lo que el sistema no deja quitar ni desactivar, al menos sin segundo plano.
    // Nunca un intocable, y solo paquetes con acción en los Tier 1 a 3.
    let untouchable = ctx.profile.all_untouchable();
    let layer3: Vec<Tweak> = outcome
        .results
        .iter()
        .filter(|(p, r)| {
            matches!(r, ItemResult::Protected(_))
                && !untouchable.contains(p.as_str())
                // Solo entradas de tipo DISABLE o sin política; las UNINSTALL_ON_PHONE van a la Tarea 15.
                && policy_action(ctx.profile, p).is_some()
        })
        .flat_map(|(p, _)| {
            [AppOp::RunInBackground, AppOp::RunAnyInBackground].map(|op| Tweak::AppOp {
                package: p.clone(),
                op,
                mode: AppOpMode::Ignore,
            })
        })
        .collect();
    if !layer3.is_empty() {
        match apply_tweaks(
            adb,
            ctx,
            journal,
            session,
            StepId::Debloat,
            &layer3,
            progress,
        ) {
            Ok(l3) => {
                // Una parada o un post-check de la capa 3 cuentan como los de la limpieza.
                outcome.stopped = l3.stopped.clone();
                outcome.batches.extend(l3.batches.iter().copied());
                if l3.last_postcheck.is_some() {
                    outcome.last_postcheck = l3.last_postcheck.clone();
                }
                outcome.layer3 = Some(l3);
            }
            // El error de E/S no tira lo ya hecho: se para y se conservan los resultados.
            Err(e) => outcome.stopped = Some(StopReason::JournalFailed(e.to_string())),
        }
    }
    Ok(outcome)
}

fn package_name(ctx: &WriteContext, pkg: &str) -> Option<String> {
    ctx.profile
        .debloat
        .tiers()
        .iter()
        .flat_map(|(t, _)| &t.packages)
        .find(|p| p.package == pkg)
        .and_then(|p| p.name.clone())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use crate::profiles::{DebloatPackage, Profile};
    use crate::runner::{CommandOutput, FakeRunner};
    use crate::session::SessionStore;
    use crate::snapshot::Snapshot;
    use crate::test_support::{
        a57_snapshot, bundled_profile, devices_ready, fixture_runner, fx_in, key, PhoneSim, SERIAL,
        VERB_DISABLE, VERB_UNINSTALL,
    };

    pub(crate) const OMC: &str = "com.samsung.android.app.omcagent";
    pub(crate) const RUBIN: &str = "com.samsung.android.rubin.app";
    const KGCLIENT: &str = "com.samsung.android.kgclient";
    const SESSION: &str = "20261213-120000";

    /// Diez paquetes del Tier 1 presentes en el A57: los tres primeros se desactivan.
    pub(crate) const TEN: [&str; 10] = [
        "com.facebook.appmanager",
        "com.facebook.services",
        RUBIN,
        OMC,
        "com.samsung.android.mapsagent",
        "com.sec.android.CcInfo",
        "com.samsung.android.svcagent",
        "com.sec.imslogger",
        "com.sec.android.iaft",
        "com.sec.android.diagmonagent",
    ];

    fn sel(pkgs: &[&str]) -> Vec<String> {
        pkgs.iter().map(|s| s.to_string()).collect()
    }

    // --- plan ---

    fn ctx<'a>(p: &'a Profile, cur: &'a Snapshot, orig: Option<&'a Snapshot>) -> WriteContext<'a> {
        WriteContext {
            profile: p,
            current: cur,
            original: orig,
        }
    }

    fn item<'a>(plan: &'a DebloatPlan, pkg: &str) -> &'a PlanItem {
        plan.items
            .iter()
            .find(|i| i.package == pkg)
            .unwrap_or_else(|| panic!("{pkg} no está en el plan"))
    }

    #[test]
    fn plan_hides_tier3_for_novato_and_preselects_tiers_1_2() {
        let p = bundled_profile("samsung-oneui");
        let s = a57_snapshot();
        let novato = plan_debloat(&ctx(&p, &s, Some(&s)), Level::Novato);
        assert!(!novato.items.is_empty());
        assert!(novato.items.iter().all(|i| i.tier <= 2));
        for i in novato
            .items
            .iter()
            .filter(|i| s.packages.all.contains(&i.package))
        {
            assert_eq!(
                i.status,
                ItemStatus::Proposed { selected: true },
                "{}",
                i.package
            );
        }

        let inter = plan_debloat(&ctx(&p, &s, Some(&s)), Level::Intermedio);
        let bixby = item(&inter, "com.samsung.android.bixby.agent");
        assert_eq!(bixby.tier, 3);
        assert_eq!(bixby.action, Action::Disable);
        assert_eq!(bixby.status, ItemStatus::Proposed { selected: false });
        assert!(inter.items.len() > novato.items.len());

        let omc = item(&inter, OMC);
        assert_eq!(omc.tier, 1);
        assert_eq!(omc.action, Action::Uninstall);
        assert_eq!(omc.name.as_deref(), Some("Apps recomendadas (OMC)"));
        assert_eq!(
            omc.command,
            format!("adb shell pm uninstall -k --user 0 {OMC}")
        );
        assert_eq!(
            omc.undo,
            format!("adb shell cmd package install-existing --user 0 {OMC}")
        );
        let rubin = item(&inter, RUBIN);
        assert_eq!(
            rubin.command,
            format!("adb shell pm disable-user --user 0 {RUBIN}")
        );
        assert_eq!(rubin.undo, format!("adb shell pm enable --user 0 {RUBIN}"));

        // Tier 4 presente: aparte y bloqueado; intocables: solo se cuentan.
        assert!(!inter.kept.is_empty());
        assert!(inter.kept.iter().all(|i| i.tier == 4
            && i.status == ItemStatus::Blocked(Rejection::KeepTier)
            && s.packages.all.contains(&i.package)));
        assert!(!inter.items.iter().any(|i| i.package == KGCLIENT));
        assert_eq!(inter.protected_count, s.untouchable_present);
        assert!(inter.protected_count > 0);
    }

    #[test]
    fn plan_marks_missing_and_already_removed() {
        let p = bundled_profile("samsung-oneui");
        let orig = a57_snapshot();
        let mut cur = orig.clone();
        // Quitado antes de Globbie (con Canta, por ejemplo).
        cur.packages.all.remove("com.sec.android.CcInfo");
        cur.packages
            .uninstalled_user0
            .insert("com.sec.android.CcInfo".into());
        // Desactivado antes: con acción `Disable` ya está hecho.
        cur.packages.disabled.insert(RUBIN.into());
        let plan = plan_debloat(&ctx(&p, &cur, Some(&orig)), Level::Avanzado);
        assert_eq!(
            item(&plan, "com.facebook.katana").status,
            ItemStatus::NotPresent
        );
        assert_eq!(
            item(&plan, "com.sec.android.CcInfo").status,
            ItemStatus::AlreadyDone
        );
        assert_eq!(item(&plan, RUBIN).status, ItemStatus::AlreadyDone);
        // Google Maps venía desactivado de fábrica (en la copia original): aunque su acción
        // sea quitarlo, ya está hecho y no se propone.
        assert!(orig
            .packages
            .disabled
            .contains("com.google.android.apps.maps"));
        assert_eq!(
            item(&plan, "com.google.android.apps.maps").status,
            ItemStatus::AlreadyDone
        );
        // Desactivado después de la copia original y con acción quitar: sigue propuesto.
        let mut cur2 = orig.clone();
        cur2.packages.disabled.insert(OMC.into());
        let plan2 = plan_debloat(&ctx(&p, &cur2, Some(&orig)), Level::Avanzado);
        assert_eq!(
            item(&plan2, OMC).status,
            ItemStatus::Proposed { selected: true }
        );

        // Sin copia original todo lo presente queda bloqueado.
        let plan = plan_debloat(&ctx(&p, &cur, None), Level::Avanzado);
        assert_eq!(
            item(&plan, OMC).status,
            ItemStatus::Blocked(Rejection::NoOriginalSnapshot)
        );
        assert_eq!(
            item(&plan, "com.facebook.katana").status,
            ItemStatus::NotPresent
        );
    }

    // --- aplicar ---

    pub(crate) struct Env {
        pub(crate) profile: Profile,
        pub(crate) snap: Snapshot,
        pub(crate) sim: PhoneSim,
        pub(crate) store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl Env {
        /// A57 limpio. `devices` es la salida de `adb devices -l`; `overrides` como en
        /// `fixture_runner`.
        pub(crate) fn new(devices: &str, overrides: &[(&str, CommandOutput)]) -> Env {
            Env::with(devices, overrides, |_, _| {})
        }

        /// Como `new`, pero `setup` cambia el perfil y la copia (actual y original, que es
        /// la misma) antes de crear el móvil simulado a partir de ella.
        pub(crate) fn with(
            devices: &str,
            overrides: &[(&str, CommandOutput)],
            setup: impl FnOnce(&mut Profile, &mut Snapshot),
        ) -> Env {
            let base: FakeRunner = fixture_runner(
                "a57",
                "samsung-oneui",
                &fx_in("a57", "getprop.txt"),
                true,
                overrides,
            );
            base.on_ok(&key("pidof com.android.systemui"), "1234\n");
            base.on_ok(&format!("adb -s {SERIAL} devices -l"), devices);
            let mut profile = bundled_profile("samsung-oneui");
            let mut snap = a57_snapshot();
            setup(&mut profile, &mut snap);
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            Env {
                profile,
                snap,
                sim,
                store: SessionStore::new(dir.path().to_path_buf()),
                _dir: dir,
            }
        }

        pub(crate) fn a57() -> Env {
            Env::new(&devices_ready(SERIAL), &[])
        }

        pub(crate) fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        pub(crate) fn apply(&self, selection: &[&str]) -> ApplyOutcome {
            self.apply_with(selection, Some(&self.snap), &mut |_| {})
        }

        pub(crate) fn apply_with(
            &self,
            selection: &[&str],
            original: Option<&Snapshot>,
            progress: &mut dyn FnMut(&Progress),
        ) -> ApplyOutcome {
            let adb = Adb::new(&self.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
            let mut journal = self.journal();
            apply_debloat(
                &adb,
                &ctx(&self.profile, &self.snap, original),
                &mut journal,
                SESSION,
                &sel(selection),
                progress,
            )
            .unwrap()
        }

        pub(crate) fn postchecks(&self) -> usize {
            self.sim
                .calls()
                .iter()
                .filter(|c| c.contains("pidof com.android.systemui"))
                .count()
        }

        pub(crate) fn writes_with(&self, pkg: &str) -> Vec<String> {
            self.sim
                .writes()
                .into_iter()
                .filter(|w| w.ends_with(&format!(" {pkg}")))
                .collect()
        }
    }

    fn result<'a>(out: &'a ApplyOutcome, pkg: &str) -> &'a ItemResult {
        &out.results
            .iter()
            .find(|(p, _)| p == pkg)
            .unwrap_or_else(|| panic!("{pkg} no tiene resultado"))
            .1
    }

    #[test]
    fn applies_in_batches_of_eight_with_postcheck_each() {
        let env = Env::a57();
        let mut seen = Vec::new();
        let out = env.apply_with(&TEN, Some(&env.snap), &mut |p| seen.push(p.clone()));
        assert_eq!(out.stopped, None);
        assert_eq!(out.batches.len(), 2);
        assert_eq!(env.postchecks(), 2);
        assert_eq!(out.last_postcheck, Some(PostCheck { problems: vec![] }));
        assert_eq!(result(&out, RUBIN), &ItemResult::Disabled);
        assert_eq!(result(&out, OMC), &ItemResult::Uninstalled);
        assert_eq!(env.sim.writes().len(), 10);

        // Progreso antes de cada paquete.
        assert_eq!(seen.len(), 10);
        assert_eq!(
            seen[0],
            Progress {
                batch: 1,
                batches: 2,
                done: 0,
                total: 10,
                package: TEN[0].into()
            }
        );
        assert_eq!((seen[8].batch, seen[8].done), (2, 8));

        // Historial: un lote por cada ocho cambios, cada cambio cerrado con `Done`.
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 10);
        assert!(changes[..8].iter().all(|c| c.batch == out.batches[0]));
        assert!(changes[8..].iter().all(|c| c.batch == out.batches[1]));
        let omc = changes.iter().find(|c| c.package == OMC).unwrap();
        assert_eq!(omc.session, SESSION);
        assert_eq!(omc.name.as_deref(), Some("Apps recomendadas (OMC)"));
        assert_eq!(omc.action, Action::Uninstall);
        assert_eq!(
            omc.original,
            PackageState {
                installed: true,
                disabled: false
            }
        );
        assert_eq!(
            omc.status,
            ChangeStatus::Done {
                after: PackageState {
                    installed: false,
                    disabled: false
                },
                fallback: false
            }
        );
    }

    #[test]
    fn uninstall_refused_falls_back_to_disable() {
        let env = Env::a57();
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        let out = env.apply(&[OMC]);
        assert_eq!(result(&out, OMC), &ItemResult::DisabledFallback);
        assert_eq!(
            env.sim.state_of(OMC),
            Some(PackageState {
                installed: true,
                disabled: true
            })
        );
        assert_eq!(
            env.writes_with(OMC),
            [
                format!("pm uninstall -k --user 0 {OMC}"),
                format!("pm disable-user --user 0 {OMC}")
            ]
        );
        let c = env.journal().changes().pop().unwrap();
        assert_eq!(
            c.status,
            ChangeStatus::Done {
                after: PackageState {
                    installed: true,
                    disabled: true
                },
                fallback: true
            }
        );
    }

    #[test]
    fn already_disabled_and_refused_is_protected_without_disable() {
        let env = Env::a57();
        // Venía desactivado de antes: si no se deja quitar, la capa 2 no cambiaría nada.
        let pre = PackageState {
            installed: true,
            disabled: true,
        };
        env.sim.set_state(OMC, pre);
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        let out = env.apply(&[OMC]);
        assert_eq!(
            result(&out, OMC),
            &ItemResult::Protected("Failure [-1000]".into())
        );
        assert_eq!(
            env.writes_with(OMC),
            [format!("pm uninstall -k --user 0 {OMC}")]
        );
        assert_eq!(env.sim.state_of(OMC), Some(pre));
    }

    #[test]
    fn refused_twice_is_protected_not_failed() {
        let env = Env::a57();
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.sim.refuse(
            OMC,
            VERB_DISABLE,
            "java.lang.SecurityException: Cannot disable a protected package\n",
        );
        // Código 0 sin cambiar nada también cuenta como negativa.
        env.sim.refuse(RUBIN, VERB_DISABLE, "");
        let out = env.apply(&[OMC, RUBIN]);
        let ItemResult::Protected(detail) = result(&out, OMC) else {
            panic!("{:?}", result(&out, OMC));
        };
        assert!(detail.contains("Failure [-1000]"), "{detail}");
        assert!(detail.contains("SecurityException"), "{detail}");
        assert!(detail.chars().count() <= 300);
        assert!(matches!(result(&out, RUBIN), ItemResult::Protected(_)));
        assert_eq!(out.stopped, None);
        let changes = env.journal().changes();
        assert!(changes
            .iter()
            .all(|c| matches!(c.status, ChangeStatus::Protected { .. })));
    }

    #[test]
    fn protected_detail_is_cut_to_300_chars() {
        let env = Env::a57();
        let long = "Ñ".repeat(400);
        env.sim.refuse(RUBIN, VERB_DISABLE, &long);
        let out = env.apply(&[RUBIN]);
        let ItemResult::Protected(detail) = result(&out, RUBIN) else {
            panic!("{:?}", result(&out, RUBIN));
        };
        assert_eq!(detail.chars().count(), 300);
    }

    #[test]
    fn journal_has_pending_before_command() {
        let env = Env::a57();
        let path = env.store.journal_path(SERIAL);
        let seen: Arc<Mutex<Vec<(String, bool)>>> = Arc::default();
        let sink = Arc::clone(&seen);
        env.sim.before_write(move |cmd| {
            let pkg = cmd.rsplit(' ').next().unwrap().to_string();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let last = text
                .lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .rfind(|v| v["package"] == pkg.as_str());
            let pending = last.is_some_and(|v| v["status"]["kind"] == "pending");
            sink.lock().unwrap().push((cmd.to_string(), pending));
        });
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.apply(&[OMC, RUBIN]);
        let seen = seen.lock().unwrap();
        // Uninstall y disable-user de OMC (capa 2) y disable-user de rubin.
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(seen.iter().all(|(_, pending)| *pending), "{seen:?}");
    }

    #[test]
    fn red_alert_stops_before_next_batch() {
        let env = Env::a57();
        // Primera lectura (base) limpia; la del post-check del lote 1 trae un crash de systemui.
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&fx_in("crash", "systemui_java.txt")),
        );
        let out = env.apply(&TEN);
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
        assert_eq!(out.last_postcheck.as_ref(), Some(pc));
        assert_eq!(out.batches.len(), 1);
        assert_eq!(env.postchecks(), 1);
        assert_eq!(env.sim.writes().len(), 8);
        for pkg in &TEN[8..] {
            assert!(env.writes_with(pkg).is_empty(), "{pkg}");
        }
        // La alerta queda en el historial: el informe no la olvida aunque luego se
        // restaure algo y esa comprobación salga limpia.
        assert_eq!(env.journal().alert_batch(), Some(out.batches[0]));
    }

    #[test]
    fn clean_run_writes_no_alert() {
        let env = Env::a57();
        let out = env.apply(&TEN);
        assert_eq!(out.stopped, None);
        assert!(env.journal().alerts().is_empty());
    }

    #[test]
    fn wrong_device_writes_nothing() {
        let env = Env::new(&devices_ready("RFOTHER999"), &[]);
        let out = env.apply(&TEN);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert!(out.results.is_empty());
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());

        // Dos móviles conectados: tampoco se sabe en cuál se escribiría.
        let two = format!(
            "{}RFOTHER999 device usb:1-2 transport_id:2\n",
            devices_ready(SERIAL)
        );
        let env = Env::new(&two, &[]);
        let out = env.apply(&TEN);
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn copy_from_another_phone_writes_nothing() {
        let env = Env::a57();
        let mut other = env.snap.clone();
        other.serial = "RFOTHER999".into();
        let out = env.apply_with(&TEN, Some(&other), &mut |_| {});
        assert_eq!(out.stopped, Some(StopReason::WrongDevice));
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn no_device_is_device_lost_and_writes_nothing() {
        let env = Env::new("List of devices attached\n\n", &[]);
        let out = env.apply(&TEN);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn device_lost_mid_batch_leaves_pending() {
        let env = Env::a57();
        let third = TEN[2];
        env.sim
            .lose_on(&format!("pm disable-user --user 0 {third}"));
        let out = env.apply(&TEN);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert_eq!(out.results.len(), 2);
        // Nada después del paquete perdido y ningún post-check.
        assert_eq!(env.sim.writes().len(), 3);
        assert_eq!(env.postchecks(), 0);
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 3);
        let lost = changes.iter().find(|c| c.package == third).unwrap();
        assert_eq!(lost.status, ChangeStatus::Pending);
        assert_eq!(out.batches, vec![lost.batch]);
    }

    #[test]
    fn device_lost_reading_state_after_write_leaves_pending() {
        let env = Env::a57();
        // La orden llega, pero la lectura del estado de después ya no.
        env.sim.lose_after_writes(1);
        let out = env.apply(&[OMC, RUBIN]);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert!(out.results.is_empty());
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].package, OMC);
        assert_eq!(changes[0].status, ChangeStatus::Pending);
        assert!(env.writes_with(RUBIN).is_empty());
    }

    #[test]
    fn rejected_package_is_never_touched() {
        let env = Env::a57();
        let out = env.apply(&[KGCLIENT, OMC, "com.example.nadie"]);
        assert_eq!(
            result(&out, KGCLIENT),
            &ItemResult::Rejected(Rejection::Untouchable)
        );
        assert_eq!(
            result(&out, "com.example.nadie"),
            &ItemResult::Rejected(Rejection::NotInProfile)
        );
        assert_eq!(result(&out, OMC), &ItemResult::Uninstalled);
        // Ni se escribe ni se lee su estado (el post-check sí puede mirar que sigue ahí).
        for pkg in [KGCLIENT, "com.example.nadie"] {
            assert!(env.writes_with(pkg).is_empty(), "{pkg}");
            assert!(
                !env.sim
                    .calls()
                    .iter()
                    .any(|c| c.contains("pm list packages") && c.ends_with(pkg)),
                "{pkg}"
            );
        }
        assert!(!env
            .sim
            .calls()
            .iter()
            .any(|c| c.contains("com.example.nadie")));
        assert_eq!(env.journal().changes().len(), 1);
    }

    #[test]
    fn without_original_nothing_is_applied() {
        let env = Env::a57();
        let out = env.apply_with(&[OMC, RUBIN], None, &mut |_| {});
        assert_eq!(out.stopped, None);
        assert_eq!(
            out.results,
            vec![
                (
                    OMC.to_string(),
                    ItemResult::Rejected(Rejection::NoOriginalSnapshot)
                ),
                (
                    RUBIN.to_string(),
                    ItemResult::Rejected(Rejection::NoOriginalSnapshot)
                ),
            ]
        );
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());
    }

    #[test]
    fn read_only_phone_applies_nothing() {
        let mut env = Env::a57();
        // Perfil sin modelos confirmados: el móvil solo se puede mirar.
        env.profile.match_rules.models.clear();
        let out = env.apply(&[OMC, KGCLIENT]);
        assert_eq!(out.stopped, None);
        assert_eq!(
            out.results,
            vec![
                (
                    OMC.to_string(),
                    ItemResult::Rejected(Rejection::ReadOnlyDevice)
                ),
                (
                    KGCLIENT.to_string(),
                    ItemResult::Rejected(Rejection::ReadOnlyDevice)
                ),
            ]
        );
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn rerun_only_touches_what_is_still_installed() {
        let env = Env::a57();
        let first = env.apply(&[OMC, RUBIN]);
        assert_eq!(result(&first, OMC), &ItemResult::Uninstalled);
        assert_eq!(result(&first, RUBIN), &ItemResult::Disabled);
        let writes = env.sim.writes().len();
        let mapsagent = "com.samsung.android.mapsagent";
        // Misma copia `current` (ya vieja): manda el estado real del móvil.
        let second = env.apply(&[OMC, RUBIN, mapsagent]);
        assert_eq!(result(&second, OMC), &ItemResult::AlreadyDone);
        assert_eq!(result(&second, RUBIN), &ItemResult::AlreadyDone);
        assert_eq!(result(&second, mapsagent), &ItemResult::Uninstalled);
        assert_eq!(env.sim.writes().len(), writes + 1);
        assert_eq!(env.journal().changes().len(), 3);
        assert_eq!(second.batches.len(), 1);
        assert!(second.batches[0] > first.batches[0]);
    }

    // --- estado real antes de aplicar ---

    const KIWI: &str = "com.kiwibrowser.browser";
    const BRAVE: &str = "com.brave.browser";

    /// A57 cuyos únicos navegadores son Kiwi y Brave, los dos en el Tier 1.
    fn two_browsers() -> Env {
        Env::with(&devices_ready(SERIAL), &[], |profile, snap| {
            for pkg in [KIWI, BRAVE] {
                profile
                    .debloat
                    .tier_1_telemetry_and_active_cn_bloat
                    .packages
                    .push(DebloatPackage {
                        package: pkg.into(),
                        ..Default::default()
                    });
                snap.packages.all.insert(pkg.into());
            }
            snap.packages.all.remove("com.android.chrome");
        })
    }

    #[test]
    fn second_run_rechecks_browsers_on_the_real_phone() {
        let env = two_browsers();
        let first = env.apply(&[KIWI]);
        assert_eq!(result(&first, KIWI), &ItemResult::Uninstalled);
        // Misma copia `current` (aún dice que Kiwi está): el móvil real ya no lo tiene.
        let second = env.apply(&[BRAVE]);
        assert_eq!(
            result(&second, BRAVE),
            &ItemResult::Rejected(Rejection::NoOtherBrowser)
        );
        assert!(env.writes_with(BRAVE).is_empty());
        assert_eq!(env.journal().changes().len(), 1);
    }

    #[test]
    fn device_lost_while_refreshing_writes_nothing() {
        let env = Env::a57();
        env.sim.lose_on("pm list packages -u");
        let out = env.apply(&[OMC]);
        assert_eq!(out.stopped, Some(StopReason::DeviceLost));
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());
    }

    /// Cambia el historial por una carpeta en la primera escritura: lo siguiente que se anote
    /// (el `Done` de ese paquete) falla aunque se ejecute como administrador.
    pub(crate) fn break_journal_on_first_write(env: &Env) {
        let path = env.store.journal_path(SERIAL);
        let done = Arc::new(Mutex::new(false));
        env.sim.before_write(move |_| {
            let mut done = done.lock().unwrap();
            if !*done {
                *done = true;
                std::fs::remove_file(&path).unwrap();
                std::fs::create_dir(&path).unwrap();
            }
        });
    }

    #[test]
    fn journal_failure_after_write_still_runs_postcheck() {
        let env = Env::a57();
        break_journal_on_first_write(&env);
        let out = env.apply(&[OMC, RUBIN]);
        assert!(
            matches!(out.stopped, Some(StopReason::JournalFailed(_))),
            "{:?}",
            out.stopped
        );
        assert_eq!(env.postchecks(), 1);
        assert_eq!(out.last_postcheck, Some(PostCheck { problems: vec![] }));
        // El `Pending` de OMC sí quedó escrito: su lote cuenta.
        assert_eq!(out.batches.len(), 1);
        assert!(env.writes_with(RUBIN).is_empty());
    }

    #[test]
    fn journal_failure_with_red_alert_reports_red_alert() {
        let env = Env::a57();
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&fx_in("crash", "systemui_java.txt")),
        );
        break_journal_on_first_write(&env);
        let out = env.apply(&[OMC, RUBIN]);
        assert!(
            matches!(out.stopped, Some(StopReason::RedAlert(_))),
            "{:?}",
            out.stopped
        );
        assert_eq!(env.postchecks(), 1);
        assert!(env.writes_with(RUBIN).is_empty());
    }

    #[test]
    fn outcome_serializes_with_kind_and_detail() {
        let out = ApplyOutcome {
            results: vec![
                ("a.b".into(), ItemResult::Protected("Failure".into())),
                ("c.d".into(), ItemResult::Rejected(Rejection::KeepTier)),
                ("e.f".into(), ItemResult::DisabledFallback),
            ],
            batches: vec![3],
            stopped: Some(StopReason::RedAlert(PostCheck {
                problems: vec![Problem::SystemUiDown],
            })),
            last_postcheck: None,
            layer3: None,
        };
        let v = serde_json::to_value(&out).unwrap();
        assert_eq!(
            v["results"][0],
            serde_json::json!(["a.b", {"kind": "protected", "detail": "Failure"}])
        );
        assert_eq!(
            v["results"][1][1],
            serde_json::json!({"kind": "rejected", "detail": "keep_tier"})
        );
        assert_eq!(
            v["results"][2][1],
            serde_json::json!({"kind": "disabled_fallback"})
        );
        assert_eq!(v["stopped"]["kind"], "red_alert");
        assert_eq!(
            v["stopped"]["detail"]["problems"][0],
            serde_json::json!({"kind": "system_ui_down"})
        );
        assert_eq!(
            serde_json::to_value(StopReason::WrongDevice).unwrap(),
            serde_json::json!({"kind": "wrong_device"})
        );
        assert_eq!(
            serde_json::to_value(StopReason::JournalFailed("sin espacio".into())).unwrap(),
            serde_json::json!({"kind": "journal_failed", "detail": "sin espacio"})
        );
        assert_eq!(
            serde_json::to_value(ItemStatus::Proposed { selected: true }).unwrap(),
            serde_json::json!({"kind": "proposed", "detail": {"selected": true}})
        );
        assert_eq!(
            serde_json::to_value(ItemStatus::Blocked(Rejection::Untouchable)).unwrap(),
            serde_json::json!({"kind": "blocked", "detail": "untouchable"})
        );
    }
}
