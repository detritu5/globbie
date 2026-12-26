//! Ayudas de prueba compartidas: fixtures reales y capturas ya hechas.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use time::macros::datetime;

use crate::adb::guard::is_read_only_shell;
use crate::adb::{Adb, PackageState};
use crate::profiles::{load_profiles, Namespace, Profile};
use crate::runner::{CommandOutput, CommandRunner, FakeRunner};
use crate::snapshot::{capture_snapshot, PackageLists, Snapshot};

pub(crate) const SERIAL: &str = "R5CT123";

pub(crate) fn fx(name: &str) -> String {
    fx_in("x500", name)
}

pub(crate) fn fx_in(dir: &str, name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir)
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub(crate) fn profiles() -> Vec<Profile> {
    load_profiles(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../profiles"
    )))
    .unwrap()
}

pub(crate) fn bundled_profile(id: &str) -> Profile {
    profiles().into_iter().find(|p| p.id == id).unwrap()
}

pub(crate) fn vivo_profile() -> Profile {
    bundled_profile("vivo-originos7")
}

pub(crate) fn key(args: &str) -> String {
    format!("adb -s {SERIAL} shell {args}")
}

/// Registra las salidas de `tests/fixtures/<dir>` con el perfil `profile_id`.
pub(crate) fn fixture_runner(
    dir: &str,
    profile_id: &str,
    getprop: &str,
    with_profile: bool,
    overrides: &[(&str, CommandOutput)],
) -> FakeRunner {
    let fx = |name: &str| fx_in(dir, name);
    let r = FakeRunner::new();
    for (args, out) in overrides {
        r.on(&key(args), out.clone());
    }
    let skip: Vec<String> = overrides.iter().map(|(a, _)| key(a)).collect();
    let on_ok = |k: &str, out: &str| {
        if !skip.iter().any(|s| s == k) {
            r.on_ok(k, out);
        }
    };
    on_ok(&key("getprop"), getprop);
    on_ok(&key("pm list packages"), &fx("pm_list_all.txt"));
    on_ok(&key("pm list packages -s"), &fx("pm_list_s.txt"));
    on_ok(&key("pm list packages -d"), &fx("pm_list_d.txt"));
    on_ok(&key("pm list packages -3"), &fx("pm_list_3.txt"));
    on_ok(&key("pm list packages -u"), &fx("pm_list_u.txt"));
    on_ok(&key("pm list packages -f"), &fx("pm_list_f.txt"));
    on_ok(&key("ime list -s"), &fx("ime_list.txt"));
    for ns in ["global", "secure", "system"] {
        on_ok(
            &key(&format!("settings list {ns}")),
            &fx(&format!("settings_list_{ns}.txt")),
        );
    }
    let p = &bundled_profile(profile_id);
    let keys = if with_profile {
        p.setting_keys()
    } else {
        vec![(Namespace::Secure, "default_input_method".to_string())]
    };
    for (ns, k) in keys {
        let ns = match ns {
            Namespace::Global => "global",
            Namespace::Secure => "secure",
            Namespace::System => "system",
        };
        let out = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(dir)
                .join(format!("settings_{ns}_{k}.txt")),
        )
        .unwrap_or_else(|_| "null\n".into());
        on_ok(&key(&format!("settings get {ns} {k}")), &out);
    }
    if with_profile {
        let all = crate::adb::parse_package_list(&fx("pm_list_all.txt"));
        for pkg in p.listed_packages().intersection(&all) {
            let out = std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures")
                    .join(dir)
                    .join(format!("pm_path_{pkg}.txt")),
            )
            .unwrap_or_else(|_| format!("package:/system/app/{pkg}/base.apk\n"));
            on_ok(&key(&format!("pm path {pkg}")), &out);
            if is_read_only_shell(&["dumpsys", "package", pkg]) {
                let out = std::fs::read_to_string(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("tests/fixtures")
                        .join(dir)
                        .join(format!("dumpsys_package_{pkg}.txt")),
                )
                .unwrap_or_else(|_| format!("Packages:\n  Package [{pkg}] (0):\n"));
                on_ok(&key(&format!("dumpsys package {pkg}")), &out);
            }
        }
    }
    on_ok(&key("dumpsys deviceidle whitelist"), &fx("deviceidle.txt"));
    on_ok(&key("logcat -d -b crash"), &fx("logcat_crash.txt"));
    r
}

