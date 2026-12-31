//! Motor de limpieza: propone el plan a partir de la copia y lo aplica en lotes, con el
//! verificador antes de cada cambio, el historial escrito antes de cada orden y el post-check
//! después de cada lote (alerta roja).

use std::collections::BTreeSet;
use std::io;

use serde::Serialize;

use crate::adb::{
    parse_package_list, Adb, AdbError, AppOp, AppOpMode, DeviceState, PackageState, WriteCommand,
};
use crate::bypass::Gate;
use crate::device::{connection_state_identified, ConnectionState};
use crate::journal::{AlertEntry, ChangeEntry, ChangeStatus, Journal, TweakStatus};
use crate::profiles::{DebloatPackage, Profile};
use crate::report::{change_is_superseded, unresolved_alert};
use crate::safety::{
    policy_action, postcheck, precheck, Action, ChangeRequest, PostCheck, Problem, Rejection,
    WriteContext,
};
use crate::session::{now_rfc3339, StepId};
use crate::settings::Level;
use crate::snapshot::Snapshot;
use crate::tweaks::{apply_tweaks, Tweak, TweakOutcome};
use crate::wireless::hardware_map;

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
    /// Viene en el sistema del móvil (`pm list packages -s`). `None` si no se sabe: ya no está
    /// instalada y la copia original tampoco la tiene.
    pub system: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DebloatPlan {
    pub items: Vec<PlanItem>,
    /// Paquetes del Tier 4 presentes en el móvil: se dejan tal cual.
    pub kept: Vec<PlanItem>,
    /// Intocables presentes en el móvil.
    pub protected_count: usize,
    /// Móvil sin perfil propio: la lista sale de cruzar sus apps con la de UAD-ng.
    pub generic: bool,
    /// Ese móvil necesita la lista de UAD-ng y no se pudo descargar (ni había una guardada).
    /// La pone quien descarga la lista; el plan no usa internet.
    pub uad_missing: bool,
}

/// Android solo lo dice de las apps instaladas: una ya desinstalada no sale en `-s` aunque sea del
/// sistema, así que se mira en la copia original.
fn comes_with_system(ctx: &WriteContext, pkg: &str) -> Option<bool> {
    std::iter::once(ctx.current)
        .chain(ctx.original)
        .map(|s| &s.packages)
        .find(|l| l.all.contains(pkg))
        .map(|l| l.system.contains(pkg))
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
        Action::UninstallOnPhone => (
            WriteCommand::UninstallPrompt {
                package: package.clone(),
            },
            WriteCommand::InstallExisting { package },
        ),
    }
}

fn plan_item(
    p: &DebloatPackage,
    tier: u8,
    action: Action,
    status: ItemStatus,
    system: Option<bool>,
) -> PlanItem {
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
        system,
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
                // Desactivado ahora en el móvil (por Globbie, a mano o con otra app como Hail):
                // ya no molesta, aunque la acción sea quitar. Solo se propone lo que sigue activo.
                // Las de `/data/preload` no: se quieren desinstaladas (ver abajo).
                || (*action != Action::UninstallOnPhone && lists.disabled.contains(pkg))
                // Desactivado ya antes de Globbie: se deja así aunque luego se activara.
                || (*action != Action::UninstallOnPhone
                    && ctx.original.is_some_and(|o| o.packages.disabled.contains(pkg)))
            {
                ItemStatus::AlreadyDone
            } else {
                let req = ChangeRequest {
                    package: pkg.to_string(),
                    action: *action,
                };
                match precheck(ctx, &req, &plan) {
                    Err(r) => ItemStatus::Blocked(r),
                    // Una app de `/data/preload` ya desactivada se puede desinstalar del todo,
                    // pero no se marca sola: ya no está activa.
                    Ok(()) => ItemStatus::Proposed {
                        selected: *tier <= 2
                            && !(*action == Action::UninstallOnPhone
                                && lists.disabled.contains(pkg)),
                    },
                }
            };
            plan_item(p, *tier, *action, status, comes_with_system(ctx, pkg))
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
                comes_with_system(ctx, &p.package),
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
        generic: ctx.profile.generic.is_some(),
        uad_missing: false,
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
    /// App de `/data/preload`: no se toca aquí, la desinstala el usuario en el móvil después.
    WaitingOnPhone,
    /// El usuario aceptó la ventana de Android y la app se fue.
    UninstalledOnPhone,
    /// El usuario no aceptó: la app se ha vuelto a desactivar.
    SkippedOnPhone,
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
        // Estas no se quitan por ADB (OriginOS 7 lo rechaza): van por `start_phone_uninstall`.
        Action::UninstallOnPhone => {
            return failed("Esta app se desinstala en el móvil, no por ADB.".to_string())
        }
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

/// El único móvil conectado es `phone` (el nombre con el que se guarda, ver
/// `ConnectionState::phone_serial`) y `adb` apunta a él, por cable o por Wi-Fi. Si no, por qué
/// hay que parar: otro móvil (o varios) → `WrongDevice`; ninguno, sin respuesta o sin poder
/// saber cuál es → `DeviceLost`.
pub(crate) fn check_device(adb: &Adb, phone: &str) -> Option<StopReason> {
    let Ok(devices) = adb.devices() else {
        return Some(StopReason::DeviceLost);
    };
    let state = connection_state_identified(&devices, &hardware_map(adb, &devices));
    match &state {
        ConnectionState::Ready { .. } if state.is_phone(phone) => {}
        ConnectionState::Ready { .. } if state.phone_serial().is_none() => {
            return Some(StopReason::DeviceLost)
        }
        ConnectionState::Ready { .. } | ConnectionState::Multiple { .. } => {
            return Some(StopReason::WrongDevice)
        }
        _ => return Some(StopReason::DeviceLost),
    }
    // Todo lo conectado es el mismo móvil: basta con que la conexión de `adb` siga abierta (se
    // pudo quitar el cable y quedar solo la Wi-Fi).
    let target_ready = adb.serial().is_none_or(|s| {
        devices
            .iter()
            .any(|d| d.serial == s && d.state == DeviceState::Device)
    });
    (!target_ready).then_some(StopReason::DeviceLost)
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
                    if ctx.profile.verifier_freeze(p).is_some() {
                        Action::Disable
                    } else {
                        Action::Uninstall
                    }
                },
                |(_, a)| a,
            ),
        })
        .collect();
    apply_debloat_requests(adb, ctx, journal, session, &requests, progress)
}