/// Copia de seguridad del A57 real, capturada con el perfil Samsung incluido.
pub(crate) fn a57_snapshot() -> Snapshot {
    let r = fixture_runner(
        "a57",
        "samsung-oneui",
        &fx_in("a57", "getprop.txt"),
        true,
        &[],
    );
    let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
    capture_snapshot(
        &adb,
        SERIAL,
        &profiles(),
        datetime!(2026-12-13 10:00:00 UTC),
    )
    .unwrap()
}

/// Copia de seguridad del Vivo X500 Pro Max real (V2602A), con el perfil de Vivo.
pub(crate) fn x500_snapshot() -> Snapshot {
    let r = fixture_runner("x500", "vivo-originos7", &fx("getprop.txt"), true, &[]);
    let adb = Adb::new(&r, PathBuf::from("adb")).with_serial(SERIAL.to_string());
    capture_snapshot(
        &adb,
        SERIAL,
        &profiles(),
        datetime!(2026-12-14 16:00:00 UTC),
    )
    .unwrap()
}

/// `adb devices -l` con un solo móvil listo con ese serial.
pub(crate) fn devices_ready(serial: &str) -> String {
    format!(
        "List of devices attached\n{serial}            device usb:1-1 product:a57xx model:SM_A576B device:a57x transport_id:1\n"
    )
}

/// Ganchos de `PhoneSim` que se llaman con la orden de shell antes de cada escritura.
type WriteHook = Box<dyn Fn(&str) + Send + Sync>;

/// Móvil simulado para probar escrituras: responde a las cuatro órdenes de escritura y a
/// `pm list packages [-d|-u] [<pkg>]` según un estado que cambia con cada escritura. El resto de
/// órdenes (`getprop`, `logcat`, `pidof`, `devices`…) se delegan en `base`.
pub(crate) struct PhoneSim {
    pub(crate) base: FakeRunner,
    prefix: String,
    serial: String,
    state: Mutex<BTreeMap<String, PackageState>>,
    /// (paquete, verbo) → salida con la que el móvil se niega sin cambiar nada.
    refuse: Mutex<BTreeMap<(String, String), String>>,
    /// Órdenes de shell que responden «device offline».
    lost: Mutex<BTreeSet<String>>,
    /// Tras este número de escrituras, toda orden de shell responde «device offline».
    lose_after: Mutex<Option<usize>>,
    writes_done: Mutex<usize>,
    hooks: Mutex<Vec<WriteHook>>,
    calls: Mutex<Vec<String>>,
    /// Ajustes cambiados: (espacio, clave) → valor (`None` = borrado).
    settings: Mutex<BTreeMap<(String, String), Option<String>>>,
    /// Paquetes añadidos y quitados de la lista de Doze respecto a la de partida.
    idle_added: Mutex<BTreeSet<String>>,
    idle_removed: Mutex<BTreeSet<String>>,
    /// (paquete, operación) → modo. Sin entrada, `No operations.`
    appops: Mutex<BTreeMap<(String, String), String>>,
    /// Teclados activados; se carga de `ime list -s` la primera vez que hace falta.
    ime: Mutex<Option<Vec<String>>>,
    /// Escrituras que el móvil acepta (salida vacía, código 0) sin cambiar nada.
    swallow: Mutex<BTreeSet<String>>,
    /// Respuestas de `adb install` en orden; sin ninguna, sale bien sin cambiar nada.
    installs: Mutex<VecDeque<SimInstall>>,
    /// Paquetes que han llegado con un `adb install` (salen en `pm list packages -3`).
    third_party_added: Mutex<BTreeSet<String>>,
    /// Apps cuya ventana de desinstalar «acepta» el usuario (el paquete desaparece).
    accepted_prompts: Mutex<BTreeSet<String>>,
    /// Apps cuya ventana de desinstalar no llega a abrirse (`am start` falla).
    failing_prompts: Mutex<BTreeSet<String>>,
    /// Escrituras con respuesta fija (no cambian nada en el móvil).
    answers: Mutex<BTreeMap<String, CommandOutput>>,
    /// Cortafuegos de Android (cadena 3) encendido y apps sin internet en él.
    chain3: Mutex<bool>,
    net_blocked: Mutex<BTreeSet<String>>,
    /// Como Android 17: `cmd appops get` sin modo guardado añade `Default mode: allow`, y
    /// `set … allow` no guarda nada (es el de por defecto).
    appops_android17: Mutex<bool>,
    /// Apps que comparten identidad con otras (`sharedUser=` en `dumpsys package`).
    shared: Mutex<BTreeSet<String>>,
    /// Modos por identidad (`cmd appops set --uid`), aparte de los del paquete.
    uid_ops: Mutex<BTreeMap<(String, String), String>>,
    /// Paquete → (UID, permisos que pide, permiso de avisos concedido) para `dumpsys package`.
    infos: Mutex<BTreeMap<String, SimInfo>>,
    /// UID en las listas del ahorro de datos: `true` = puede usar datos, `false` = no puede.
    data_policy: Mutex<BTreeMap<u32, bool>>,
}

/// UID, permisos que pide y permiso de avisos concedido.
type SimInfo = (u32, Vec<String>, bool);

/// Una respuesta de `adb install`: lo que dice y los paquetes que deja instalados si sale bien.
pub(crate) struct SimInstall {
    pub(crate) out: CommandOutput,
    pub(crate) adds: Vec<String>,
}

pub(crate) const VERB_UNINSTALL: &str = "uninstall";
pub(crate) const VERB_DISABLE: &str = "disable-user";
pub(crate) const VERB_ENABLE: &str = "enable";
pub(crate) const VERB_INSTALL_EXISTING: &str = "install-existing";

impl PhoneSim {
    /// Estado inicial: el de las listas de una copia (`all`, `disabled`, `uninstalled_user0`).
    pub(crate) fn new(base: FakeRunner, serial: &str, lists: &PackageLists) -> PhoneSim {
        let mut state = BTreeMap::new();
        for p in &lists.uninstalled_user0 {
            state.insert(
                p.clone(),
                PackageState {
                    installed: false,
                    disabled: false,
                },
            );
        }
        for p in &lists.all {
            state.insert(
                p.clone(),
                PackageState {
                    installed: true,
                    disabled: lists.disabled.contains(p),
                },
            );
        }
        PhoneSim {
            base,
            prefix: format!("adb -s {serial} shell "),
            serial: serial.to_string(),
            state: Mutex::new(state),
            refuse: Mutex::new(BTreeMap::new()),
            lost: Mutex::new(BTreeSet::new()),
            lose_after: Mutex::new(None),
            writes_done: Mutex::new(0),
            hooks: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            settings: Mutex::new(BTreeMap::new()),
            idle_added: Mutex::new(BTreeSet::new()),
            idle_removed: Mutex::new(BTreeSet::new()),
            appops: Mutex::new(BTreeMap::new()),
            ime: Mutex::new(None),
            swallow: Mutex::new(BTreeSet::new()),
            installs: Mutex::new(VecDeque::new()),
            third_party_added: Mutex::new(BTreeSet::new()),
            accepted_prompts: Mutex::new(BTreeSet::new()),
            failing_prompts: Mutex::new(BTreeSet::new()),
            answers: Mutex::new(BTreeMap::new()),
            chain3: Mutex::new(false),
            net_blocked: Mutex::new(BTreeSet::new()),
            appops_android17: Mutex::new(false),
            shared: Mutex::new(BTreeSet::new()),
            uid_ops: Mutex::new(BTreeMap::new()),
            infos: Mutex::new(BTreeMap::new()),
            data_policy: Mutex::new(BTreeMap::new()),
        }
    }

    /// Lo que dirá `dumpsys package`: UID, permisos pedidos (sin prefijo) y avisos concedidos.
    pub(crate) fn set_info(&self, pkg: &str, uid: u32, asks: &[&str], notifications: bool) {
        self.infos.lock().unwrap().insert(
            pkg.to_string(),
            (
                uid,
                asks.iter().map(|p| p.to_string()).collect(),
                notifications,
            ),
        );
    }

    /// `pkg` comparte identidad con otras apps.
    pub(crate) fn share_identity(&self, pkg: &str) {
        self.shared.lock().unwrap().insert(pkg.to_string());
    }