/// Como `apply_debloat`, con la acción ya decidida (la del historial al volver a aplicar
/// tras una actualización). El verificador, el historial y el post-check son los mismos.
pub fn apply_debloat_requests(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    requests: &[ChangeRequest],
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
    let requests: Vec<ChangeRequest> = requests
        .iter()
        .filter(|r| unique.insert(r.package.as_str()))
        .cloned()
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

    // Las apps de `/data/preload` no se tocan aquí: se miran después de los lotes.
    let (on_phone, accepted): (Vec<_>, Vec<_>) = accepted
        .into_iter()
        .partition(|r| r.action == Action::UninstallOnPhone);

    // Apps que el sistema protegió en la última limpieza que las tocó (su último cambio en el
    // historial quedó en `Protected`) y siguen como en la copia: no se vuelven a intentar.
    let mut last_change: std::collections::BTreeMap<String, ChangeEntry> = Default::default();
    for c in journal.changes() {
        last_change.insert(c.package.clone(), c);
    }
    let known_protected = |req: &ChangeRequest, before: PackageState| {
        last_change.get(&req.package).is_some_and(|c| {
            matches!(c.status, ChangeStatus::Protected { .. })
                && c.action == req.action
                && c.original == before
        })
    };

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
            if known_protected(req, before) {
                outcome.results.push((
                    pkg.to_string(),
                    ItemResult::Protected(
                        "El sistema ya lo protegió en una limpieza anterior; no se repite.".into(),
                    ),
                ));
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

    // Apps de `/data/preload`: solo se lee su estado; las desinstala el usuario en el móvil.
    for req in on_phone {
        let pkg = req.package.as_str();
        let r = match adb.package_state(pkg) {
            Ok(st) if st.installed => ItemResult::WaitingOnPhone,
            Ok(_) => {
                let known = PackageState::from_lists(&original.packages, pkg).is_some()
                    || ctx.current.packages.uninstalled_user0.contains(pkg);
                if known {
                    ItemResult::AlreadyDone
                } else {
                    ItemResult::NotPresent
                }
            }
            Err(AdbError::DeviceLost(_)) => {
                outcome.stopped = Some(StopReason::DeviceLost);
                return Ok(outcome);
            }
            Err(e) => ItemResult::Failed(e.to_string()),
        };
        outcome.results.push((pkg.to_string(), r));
    }

    // Capa 3: lo que el sistema no deja quitar ni desactivar, al menos sin segundo plano.
    // Nunca un intocable, y solo paquetes con acción en los Tier 1 a 3. Si la ROM ignora una
    // operación sin root (`layer3_appops_refused_by_rom`), ni se intenta.
    let untouchable = ctx.profile.all_untouchable();
    let layer3_ops: Vec<AppOp> = [AppOp::RunInBackground, AppOp::RunAnyInBackground]
        .into_iter()
        .filter(|op| !ctx.profile.layer3_op_refused(*op))
        .collect();
    let layer3: Vec<Tweak> = outcome
        .results
        .iter()
        .filter(|(p, r)| {
            matches!(r, ItemResult::Protected(_))
                && !untouchable.contains(p.as_str())
                // Las UNINSTALL_ON_PHONE no acaban «protegidas»: esperan a la ventana del móvil.
                && policy_action(ctx.profile, p).is_some()
        })
        .flat_map(|(p, _)| {
            layer3_ops.iter().copied().map(move |op| Tweak::AppOp {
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

/// Por qué no se pudo seguir con una desinstalación en el móvil.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum DebloatError {
    /// El verificador la rechaza: no se manda nada al móvil.
    Rejected(Rejection),
    DeviceLost,
    WrongDevice,
    /// No se pudo escribir el historial en el PC. Lleva el error de E/S.
    JournalFailed(String),
    Failed(String),
}

impl DebloatError {
    pub fn message_es(&self) -> String {
        match self {
            DebloatError::Rejected(r) => r.message_es().to_string(),
            DebloatError::DeviceLost => {
                "Se ha perdido la conexión con el móvil. Vuelve a conectarlo.".to_string()
            }
            DebloatError::WrongDevice => {
                "El móvil conectado no es el de la copia de seguridad.".to_string()
            }
            DebloatError::JournalFailed(e) => {
                format!("No se pudo escribir el historial en el PC: {e}")
            }
            DebloatError::Failed(e) => e.clone(),
        }
    }
}

impl std::fmt::Display for DebloatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message_es())
    }
}

impl std::error::Error for DebloatError {}

/// Lo que se ve en el móvil mientras espera la respuesta del usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptState {
    /// La app ya no está instalada: el usuario aceptó.
    Gone,
    StillInstalled,
}

fn device_error(reason: StopReason) -> DebloatError {
    match reason {
        StopReason::WrongDevice => DebloatError::WrongDevice,
        _ => DebloatError::DeviceLost,
    }
}

fn read_error(e: AdbError) -> DebloatError {
    match e {
        AdbError::DeviceLost(_) => DebloatError::DeviceLost,
        other => DebloatError::Failed(format!("No se pudo leer el móvil: {other}")),
    }
}

/// Lote del historial de las desinstalaciones en el móvil: todas las de una tanda comparten el
/// suyo (si lo último que se anotó es una de la misma sesión, se sigue en él).
fn phone_batch(journal: &Journal, session: &str) -> u64 {
    let next = journal.next_batch();
    journal
        .changes()
        .into_iter()
        .max_by_key(|c| c.id)
        .filter(|c| c.action == Action::UninstallOnPhone && c.session == session)
        .map_or(next, |c| if c.batch + 1 == next { c.batch } else { next })
}

/// Anota que el cambio falló y devuelve el error con el que seguir. Si el historial no se
/// puede escribir, gana ese error.
fn fail_entry(
    journal: &mut Journal,
    entry: &mut ChangeEntry,
    detail: String,
    err: DebloatError,
) -> DebloatError {
    entry.status = ChangeStatus::Failed { detail };
    match journal.record_change(entry) {
        Ok(()) => err,
        Err(e) => DebloatError::JournalFailed(e.to_string()),
    }
}

/// Empieza a desinstalar en el móvil una app de `/data/preload`: verificador, historial en
/// `Pending`, activarla si está desactivada y abrir la ventana de Android para desinstalarla
/// (`am start -a android.intent.action.DELETE`). El usuario la acepta en el móvil; después se
/// mira con `poll_phone_uninstall` y se termina con `finish_phone_uninstall`.
pub fn start_phone_uninstall(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    session: &str,
    package: &str,
) -> Result<(), DebloatError> {
    let serial = ctx.current.serial.as_str();
    if let Some(reason) = check_device(adb, serial) {
        return Err(device_error(reason));
    }
    if ctx.original.is_some_and(|o| o.serial != serial) {
        return Err(DebloatError::WrongDevice);
    }
    // La interfaz cierra cada app antes de abrir la siguiente: lo que siga en `Pending` es de
    // una tanda que se cortó, y se cierra antes de empezar.
    reconcile_phone_uninstalls(adb, ctx, journal)?;
    // El verificador mira el estado real del móvil, no la copia.
    let fresh = ctx.current.refreshed(adb).map_err(read_error)?;
    let ctx = &WriteContext {
        profile: ctx.profile,
        current: &fresh,
        original: ctx.original,
    };
    let req = ChangeRequest {
        package: package.to_string(),
        action: Action::UninstallOnPhone,
    };
    precheck(ctx, &req, std::slice::from_ref(&req)).map_err(DebloatError::Rejected)?;
    let before = adb.package_state(package).map_err(read_error)?;
    if !before.installed {
        return Err(DebloatError::Failed(
            "Esta app ya no está instalada en el móvil.".to_string(),
        ));
    }
    let original = ctx
        .original
        .and_then(|o| PackageState::from_lists(&o.packages, package))
        .ok_or(DebloatError::Rejected(Rejection::NotInOriginal))?;

    let mut entry = ChangeEntry {
        id: journal.next_id(),
        batch: phone_batch(journal, session),
        ts: now_rfc3339(),
        session: session.to_string(),
        package: package.to_string(),
        name: package_name(ctx, package),
        action: Action::UninstallOnPhone,
        original,
        status: ChangeStatus::Pending,
    };
    journal
        .record_change(&entry)
        .map_err(|e| DebloatError::JournalFailed(e.to_string()))?;

    let lost = |e: AdbError| match e {
        AdbError::DeviceLost(_) => Some(DebloatError::DeviceLost),
        _ => None,
    };
    // Desactivada de antes: sin activarla, Android no abre la ventana.
    let mut enabled_here = false;
    if before.disabled {
        let enable = WriteCommand::Enable {
            package: package.to_string(),
        };
        if let Err(e) = adb.shell_write(&enable) {
            return match lost(e.clone()) {
                Some(l) => Err(l),
                None => Err(fail_entry(
                    journal,
                    &mut entry,
                    e.to_string(),
                    DebloatError::Failed(e.to_string()),
                )),
            };
        }
        enabled_here = true;
        match adb.package_state(package) {
            Ok(st) if !st.disabled => {}
            Ok(_) => {
                let detail = "No se pudo activar la app para desinstalarla.".to_string();
                let err = DebloatError::Failed(detail.clone());
                return Err(fail_entry(journal, &mut entry, detail, err));
            }
            Err(AdbError::DeviceLost(_)) => return Err(DebloatError::DeviceLost),
            Err(e) => {
                let mut detail = format!("No se pudo comprobar el estado tras activar la app: {e}");
                if !disable_again(adb, ctx, package) {
                    detail.push_str(" Además, la app se ha quedado activada.");
                }
                let err = DebloatError::Failed(detail.clone());
                return Err(fail_entry(journal, &mut entry, detail, err));
            }
        }
    }

    let prompt = WriteCommand::UninstallPrompt {
        package: package.to_string(),
    };
    let detail = match adb.shell_write(&prompt) {
        Ok(out) if Adb::am_start_ok(&out) => return Ok(()),
        Ok(out) => format!(
            "No se pudo abrir la ventana de desinstalar: {}",
            detail_of(&[out.stdout, out.stderr])
        ),
        Err(e) => match lost(e.clone()) {
            Some(l) => return Err(l),
            None => e.to_string(),
        },
    };
    // La ventana no se abrió: si la activamos nosotros, se vuelve a dejar apagada, por el mismo
    // camino que al saltar la app (verificador, orden y lectura del estado real).
    let mut detail = detail;
    if enabled_here && !disable_again(adb, ctx, package) {
        detail.push_str(" Además, la app se ha quedado activada.");
    }
    let err = DebloatError::Failed(detail.clone());
    Err(fail_entry(journal, &mut entry, detail, err))
}

/// Vuelve a desactivar `package` con el verificador y leyendo el estado real después. `true` si
/// la app ya no está activa (desactivada o quitada).
fn disable_again(adb: &Adb, ctx: &WriteContext, package: &str) -> bool {
    let req = ChangeRequest {
        package: package.to_string(),
        action: Action::Disable,
    };
    if precheck(ctx, &req, std::slice::from_ref(&req)).is_err() {
        return false;
    }
    let disable = WriteCommand::Disable {
        package: package.to_string(),
    };
    matches!(
        attempt(adb, &disable, &mut Vec::new()),
        Attempt::State(st) if !st.installed || st.disabled
    )
}

/// Solo lectura: ¿sigue instalada la app cuya ventana de desinstalar está abierta?
pub fn poll_phone_uninstall(adb: &Adb, package: &str) -> Result<PromptState, AdbError> {
    let out = adb.shell_read(&["pm", "list", "packages", package])?;
    Ok(if parse_package_list(&out).contains(package) {
        PromptState::StillInstalled
    } else {
        PromptState::Gone
    })
}

/// Cierra la desinstalación empezada con `start_phone_uninstall`, mirando el estado real.
/// Si la app ya no está, está hecha (`UninstalledOnPhone`). Si sigue y el usuario ha desistido
/// (`gave_up`), se vuelve a desactivar (`SkippedOnPhone`, anotado como `fallback`). Si sigue y
/// nadie ha desistido, es un error y el cambio queda `Pending`.
pub fn finish_phone_uninstall(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    package: &str,
    gave_up: bool,
) -> Result<ItemResult, DebloatError> {
    let mut pending: Vec<ChangeEntry> = pending_phone_uninstalls(journal)
        .into_iter()
        .filter(|c| c.package == package)
        .collect();
    let mut entry = pending.pop().ok_or_else(|| {
        DebloatError::Failed(format!(
            "No hay ninguna desinstalación empezada de {package}."
        ))
    })?;
    let result = finish_entry(adb, ctx, journal, &mut entry, gave_up);
    // Las que quedaron de antes (se perdió el móvil con la ventana abierta) se cierran igual:
    // el estado del móvil es uno solo.
    if entry.status != ChangeStatus::Pending {
        for mut old in pending {
            old.status = entry.status.clone();
            journal
                .record_change(&old)
                .map_err(|e| DebloatError::JournalFailed(e.to_string()))?;
        }
    }
    result
}

/// Desinstalaciones en el móvil que siguen en `Pending`, de la más antigua a la más nueva.
fn pending_phone_uninstalls(journal: &Journal) -> Vec<ChangeEntry> {
    let mut v: Vec<ChangeEntry> = journal
        .changes()
        .into_iter()
        .filter(|c| c.action == Action::UninstallOnPhone && c.status == ChangeStatus::Pending)
        .collect();
    v.sort_by_key(|c| c.id);
    v
}

/// Cierra, con el estado real del móvil, las desinstalaciones en el móvil que quedaron en
/// `Pending` (se perdió el móvil o se cerró Globbie con la ventana abierta): si la app ya no está,
/// hecha; si sigue, se vuelve a desactivar como al saltarla (verificador, orden y lectura del
/// estado real). Devuelve lo que pasó con cada app; una que no se pudo cerrar queda anotada
/// como fallida en el historial y no frena a las demás. Sin móvil o sin historial, error.
pub fn reconcile_phone_uninstalls(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
) -> Result<Vec<(String, ItemResult)>, DebloatError> {
    let mut packages: Vec<String> = Vec::new();
    for c in pending_phone_uninstalls(journal) {
        if !packages.contains(&c.package) {
            packages.push(c.package);
        }
    }
    let mut out = Vec::new();
    for package in packages {
        match finish_phone_uninstall(adb, ctx, journal, &package, true) {
            Ok(r) => out.push((package, r)),
            Err(e @ (DebloatError::DeviceLost | DebloatError::JournalFailed(_))) => return Err(e),
            Err(e) => out.push((package, ItemResult::Failed(e.message_es()))),
        }
    }
    Ok(out)
}

/// `finish_phone_uninstall` para una entrada concreta.
fn finish_entry(
    adb: &Adb,
    ctx: &WriteContext,
    journal: &mut Journal,
    entry: &mut ChangeEntry,
    gave_up: bool,
) -> Result<ItemResult, DebloatError> {
    let package = entry.package.clone();
    let package = package.as_str();
    let state = adb.package_state(package).map_err(read_error)?;
    let record = |journal: &mut Journal, entry: &mut ChangeEntry, status: ChangeStatus| {
        entry.status = status;
        journal
            .record_change(entry)
            .map_err(|e| DebloatError::JournalFailed(e.to_string()))
    };

    if !state.installed {
        record(
            journal,
            entry,
            ChangeStatus::Done {
                after: state,
                fallback: false,
            },
        )?;
        return Ok(ItemResult::UninstalledOnPhone);
    }
    if !gave_up {
        return Err(DebloatError::Failed(
            "La app sigue instalada: falta pulsar «Aceptar» en el móvil.".to_string(),
        ));
    }

    // El usuario no ha aceptado: la app se vuelve a desactivar para que no quede activa.
    if state.disabled {
        record(
            journal,
            entry,
            ChangeStatus::Done {
                after: state,
                fallback: true,
            },
        )?;
        return Ok(ItemResult::SkippedOnPhone);
    }
    let fresh = ctx.current.refreshed(adb).map_err(read_error)?;
    let ctx = &WriteContext {
        profile: ctx.profile,
        current: &fresh,
        original: ctx.original,
    };
    let req = ChangeRequest {
        package: package.to_string(),
        action: Action::Disable,
    };
    if let Err(r) = precheck(ctx, &req, std::slice::from_ref(&req)) {
        let detail = r.message_es().to_string();
        return Err(fail_entry(
            journal,
            entry,
            detail,
            DebloatError::Rejected(r),
        ));
    }
    let mut outputs = Vec::new();
    let disable = WriteCommand::Disable {
        package: package.to_string(),
    };
    match attempt(adb, &disable, &mut outputs) {
        Attempt::Lost => Err(DebloatError::DeviceLost),
        Attempt::Unreadable(e) => {
            let err = DebloatError::Failed(e.clone());
            Err(fail_entry(journal, entry, e, err))
        }
        Attempt::State(after) if after.installed && after.disabled => {
            record(
                journal,
                entry,
                ChangeStatus::Done {
                    after,
                    fallback: true,
                },
            )?;
            Ok(ItemResult::SkippedOnPhone)
        }
        Attempt::State(_) => {
            let said = detail_of(&outputs);
            let detail = if said.is_empty() {
                "No se pudo volver a desactivar la app.".to_string()
            } else {
                format!("No se pudo volver a desactivar la app: {said}")
            };
            record(
                journal,
                entry,
                ChangeStatus::Failed {
                    detail: detail.clone(),
                },
            )?;
            Ok(ItemResult::Failed(detail))
        }
    }
}

/// Post-check al terminar la tanda de desinstalaciones en el móvil. Con problemas, igual que
/// tras un lote de la limpieza: móvil perdido, o alerta roja anotada en el lote de la tanda.
pub fn postcheck_phone_uninstalls(
    adb: &Adb,
    profile: &Profile,
    original: &Snapshot,
    journal: &mut Journal,
    baseline: &str,
) -> (PostCheck, Option<StopReason>) {
    let batch = last_phone_batch(journal).unwrap_or(0);
    check_batch(adb, profile, original, baseline, journal, batch)
}

/// Registro de crashes del móvil ahora mismo: la base con la que se compara el post-check de
/// una tanda de desinstalaciones en el móvil (hay que tomarla al empezar la tanda).
pub fn crash_baseline_now(adb: &Adb) -> Result<String, DebloatError> {
    adb.shell_read(&["logcat", "-d", "-b", "crash"])
        .map_err(read_error)
}

/// Lote de la última desinstalación en el móvil anotada en el historial.
pub fn last_phone_batch(journal: &Journal) -> Option<u64> {
    journal
        .changes()
        .iter()
        .filter(|c| c.action == Action::UninstallOnPhone)
        .map(|c| c.batch)
        .max()
}

/// Mensaje común de los motivos de la puerta del paso 6: qué hacer con lo que quedó a medias.
const GATE_FIX_ES: &str = "Restáuralos en «Restaurar e historial» o vuelve a intentarlo.";

/// Puerta del paso 6 «Limpieza»: abierta si no queda nada a medias. Cierran la puerta una
/// alerta roja sin resolver, los cambios de paquetes sin confirmar o fallidos y los ajustes del
/// paso 6 sin confirmar que no se han restaurado. Sin cambios también está abierta: puede no haber nada que quitar.
pub fn debloat_gate(journal: &Journal) -> Gate {
    let mut reasons = Vec::new();
    if let Some(batch) = unresolved_alert(journal) {
        reasons.push(format!(
            "Hubo una alerta roja: restaura en «Restaurar e historial» todos los cambios hasta el lote {batch}."
        ));
    }
    let (mut pending, mut failed) = (Vec::new(), Vec::new());
    let add = |list: &mut Vec<String>, name: String| {
        if !list.contains(&name) {
            list.push(name);
        }
    };
    let changes = journal.changes();
    for c in &changes {
        if journal.restored(c.id) || change_is_superseded(c, &changes, journal) {
            continue;
        }
        let name = c.name.clone().unwrap_or_else(|| c.package.clone());
        match c.status {
            ChangeStatus::Pending => add(&mut pending, name),
            ChangeStatus::Failed { .. } => add(&mut failed, name),
            _ => {}
        }
    }
    for t in journal.tweaks() {
        if t.step != StepId::Debloat || journal.restored(t.id) {
            continue;
        }
        // Un permiso de la capa 3 que el móvil no acepta no deja nada a medias: Globbie lee el
        // valor después de mandarlo y «falló» quiere decir que sigue como estaba (OriginOS 7
        // ignora `appops set … ignore` en sus apps, visto en el X500 el 18 dic). No cierra.
        if t.status == TweakStatus::Pending {
            add(&mut pending, t.tweak.label_es());
        }
    }
    if !pending.is_empty() {
        reasons.push(format!(
            "Hay cambios sin confirmar: {}. {GATE_FIX_ES}",
            pending.join(", ")
        ));
    }
    if !failed.is_empty() {
        reasons.push(format!(
            "Hay cambios que fallaron: {}. {GATE_FIX_ES}",
            failed.join(", ")
        ));
    }
    Gate {
        open: reasons.is_empty(),
        reasons,
    }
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
    fn an_uninstalled_system_app_is_not_taken_for_a_normal_one() {
        let p = bundled_profile("samsung-oneui");
        let original = a57_snapshot();
        let mut now = original.clone();
        for list in [&mut now.packages.all, &mut now.packages.system] {
            list.remove(OMC);
        }
        now.packages.uninstalled_user0.insert(OMC.into());
        let system =
            |original| item(&plan_debloat(&ctx(&p, &now, original), Level::Novato), OMC).system;
        assert_eq!(system(Some(&original)), Some(true));
        assert_eq!(system(None), None);
    }

    #[test]
    fn plan_says_which_apps_come_with_the_system() {
        let p = bundled_profile("samsung-oneui");
        let mut s = a57_snapshot();
        let system =
            |s: &Snapshot| item(&plan_debloat(&ctx(&p, s, Some(s)), Level::Novato), OMC).system;
        assert_eq!(system(&s), Some(true));
        s.packages.system.remove(OMC);
        assert_eq!(system(&s), Some(false));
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
        // Desactivado después de la copia original (a mano, con Hail...) y con acción quitar:
        // ya no está activo, así que no se vuelve a proponer (pedido de Detri, 16 dic).
        let mut cur2 = orig.clone();
        cur2.packages.disabled.insert(OMC.into());
        let plan2 = plan_debloat(&ctx(&p, &cur2, Some(&orig)), Level::Avanzado);
        assert_eq!(item(&plan2, OMC).status, ItemStatus::AlreadyDone);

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
    fn protected_in_a_previous_cleanup_is_not_retried() {
        // Vivo X500, 21 dic: cada limpieza volvía a mandar quitar y desactivar a las 16 apps
        // que el sistema protege. Si la última vez quedó protegida y sigue igual, no se
        // vuelve a intentar: sale como protegida sin ninguna orden de escritura.
        let env = Env::a57();
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.sim.refuse(OMC, VERB_DISABLE, "SecurityException\n");
        let first = env.apply(&[OMC]);
        assert!(matches!(result(&first, OMC), ItemResult::Protected(_)));
        let writes_before = env.writes_with(OMC).len();
        assert_eq!(writes_before, 2);
        let changes_before = env.journal().changes().len();

        let second = env.apply(&[OMC, RUBIN]);
        assert!(matches!(result(&second, OMC), ItemResult::Protected(_)));
        assert_eq!(env.writes_with(OMC).len(), writes_before);
        assert_eq!(env.journal().changes().len(), changes_before + 1);
        // Las demás apps siguen su camino.
        assert!(matches!(
            result(&second, RUBIN),
            ItemResult::Uninstalled | ItemResult::Disabled
        ));
        assert!(!env.writes_with(RUBIN).is_empty());
    }

    #[test]
    fn protected_app_is_retried_if_it_changed_since() {
        // Si la app ya no está como en la copia (por ejemplo la desactivó la persona a mano),
        // no se da por protegida: se mira de nuevo.
        let env = Env::a57();
        env.sim.refuse(OMC, VERB_UNINSTALL, "Failure [-1000]\n");
        env.sim.refuse(OMC, VERB_DISABLE, "SecurityException\n");
        env.apply(&[OMC]);
        env.sim.set_state(
            OMC,
            PackageState {
                installed: true,
                disabled: true,
            },
        );
        env.apply(&[OMC]);
        assert_eq!(env.writes_with(OMC).len(), 3);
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
    fn same_phone_usb_and_wifi_does_not_stop_writes() {
        let devices = format!(
            "{}192.168.1.20:41234 device model:SM_A576B transport_id:2\n",
            devices_ready(SERIAL)
        );
        let env = Env::new(
            &devices,
            &[(
                "getprop ro.serialno",
                CommandOutput::ok(&format!("{SERIAL}\n")),
            )],
        );
        // El serial de Wi-Fi no pasa por `key()` del A57: se registra a mano.
        env.sim.base.on_ok(
            "adb -s 192.168.1.20:41234 shell getprop ro.serialno",
            &format!("{SERIAL}\n"),
        );
        env.sim.base.on_ok(
            &format!("adb -s {SERIAL} shell getprop ro.serialno"),
            &format!("{SERIAL}\n"),
        );
        env.sim
            .base
            .on_ok("adb -s 192.168.1.20:41234 devices -l", &devices);
        let usb = Adb::new(&env.sim, PathBuf::from("adb")).with_serial(SERIAL.to_string());
        assert_eq!(check_device(&usb, SERIAL), None);
        // Con adb apuntando a la Wi-Fi sigue siendo el mismo móvil.
        let wifi = usb.scoped("192.168.1.20:41234");
        assert_eq!(check_device(&wifi, SERIAL), None);
        // La dirección no es el nombre de ningún móvil.
        assert_eq!(
            check_device(&wifi, "192.168.1.20:41234"),
            Some(StopReason::WrongDevice)
        );
    }

    #[test]
    fn wifi_phone_is_checked_by_its_serialno_not_by_its_address() {
        const WIFI: &str = "192.168.1.20:41234";
        let check = |devices: &str, serialno: Option<&str>| {
            let r = FakeRunner::new();
            r.on_ok(&format!("adb -s {WIFI} devices -l"), devices);
            if let Some(s) = serialno {
                r.on_ok(
                    &format!("adb -s {WIFI} shell getprop ro.serialno"),
                    &format!("{s}\n"),
                );
            }
            r.on_ok(
                &format!("adb -s {SERIAL} shell getprop ro.serialno"),
                &format!("{SERIAL}\n"),
            );
            let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(WIFI.to_string());
            check_device(&adb, SERIAL)
        };
        let wifi = format!("List of devices attached\n{WIFI} device model:SM_A576B\n");
        assert_eq!(check(&wifi, Some(SERIAL)), None);
        // Otro móvil en la misma dirección.
        assert_eq!(
            check(&wifi, Some("RFOTHER999")),
            Some(StopReason::WrongDevice)
        );
        // No contesta quién es: no se escribe.
        assert_eq!(check(&wifi, None), Some(StopReason::DeviceLost));
        // La Wi-Fi se fue y solo queda el cable: la conexión de `adb` ya no existe.
        assert_eq!(
            check(&devices_ready(SERIAL), None),
            Some(StopReason::DeviceLost)
        );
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

    // --- apps de /data/preload: las desinstala el usuario en el móvil ---

    const TAOBAO: &str = "com.taobao.taobao";
    const VHOME: &str = "com.vivo.vhome";
    const EPM: &str = "com.vivo.epm";

    /// El Vivo X500 real, con su perfil y la copia real como original.
    struct VivoEnv {
        profile: Profile,
        snap: Snapshot,
        sim: PhoneSim,
        store: SessionStore,
        _dir: tempfile::TempDir,
    }

    impl VivoEnv {
        fn new() -> VivoEnv {
            VivoEnv::build("1234\n", &devices_ready(SERIAL))
        }

        fn with_pidof(pidof: &str) -> VivoEnv {
            VivoEnv::build(pidof, &devices_ready(SERIAL))
        }

        fn build(pidof: &str, devices: &str) -> VivoEnv {
            use crate::test_support::{fx, vivo_profile, x500_snapshot};
            let base: FakeRunner =
                fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
            base.on_ok(&key("pidof com.android.systemui"), pidof);
            base.on_ok(&format!("adb -s {SERIAL} devices -l"), devices);
            let snap = x500_snapshot();
            let sim = PhoneSim::new(base, SERIAL, &snap.packages);
            let dir = tempfile::tempdir().unwrap();
            VivoEnv {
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

        fn ctx(&self) -> WriteContext<'_> {
            ctx(&self.profile, &self.snap, Some(&self.snap))
        }

        fn journal(&self) -> Journal {
            Journal::open(&self.store, SERIAL).unwrap()
        }

        fn apply(&self, selection: &[&str]) -> ApplyOutcome {
            apply_debloat(
                &self.adb(),
                &self.ctx(),
                &mut self.journal(),
                SESSION,
                &sel(selection),
                &mut |_| {},
            )
            .unwrap()
        }

        fn start(&self, pkg: &str) -> Result<(), DebloatError> {
            start_phone_uninstall(&self.adb(), &self.ctx(), &mut self.journal(), SESSION, pkg)
        }

        fn finish(&self, pkg: &str, gave_up: bool) -> Result<ItemResult, DebloatError> {
            finish_phone_uninstall(&self.adb(), &self.ctx(), &mut self.journal(), pkg, gave_up)
        }
    }

    fn disabled() -> PackageState {
        PackageState {
            installed: true,
            disabled: true,
        }
    }

    #[test]
    fn apply_leaves_preload_waiting() {
        let env = VivoEnv::new();
        let out = env.apply(&[EPM, TAOBAO]);
        assert_eq!(out.stopped, None);
        assert_eq!(result(&out, EPM), &ItemResult::Uninstalled);
        assert_eq!(result(&out, TAOBAO), &ItemResult::WaitingOnPhone);
        // Ninguna orden al móvil y nada en el historial para Taobao.
        assert!(env.sim.writes_with_pkg(TAOBAO).is_empty());
        assert!(env.journal().changes().iter().all(|c| c.package != TAOBAO));
        // Solo el lote de epm lleva post-check.
        assert_eq!(out.batches.len(), 1);
    }

    #[test]
    fn apply_with_only_preload_apps_writes_nothing() {
        let env = VivoEnv::new();
        let out = env.apply(&[TAOBAO, VHOME]);
        assert!(out
            .results
            .iter()
            .all(|(_, r)| *r == ItemResult::WaitingOnPhone));
        assert!(out.batches.is_empty() && out.stopped.is_none());
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());
    }

    #[test]
    fn apply_skips_preload_apps_that_are_gone() {
        let env = VivoEnv::new();
        env.sim.set_state(
            TAOBAO,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        let out = env.apply(&[TAOBAO]);
        assert_eq!(result(&out, TAOBAO), &ItemResult::AlreadyDone);
    }

    #[test]
    fn plan_offers_preload_apps_with_the_new_action() {
        let env = VivoEnv::new();
        let plan = plan_debloat(&env.ctx(), Level::Novato);
        let it = item(&plan, TAOBAO);
        assert_eq!(it.action, Action::UninstallOnPhone);
        assert_eq!(it.status, ItemStatus::Proposed { selected: true });
        assert!(it.command.contains("android.intent.action.DELETE"));
        assert!(it.undo.contains("install-existing"));
    }

    #[test]
    fn preload_app_disabled_in_the_original_is_still_offered() {
        let mut env = VivoEnv::new();
        // La copia original ya la tiene desactivada, y en el móvil sigue instalada y desactivada.
        env.snap.packages.disabled.insert(TAOBAO.into());
        env.sim.set_state(TAOBAO, disabled());
        let plan = plan_debloat(&env.ctx(), Level::Novato);
        // Se sigue ofreciendo, pero sin marcar: ya no está activa.
        assert_eq!(
            item(&plan, TAOBAO).status,
            ItemStatus::Proposed { selected: false }
        );
        let out = env.apply(&[TAOBAO]);
        assert_eq!(result(&out, TAOBAO), &ItemResult::WaitingOnPhone);
        // Lo que ya no está instalado sí cuenta como quitado.
        env.sim.set_state(
            TAOBAO,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        env.snap.packages.all.remove(TAOBAO);
        env.snap.packages.uninstalled_user0.insert(TAOBAO.into());
        let plan = plan_debloat(&env.ctx(), Level::Novato);
        assert_eq!(item(&plan, TAOBAO).status, ItemStatus::AlreadyDone);
    }

    #[test]
    fn prompt_failure_disables_the_app_again() {
        let env = VivoEnv::new();
        env.sim.set_state(TAOBAO, disabled());
        env.sim.fail_uninstall_prompt(TAOBAO);
        let Err(DebloatError::Failed(detail)) = env.start(TAOBAO) else {
            panic!("se esperaba un fallo");
        };
        assert!(detail.contains("No se pudo abrir la ventana"), "{detail}");
        assert!(!detail.contains("activada"), "{detail}");
        // Activada para probar y vuelta a desactivar, comprobado leyendo el móvil.
        assert_eq!(
            env.sim.writes(),
            [
                format!("pm enable --user 0 {TAOBAO}"),
                format!("am start -a android.intent.action.DELETE -d package:{TAOBAO}"),
                format!("pm disable-user --user 0 {TAOBAO}"),
            ]
        );
        assert_eq!(env.sim.state_of(TAOBAO), Some(disabled()));
        assert!(matches!(
            env.journal().changes()[0].status,
            ChangeStatus::Failed { .. }
        ));
    }

    #[test]
    fn a_prompt_error_on_stderr_with_exit_code_0_is_a_failure() {
        let env = VivoEnv::new();
        let prompt = format!("am start -a android.intent.action.DELETE -d package:{TAOBAO}");
        let mut out = CommandOutput::ok("Starting: Intent { act=android.intent.action.DELETE }\n");
        out.stderr = "Error: Activity not started, unable to resolve Intent\n".into();
        env.sim.answer_write(&prompt, out);
        let Err(DebloatError::Failed(detail)) = env.start(TAOBAO) else {
            panic!("se esperaba un fallo");
        };
        assert!(detail.contains("No se pudo abrir la ventana"), "{detail}");
        assert!(matches!(
            env.journal().changes()[0].status,
            ChangeStatus::Failed { .. }
        ));
    }

    #[test]
    fn prompt_failure_says_so_when_the_app_stays_enabled() {
        let env = VivoEnv::new();
        env.sim.set_state(TAOBAO, disabled());
        env.sim.fail_uninstall_prompt(TAOBAO);
        // El móvil se niega a desactivarla otra vez.
        env.sim
            .refuse(TAOBAO, VERB_DISABLE, "Failure [not allowed]\n");
        let Err(DebloatError::Failed(detail)) = env.start(TAOBAO) else {
            panic!("se esperaba un fallo");
        };
        assert!(detail.contains("No se pudo abrir la ventana"), "{detail}");
        assert!(detail.contains("se ha quedado activada"), "{detail}");
        assert_eq!(
            env.sim.state_of(TAOBAO),
            Some(PackageState {
                installed: true,
                disabled: false
            })
        );
        let entry = &env.journal().changes()[0];
        let ChangeStatus::Failed { detail: logged } = &entry.status else {
            panic!("{:?}", entry.status);
        };
        assert!(logged.contains("se ha quedado activada"), "{logged}");
    }

    #[test]
    fn old_crashes_before_the_round_do_not_raise_an_alert() {
        let env = VivoEnv::new();
        // Un crash de systemui anterior a la ronda, que ni está en la copia de esta ejecución.
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&crate::test_support::fx_in("crash", "systemui_java.txt")),
        );
        assert!(!env.snap.crash_log.contains("systemui"));
        env.sim.accept_uninstall_prompt(TAOBAO);
        // La primera lectura de un FakeRunner es la de fábrica (limpia): se gasta antes.
        crash_baseline_now(&env.adb()).unwrap();
        let baseline = crash_baseline_now(&env.adb()).unwrap();
        assert!(baseline.contains("FATAL EXCEPTION"));
        env.start(TAOBAO).unwrap();
        env.finish(TAOBAO, false).unwrap();
        let (pc, stop) = postcheck_phone_uninstalls(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            &baseline,
        );
        assert!(pc.ok(), "{pc:?}");
        assert_eq!(stop, None);
        // Con la base de la copia (de antes del crash) sí saltaría: por eso hay base propia.
        let (pc, _) = postcheck_phone_uninstalls(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            &env.snap.crash_log,
        );
        assert!(!pc.ok());
    }

    #[test]
    fn phone_uninstall_accepted() {
        let env = VivoEnv::new();
        // Como en el Vivo real: la app está desactivada y hay que activarla antes.
        env.sim.set_state(TAOBAO, disabled());
        env.sim.accept_uninstall_prompt(TAOBAO);

        env.start(TAOBAO).unwrap();
        assert_eq!(
            env.sim.writes(),
            [
                format!("pm enable --user 0 {TAOBAO}"),
                format!("am start -a android.intent.action.DELETE -d package:{TAOBAO}"),
            ]
        );
        // Antes de la respuesta del usuario, el historial ya lo tiene como pendiente.
        let pending = env.journal().changes();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, Action::UninstallOnPhone);
        assert_eq!(pending[0].status, ChangeStatus::Pending);

        assert_eq!(
            poll_phone_uninstall(&env.adb(), TAOBAO).unwrap(),
            PromptState::Gone
        );
        assert_eq!(
            env.finish(TAOBAO, false),
            Ok(ItemResult::UninstalledOnPhone)
        );
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 1);
        assert_eq!(
            changes[0].status,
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
    fn phone_uninstall_skipped_disables_again() {
        let env = VivoEnv::new();
        // Activa antes de empezar: si el usuario no acepta, se desactiva.
        env.start(TAOBAO).unwrap();
        assert_eq!(
            env.sim.writes(),
            [format!(
                "am start -a android.intent.action.DELETE -d package:{TAOBAO}"
            )]
        );
        assert_eq!(
            poll_phone_uninstall(&env.adb(), TAOBAO).unwrap(),
            PromptState::StillInstalled
        );
        assert_eq!(env.finish(TAOBAO, true), Ok(ItemResult::SkippedOnPhone));
        assert_eq!(
            env.sim.writes().last().unwrap(),
            &format!("pm disable-user --user 0 {TAOBAO}")
        );
        assert_eq!(env.sim.state_of(TAOBAO), Some(disabled()));
        assert_eq!(
            env.journal().changes()[0].status,
            ChangeStatus::Done {
                after: disabled(),
                fallback: true
            }
        );
    }

    #[test]
    fn finish_without_giving_up_keeps_waiting_while_installed() {
        let env = VivoEnv::new();
        env.start(TAOBAO).unwrap();
        assert!(matches!(
            env.finish(TAOBAO, false),
            Err(DebloatError::Failed(_))
        ));
        // Sigue pendiente y no se ha tocado nada más.
        assert_eq!(env.journal().changes()[0].status, ChangeStatus::Pending);
        assert_eq!(env.sim.writes().len(), 1);
    }

    #[test]
    fn finish_without_a_pending_entry_is_an_error() {
        let env = VivoEnv::new();
        assert!(matches!(
            env.finish(TAOBAO, true),
            Err(DebloatError::Failed(_))
        ));
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn phone_uninstall_goes_through_the_verifier() {
        let env = VivoEnv::new();
        // Intocable: nunca.
        assert_eq!(
            env.start("com.vivo.pem"),
            Err(DebloatError::Rejected(Rejection::Untouchable))
        );
        // Una app que se quita por ADB no pasa por la ventana del móvil.
        assert_eq!(
            env.start(EPM),
            Err(DebloatError::Rejected(Rejection::WrongAction))
        );
        // Un paquete con comillas ni llega.
        assert!(env.start("x;reboot").is_err());
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());
    }

    #[test]
    fn phone_uninstall_of_a_missing_app_writes_nothing() {
        let env = VivoEnv::new();
        env.sim.set_state(
            TAOBAO,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        assert_eq!(
            env.start(TAOBAO),
            Err(DebloatError::Failed(
                "Esta app ya no está instalada en el móvil.".to_string()
            ))
        );
        assert!(env.sim.writes().is_empty());
        assert!(env.journal().changes().is_empty());
    }

    #[test]
    fn phone_uninstall_wrong_phone_writes_nothing() {
        let env = VivoEnv::build("1234\n", &devices_ready("OTRO123"));
        assert_eq!(env.start(TAOBAO), Err(DebloatError::WrongDevice));
        assert!(env.sim.writes().is_empty());
    }

    #[test]
    fn phone_uninstall_device_lost_leaves_pending() {
        let env = VivoEnv::new();
        env.sim.lose_on(&format!(
            "am start -a android.intent.action.DELETE -d package:{TAOBAO}"
        ));
        assert_eq!(env.start(TAOBAO), Err(DebloatError::DeviceLost));
        assert_eq!(env.journal().changes()[0].status, ChangeStatus::Pending);
    }

    #[test]
    fn a_pending_phone_uninstall_left_by_a_lost_phone_is_closed_from_the_real_state() {
        let env = VivoEnv::new();
        // Dos `Pending` de una tanda cortada (el segundo escrito a mano: `start` ya cierra los
        // viejos).
        env.sim.set_state(TAOBAO, disabled());
        env.start(TAOBAO).unwrap();
        let mut journal = env.journal();
        let mut vhome = journal.changes()[0].clone();
        vhome.id = journal.next_id();
        vhome.package = VHOME.into();
        journal.record_change(&vhome).unwrap();
        // Mientras, el usuario aceptó la de Taobao; la de Vivo Smart Remote sigue instalada.
        env.sim.set_state(
            TAOBAO,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        let closed = reconcile_phone_uninstalls(&env.adb(), &env.ctx(), &mut journal).unwrap();
        assert_eq!(
            closed,
            [
                (TAOBAO.to_string(), ItemResult::UninstalledOnPhone),
                (VHOME.to_string(), ItemResult::SkippedOnPhone),
            ]
        );
        // La que sigue se ha vuelto a desactivar por el camino de siempre.
        assert_eq!(env.sim.state_of(VHOME), Some(disabled()));
        let changes = env.journal().changes();
        assert!(changes.iter().all(|c| c.status != ChangeStatus::Pending));
        assert!(debloat_gate(&env.journal()).open);
        // Sin nada pendiente no hace nada.
        let before = env.sim.writes().len();
        let again = reconcile_phone_uninstalls(&env.adb(), &env.ctx(), &mut env.journal()).unwrap();
        assert!(again.is_empty());
        assert_eq!(env.sim.writes().len(), before);
    }

    #[test]
    fn finishing_closes_every_pending_entry_of_the_app() {
        let env = VivoEnv::new();
        env.sim.lose_on(&format!(
            "am start -a android.intent.action.DELETE -d package:{TAOBAO}"
        ));
        assert_eq!(env.start(TAOBAO), Err(DebloatError::DeviceLost));
        env.sim.set_state(
            TAOBAO,
            PackageState {
                installed: false,
                disabled: false,
            },
        );
        // Un `Pending` viejo y uno de ahora (escritos a mano: el simulador sigue «perdido»).
        let mut journal = env.journal();
        let mut second = journal.changes()[0].clone();
        second.id = journal.next_id();
        journal.record_change(&second).unwrap();
        assert_eq!(
            env.finish(TAOBAO, false),
            Ok(ItemResult::UninstalledOnPhone)
        );
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|c| c.status != ChangeStatus::Pending));
    }

    #[test]
    fn starting_a_round_first_closes_what_an_earlier_one_left_pending() {
        let env = VivoEnv::new();
        env.start(VHOME).unwrap();
        // Se perdió el móvil y luego se empieza otra tanda con otra app.
        env.start(TAOBAO).unwrap();
        let changes = env.journal().changes();
        let vhome: Vec<_> = changes.iter().filter(|c| c.package == VHOME).collect();
        assert_eq!(vhome.len(), 1);
        assert!(matches!(vhome[0].status, ChangeStatus::Done { .. }));
        assert_eq!(env.sim.state_of(VHOME), Some(disabled()));
    }

    #[test]
    fn phone_uninstalls_of_one_round_share_a_batch() {
        let env = VivoEnv::new();
        env.sim.accept_uninstall_prompt(TAOBAO);
        env.start(TAOBAO).unwrap();
        env.finish(TAOBAO, false).unwrap();
        env.start(VHOME).unwrap();
        env.finish(VHOME, true).unwrap();
        let changes = env.journal().changes();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].batch, changes[1].batch);
        assert_ne!(changes[0].id, changes[1].id);
        // Otra limpieza después abre un lote nuevo.
        let out = env.apply(&[EPM]);
        assert!(out.batches[0] > changes[0].batch);
    }

    #[test]
    fn phone_uninstall_postcheck_after_the_last_app() {
        let env = VivoEnv::new();
        env.sim.accept_uninstall_prompt(TAOBAO);
        env.start(TAOBAO).unwrap();
        env.finish(TAOBAO, false).unwrap();
        let (pc, stop) = postcheck_phone_uninstalls(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            &env.snap.crash_log,
        );
        assert!(pc.ok(), "{pc:?}");
        assert_eq!(stop, None);
        assert!(env.journal().alerts().is_empty());
    }

    #[test]
    fn phone_uninstall_red_alert_is_recorded_and_stops() {
        // La interfaz del sistema no responde después de desinstalar.
        let env = VivoEnv::with_pidof("");
        env.sim.accept_uninstall_prompt(TAOBAO);
        env.start(TAOBAO).unwrap();
        env.finish(TAOBAO, false).unwrap();
        let batch = env.journal().changes()[0].batch;
        let (pc, stop) = postcheck_phone_uninstalls(
            &env.adb(),
            &env.profile,
            &env.snap,
            &mut env.journal(),
            &env.snap.crash_log,
        );
        assert!(!pc.ok());
        assert!(matches!(stop, Some(StopReason::RedAlert(_))));
        assert_eq!(env.journal().alert_batch(), Some(batch));
    }

    #[test]
    fn new_item_results_serialize() {
        for (r, kind) in [
            (ItemResult::WaitingOnPhone, "waiting_on_phone"),
            (ItemResult::UninstalledOnPhone, "uninstalled_on_phone"),
            (ItemResult::SkippedOnPhone, "skipped_on_phone"),
        ] {
            assert_eq!(
                serde_json::to_value(&r).unwrap(),
                serde_json::json!({ "kind": kind })
            );
        }
        assert_eq!(
            serde_json::to_value(PromptState::StillInstalled).unwrap(),
            serde_json::json!("still_installed")
        );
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

    // --- puerta del paso 6 ---

    fn record(env: &Env, id: u64, pkg: &str, status: ChangeStatus) {
        env.journal()
            .record_change(&ChangeEntry {
                id,
                batch: id,
                ts: "2026-12-13T12:00:00Z".into(),
                session: SESSION.into(),
                package: pkg.into(),
                name: None,
                action: Action::Uninstall,
                original: PackageState {
                    installed: true,
                    disabled: false,
                },
                status,
            })
            .unwrap();
    }

    #[test]
    fn the_cleanup_gate_opens_with_nothing_left_half_done() {
        let env = Env::a57();
        // Sin cambios (nada que quitar en este nivel): se puede seguir.
        assert!(debloat_gate(&env.journal()).open);
        // Una limpieza que salió bien tampoco frena.
        env.apply(&TEN[..2]);
        assert!(debloat_gate(&env.journal()).open);

        // Un cambio sin confirmar y otro fallido, sin restaurar: cerrada, con sus motivos.
        record(&env, 50, "a.pendiente", ChangeStatus::Pending);
        record(
            &env,
            51,
            "b.fallido",
            ChangeStatus::Failed {
                detail: "sin respuesta".into(),
            },
        );
        let g = debloat_gate(&env.journal());
        assert!(!g.open);
        assert_eq!(g.reasons.len(), 2, "{:?}", g.reasons);
        assert!(g.reasons[0].contains("a.pendiente"), "{:?}", g.reasons);
        assert!(g.reasons[1].contains("b.fallido"), "{:?}", g.reasons);
        assert!(g
            .reasons
            .iter()
            .all(|r| r.contains("Restaurar e historial")));

        // Restaurados, ya no cuentan.
        for of in [50, 51] {
            env.journal()
                .record_restore(&crate::journal::RestoreEntry {
                    of,
                    ts: "2026-12-13T13:00:00Z".into(),
                    ok: true,
                    detail: String::new(),
                })
                .unwrap();
        }
        assert!(debloat_gate(&env.journal()).open);
    }

    #[test]
    fn a_layer3_permission_the_phone_refused_does_not_close_the_gate() {
        let env = Env::a57();
        let entry = |id: u64, status: TweakStatus| crate::journal::TweakEntry {
            id,
            batch: 1,
            ts: "2026-12-18T19:39:11Z".into(),
            session: "s".into(),
            step: StepId::Debloat,
            tweak: Tweak::AppOp {
                package: "com.vivo.magazine".into(),
                op: AppOp::RunInBackground,
                mode: AppOpMode::Ignore,
            },
            original: crate::tweaks::TweakState::AppOp {
                mode: "default".into(),
            },
            status,
        };
        // Como en el X500: `appops set … ignore` sale bien pero el valor no cambia.
        env.journal()
            .record_tweak(&entry(
                60,
                TweakStatus::Failed {
                    detail: "el móvil no ha cambiado el valor".into(),
                },
            ))
            .unwrap();
        assert!(debloat_gate(&env.journal()).open);
        // Uno sin confirmar (se perdió el móvil a mitad) sí la cierra.
        env.journal()
            .record_tweak(&entry(61, TweakStatus::Pending))
            .unwrap();
        let g = debloat_gate(&env.journal());
        assert!(!g.open);
        assert!(
            g.reasons[0].contains("com.vivo.magazine"),
            "{:?}",
            g.reasons
        );
    }

    #[test]
    fn an_unresolved_red_alert_closes_the_cleanup_gate() {
        let env = Env::a57();
        env.sim.base.on(
            &key("logcat -d -b crash"),
            CommandOutput::ok(&fx_in("crash", "systemui_java.txt")),
        );
        env.apply(&TEN);
        let g = debloat_gate(&env.journal());
        assert!(!g.open);
        assert!(
            g.reasons.iter().any(|r| r.contains("alerta roja")),
            "{:?}",
            g.reasons
        );
    }
}