    /// Pone a mano una app en una lista del ahorro de datos.
    pub(crate) fn set_data_policy(&self, uid: u32, allowed: Option<bool>) {
        let mut p = self.data_policy.lock().unwrap();
        match allowed {
            Some(a) => p.insert(uid, a),
            None => p.remove(&uid),
        };
    }

    /// AppOps como en Android 17 (ver `appops_android17`).
    pub(crate) fn appops_like_android17(&self) {
        *self.appops_android17.lock().unwrap() = true;
    }

    /// Cortafuegos de la cadena 3 encendido y apps sin internet en él.
    pub(crate) fn firewall(&self) -> (bool, BTreeSet<String>) {
        (
            *self.chain3.lock().unwrap(),
            self.net_blocked.lock().unwrap().clone(),
        )
    }

    /// Pone a mano el cortafuegos (como si lo hubiera hecho ShizuWall).
    pub(crate) fn set_firewall(&self, on: bool, blocked: &[&str]) {
        *self.chain3.lock().unwrap() = on;
        *self.net_blocked.lock().unwrap() = blocked.iter().map(|p| p.to_string()).collect();
    }

    /// La ventana de desinstalar de `pkg` no se abre: `am start` sale con error.
    pub(crate) fn fail_uninstall_prompt(&self, pkg: &str) {
        self.failing_prompts.lock().unwrap().insert(pkg.to_string());
    }

    /// El usuario pulsará «Aceptar» en la ventana de desinstalar de `pkg`.
    pub(crate) fn accept_uninstall_prompt(&self, pkg: &str) {
        self.accepted_prompts
            .lock()
            .unwrap()
            .insert(pkg.to_string());
    }

    /// La próxima `adb install` responde `out`; si sale con código 0 deja `adds` instalados.
    pub(crate) fn queue_install(&self, out: CommandOutput, adds: &[&str]) {
        self.installs.lock().unwrap().push_back(SimInstall {
            out,
            adds: adds.iter().map(|a| a.to_string()).collect(),
        });
    }

    /// `adb install` o `install-multiple` desde el PC.
    fn host_install(&self) -> CommandOutput {
        let next = self.installs.lock().unwrap().pop_front();
        let Some(SimInstall { out, adds }) = next else {
            return CommandOutput::ok("Success\n");
        };
        if out.exit_code == Some(0) && !out.timed_out {
            let mut state = self.state.lock().unwrap();
            for p in adds {
                state.insert(
                    p.clone(),
                    PackageState {
                        installed: true,
                        disabled: false,
                    },
                );
                self.third_party_added.lock().unwrap().insert(p);
            }
        }
        out
    }

    /// La orden de escritura `shell_args` sale bien pero no cambia nada.
    pub(crate) fn swallow_write(&self, shell_args: &str) {
        self.swallow.lock().unwrap().insert(shell_args.to_string());
    }

    /// La escritura `shell_args` responde siempre `out` y no cambia nada.
    pub(crate) fn answer_write(&self, shell_args: &str, out: CommandOutput) {
        self.answers
            .lock()
            .unwrap()
            .insert(shell_args.to_string(), out);
    }

    /// Pone a mano el valor de un ajuste (`None` = sin valor).
    pub(crate) fn set_setting(&self, ns: &str, key: &str, value: Option<&str>) {
        self.settings
            .lock()
            .unwrap()
            .insert((ns.to_string(), key.to_string()), value.map(str::to_string));
    }

    /// Pone a mano el modo de una operación de AppOps (`default` la deja sin entrada).
    pub(crate) fn set_appop(&self, pkg: &str, op: &str, mode: &str) {
        let k = (pkg.to_string(), op.to_string());
        if mode == "default" {
            self.appops.lock().unwrap().remove(&k);
        } else {
            self.appops.lock().unwrap().insert(k, mode.to_string());
        }
    }

    /// Pone a mano el modo por identidad, como el interruptor de Ajustes.
    pub(crate) fn set_uid_mode(&self, pkg: &str, op: &str, mode: &str) {
        let k = (pkg.to_string(), op.to_string());
        let mut ops = self.uid_ops.lock().unwrap();
        if mode == "default" {
            ops.remove(&k);
        } else {
            ops.insert(k, mode.to_string());
        }
    }

    /// Salida de una lectura delegada en `base` con otras palabras de shell.
    fn base_read(
        &self,
        program: &Path,
        args: &[String],
        shell: &[&str],
        timeout: Duration,
    ) -> io::Result<CommandOutput> {
        let mut a: Vec<String> = args[..3].to_vec();
        a.extend(shell.iter().map(|s| s.to_string()));
        self.base.run(program, &a, timeout)
    }

    fn ime_enabled(
        &self,
        program: &Path,
        args: &[String],
        timeout: Duration,
    ) -> io::Result<Vec<String>> {
        let mut ime = self.ime.lock().unwrap();
        if ime.is_none() {
            let out = self.base_read(program, args, &["ime", "list", "-s"], timeout)?;
            *ime = Some(
                out.stdout
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect(),
            );
        }
        Ok(ime.clone().unwrap_or_default())
    }

    /// El móvil contesta `out` a `verb` sobre `pkg` y no cambia nada (One UI se niega).
    pub(crate) fn refuse(&self, pkg: &str, verb: &str, out: &str) {
        self.refuse
            .lock()
            .unwrap()
            .insert((pkg.to_string(), verb.to_string()), out.to_string());
    }

    /// La orden de shell `shell_args` (sin `adb -s … shell`) responde «device offline».
    pub(crate) fn lose_on(&self, shell_args: &str) {
        self.lost.lock().unwrap().insert(shell_args.to_string());
    }

    /// El cable se suelta después de `n` escrituras: lo que venga luego responde «device offline».
    pub(crate) fn lose_after_writes(&self, n: usize) {
        *self.lose_after.lock().unwrap() = Some(n);
    }

    /// `hook` recibe la orden de shell justo antes de cada escritura.
    pub(crate) fn before_write(&self, hook: impl Fn(&str) + Send + Sync + 'static) {
        self.hooks.lock().unwrap().push(Box::new(hook));
    }

    pub(crate) fn set_state(&self, pkg: &str, st: PackageState) {
        self.state.lock().unwrap().insert(pkg.to_string(), st);
    }

    pub(crate) fn state_of(&self, pkg: &str) -> Option<PackageState> {
        self.state.lock().unwrap().get(pkg).copied()
    }

    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    /// Órdenes de escritura recibidas (solo lo que va tras `adb -s … shell`).
    pub(crate) fn writes(&self) -> Vec<String> {
        let host = format!("adb -s {} ", self.serial);
        self.calls()
            .iter()
            .filter_map(|c| {
                if let Some(shell) = c.strip_prefix(&self.prefix) {
                    return (!is_read_only_shell(&shell.split(' ').collect::<Vec<_>>()))
                        .then(|| shell.to_string());
                }
                // Instalaciones desde el PC: `install -r <apk>`.
                let host_cmd = c.strip_prefix(&host)?;
                host_cmd
                    .starts_with("install")
                    .then(|| host_cmd.to_string())
            })
            .collect()
    }

    /// Escrituras que acaban en el paquete `pkg` o lo nombran como `package:<pkg>`.
    pub(crate) fn writes_with_pkg(&self, pkg: &str) -> Vec<String> {
        self.writes()
            .into_iter()
            .filter(|w| w.ends_with(&format!(" {pkg}")) || w.ends_with(&format!(":{pkg}")))
            .collect()
    }

    fn list(&self, only_disabled: bool, filter: Option<&str>) -> String {
        self.state
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, st)| {
                st.installed
                    && (!only_disabled || st.disabled)
                    && filter.is_none_or(|f| p.contains(f))
            })
            .map(|(p, _)| format!("package:{p}\n"))
            .collect()
    }

    fn write(&self, verb: &str, pkg: &str) -> CommandOutput {
        if let Some(out) = self
            .refuse
            .lock()
            .unwrap()
            .get(&(pkg.to_string(), verb.to_string()))
        {
            return CommandOutput::ok(out);
        }
        let mut state = self.state.lock().unwrap();
        let Some(st) = state.get_mut(pkg) else {
            return CommandOutput::fail(1, &format!("Error: package {pkg} not found\n"));
        };
        match verb {
            VERB_UNINSTALL => {
                st.installed = false;
                CommandOutput::ok("Success\n")
            }
            VERB_DISABLE if st.installed => {
                st.disabled = true;
                CommandOutput::ok(&format!("Package {pkg} new state: disabled-user\n"))
            }
            VERB_ENABLE if st.installed => {
                st.disabled = false;
                CommandOutput::ok(&format!("Package {pkg} new state: enabled\n"))
            }
            VERB_INSTALL_EXISTING => {
                // Como en Android: el usuario 0 recupera el paquete con su estado de fábrica
                // (activado), aunque antes de quitarlo estuviera desactivado.
                if !st.installed {
                    st.disabled = false;
                }
                st.installed = true;
                CommandOutput::ok(&format!("Package {pkg} installed for user: 0\n"))
            }
            _ => CommandOutput::fail(1, &format!("Error: package {pkg} not found\n")),
        }
    }
}

impl CommandRunner for PhoneSim {
    fn run(&self, program: &Path, args: &[String], timeout: Duration) -> io::Result<CommandOutput> {
        let full = format!("{} {}", program.display(), args.join(" "));
        self.calls.lock().unwrap().push(full.clone());
        let Some(shell) = full.strip_prefix(&self.prefix) else {
            if let Some(host) = full.strip_prefix(&format!("adb -s {} ", self.serial)) {
                if host.starts_with("install ") || host.starts_with("install-multiple ") {
                    return Ok(self.host_install());
                }
            }
            return self.base.run(program, args, timeout);
        };
        let argv: Vec<&str> = shell.split(' ').collect();
        let is_write = !is_read_only_shell(&argv);
        if is_write {
            for hook in self.hooks.lock().unwrap().iter() {
                hook(shell);
            }
        }
        let unplugged = self
            .lose_after
            .lock()
            .unwrap()
            .is_some_and(|n| *self.writes_done.lock().unwrap() >= n);
        if unplugged || self.lost.lock().unwrap().contains(shell) {
            return Ok(CommandOutput::fail(1, "error: device offline\n"));
        }
        if is_write {
            *self.writes_done.lock().unwrap() += 1;
        }
        if is_write && self.swallow.lock().unwrap().contains(shell) {
            return Ok(CommandOutput::ok(""));
        }
        if is_write {
            if let Some(out) = self.answers.lock().unwrap().get(shell) {
                return Ok(out.clone());
            }
        }
        let out = match argv.as_slice() {
            ["settings", "get", ns, key]
                if self
                    .settings
                    .lock()
                    .unwrap()
                    .contains_key(&(ns.to_string(), key.to_string())) =>
            {
                let v = self.settings.lock().unwrap()[&(ns.to_string(), key.to_string())].clone();
                CommandOutput::ok(&format!("{}\n", v.as_deref().unwrap_or("null")))
            }
            ["settings", "put", ns, key, value] => {
                self.set_setting(ns, key, Some(value));
                CommandOutput::ok("")
            }
            ["settings", "delete", ns, key] => {
                self.set_setting(ns, key, None);
                CommandOutput::ok("Deleted 1 rows\n")
            }
            ["dumpsys", "deviceidle", "whitelist"] => {
                let base = self.base.run(program, args, timeout)?;
                let removed = self.idle_removed.lock().unwrap().clone();
                let mut text: String = base
                    .stdout
                    .lines()
                    .filter(|l| {
                        let mut it = l.trim().split(',');
                        !matches!((it.next(), it.next()),
                            (Some("system" | "user"), Some(p)) if removed.contains(p))
                    })
                    .map(|l| format!("{l}\n"))
                    .collect();
                for p in self.idle_added.lock().unwrap().iter() {
                    text.push_str(&format!("user,{p},10999\n"));
                }
                CommandOutput::ok(&text)
            }
            ["dumpsys", "deviceidle", "whitelist", arg] => {
                if let Some(p) = arg.strip_prefix('+') {
                    self.idle_removed.lock().unwrap().remove(p);
                    self.idle_added.lock().unwrap().insert(p.to_string());
                    CommandOutput::ok(&format!("Added: {p}\n"))
                } else if let Some(p) = arg.strip_prefix('-') {
                    self.idle_added.lock().unwrap().remove(p);
                    self.idle_removed.lock().unwrap().insert(p.to_string());
                    CommandOutput::ok(&format!("Removed: {p}\n"))
                } else {
                    CommandOutput::fail(1, "Error: bad argument\n")
                }
            }
            ["cmd", "appops", "get", pkg, op] => {
                let gone = self
                    .state
                    .lock()
                    .unwrap()
                    .get(*pkg)
                    .is_some_and(|st| !st.installed);
                if gone {
                    return Ok(CommandOutput::fail(
                        255,
                        &format!("Error: Unknown package: {pkg}\n"),
                    ));
                }
                let mode = self
                    .appops
                    .lock()
                    .unwrap()
                    .get(&(pkg.to_string(), op.to_string()))
                    .cloned();
                let a17 = *self.appops_android17.lock().unwrap();
                let uid_mode = self
                    .uid_ops
                    .lock()
                    .unwrap()
                    .get(&(pkg.to_string(), op.to_string()))
                    .cloned();
                if let (Some(m), None) = (&uid_mode, &mode) {
                    // Como en el Vivo real: sin entrada del paquete solo sale esta línea.
                    return Ok(CommandOutput::ok(&format!("Uid mode: {op}: {m}\n")));
                }
                let uid_line = uid_mode.map_or(String::new(), |m| format!("Uid mode: {op}: {m}\n"));
                CommandOutput::ok(&match mode {
                    Some(m) => format!("{uid_line}{op}: {m}; time=+1d2h ago\n"),
                    None if a17 => "No operations.\r\nDefault mode: allow\r\n".to_string(),
                    None => "No operations.\n".to_string(),
                })
            }
            ["cmd", "appops", "set", "--uid", pkg, op, mode] => {
                self.set_uid_mode(pkg, op, mode);
                CommandOutput::ok("")
            }
            ["cmd", "appops", "set", pkg, op, mode] => {
                let a17 = *self.appops_android17.lock().unwrap();
                self.set_appop(
                    pkg,
                    op,
                    if a17 && *mode == "allow" {
                        "default"
                    } else {
                        mode
                    },
                );
                CommandOutput::ok("")
            }
            ["dumpsys", "package", pkg] if self.infos.lock().unwrap().contains_key(*pkg) => {
                let (uid, asks, granted) = self.infos.lock().unwrap()[*pkg].clone();
                let shared = if self.shared.lock().unwrap().contains(*pkg) {
                    "    sharedUser=SharedUserSetting{1a2b com.example.shared/10425}\n"
                } else {
                    ""
                };
                let mut text = format!(
                    "Packages:\n  Package [{pkg}] (1a2b):\n    appId={uid}\n{shared}    requested permissions:\n"
                );
                for p in &asks {
                    text.push_str(&format!("      android.permission.{p}\n"));
                }
                text.push_str("    User 0: installed=true\n      runtime permissions:\n");
                if asks.iter().any(|p| p == "POST_NOTIFICATIONS") {
                    text.push_str(&format!(
                        "        android.permission.POST_NOTIFICATIONS: granted={granted}, flags=[ USER_SET]\n"
                    ));
                }
                CommandOutput::ok(&text)
            }
            ["pm", verb @ ("grant" | "revoke"), "--user", "0", pkg, "android.permission.POST_NOTIFICATIONS"] =>
            {
                if let Some(i) = self.infos.lock().unwrap().get_mut(*pkg) {
                    i.2 = *verb == "grant";
                }
                CommandOutput::ok("")
            }
            ["cmd", "netpolicy", "list", list] => {
                let want = *list == "restrict-background-whitelist";
                let uids: Vec<String> = self
                    .data_policy
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|(_, a)| **a == want)
                    .map(|(u, _)| u.to_string())
                    .collect();
                let uids = if uids.is_empty() {
                    "none".to_string()
                } else {
                    uids.join(" ")
                };
                CommandOutput::ok(&format!("Restrict background UIDs: {uids}\n"))
            }
            ["cmd", "netpolicy", verb @ ("add" | "remove"), list, uid] => {
                let allowed = *list == "restrict-background-whitelist";
                let uid = uid.parse().unwrap();
                self.set_data_policy(uid, (*verb == "add").then_some(allowed));
                CommandOutput::ok("")
            }
            ["ime", "list", "-s"] => {
                let list = self.ime_enabled(program, args, timeout)?;
                CommandOutput::ok(&list.iter().map(|i| format!("{i}\n")).collect::<String>())
            }
            ["ime", verb @ ("enable" | "disable" | "set"), id] => {
                let id = id.trim_matches('\'').to_string();
                let mut list = self.ime_enabled(program, args, timeout)?;
                let out = match *verb {
                    "enable" => {
                        if !list.contains(&id) {
                            list.push(id.clone());
                        }
                        format!("Input method {id}: enabled now\n")
                    }
                    "disable" => {
                        list.retain(|i| *i != id);
                        format!("Input method {id}: disabled now\n")
                    }
                    _ => {
                        self.set_setting("secure", "default_input_method", Some(&id));
                        format!("Input method {id} selected\n")
                    }
                };
                *self.ime.lock().unwrap() = Some(list);
                CommandOutput::ok(&out)
            }
            ["am", "force-stop", _] => CommandOutput::ok(""),
            ["cmd", "connectivity", "get-chain3-enabled"] => {
                CommandOutput::ok(if *self.chain3.lock().unwrap() {
                    "chain:enabled\n"
                } else {
                    "chain:disabled\n"
                })
            }
            ["cmd", "connectivity", "set-chain3-enabled", v @ ("true" | "false")] => {
                *self.chain3.lock().unwrap() = *v == "true";
                CommandOutput::ok("")
            }
            ["cmd", "connectivity", "get-package-networking-enabled", pkg] => {
                let blocked = self.net_blocked.lock().unwrap().contains(*pkg);
                CommandOutput::ok(&format!("{}\n", !blocked))
            }
            ["cmd", "connectivity", "set-package-networking-enabled", v @ ("true" | "false"), pkg] =>
            {
                let mut b = self.net_blocked.lock().unwrap();
                if *v == "true" {
                    b.remove(*pkg);
                } else {
                    b.insert(pkg.to_string());
                }
                CommandOutput::ok("")
            }
            ["am", "start", "-a", "android.intent.action.DELETE", "-d", target] => {
                let pkg = target.strip_prefix("package:").unwrap_or(target);
                if self.failing_prompts.lock().unwrap().contains(pkg) {
                    return Ok(CommandOutput::fail(
                        1,
                        "Error: Activity class does not exist.\n",
                    ));
                }
                if self.accepted_prompts.lock().unwrap().contains(pkg) {
                    if let Some(st) = self.state.lock().unwrap().get_mut(pkg) {
                        st.installed = false;
                    }
                }
                CommandOutput::ok(&format!(
                    "Starting: Intent {{ act=android.intent.action.DELETE dat={target} }}\n"
                ))
            }
            ["pm", "list", "packages"] => CommandOutput::ok(&self.list(false, None)),
            ["pm", "list", "packages", "-d"] => CommandOutput::ok(&self.list(true, None)),
            // Con `-u` salen también los quitados solo para el usuario 0.
            ["pm", "list", "packages", "-u"] => CommandOutput::ok(
                &self
                    .state
                    .lock()
                    .unwrap()
                    .keys()
                    .map(|p| format!("package:{p}\n"))
                    .collect::<String>(),
            ),
            ["pm", "list", "packages", "-3"] => {
                let base = self.base.run(program, args, timeout)?;
                if base.exit_code != Some(0) {
                    return Ok(base);
                }
                let mut text = base.stdout;
                for p in self.third_party_added.lock().unwrap().iter() {
                    text.push_str(&format!("package:{p}\n"));
                }
                CommandOutput::ok(&text)
            }
            ["pm", "list", "packages", "-d", pkg] => CommandOutput::ok(&self.list(true, Some(pkg))),
            ["pm", "list", "packages", pkg] if !pkg.starts_with('-') => {
                CommandOutput::ok(&self.list(false, Some(pkg)))
            }
            ["pm", "uninstall", "-k", "--user", "0", pkg]
            | ["pm", "uninstall", "--user", "0", pkg] => self.write(VERB_UNINSTALL, pkg),
            ["pm", "disable-user", "--user", "0", pkg] => self.write(VERB_DISABLE, pkg),
            ["pm", "enable", "--user", "0", pkg] => self.write(VERB_ENABLE, pkg),
            ["cmd", "package", "install-existing", "--user", "0", pkg] => {
                self.write(VERB_INSTALL_EXISTING, pkg)
            }
            _ if is_write => panic!("PhoneSim: escritura no permitida `{shell}`"),
            _ => return self.base.run(program, args, timeout),
        };
        Ok(out)
    }
}
