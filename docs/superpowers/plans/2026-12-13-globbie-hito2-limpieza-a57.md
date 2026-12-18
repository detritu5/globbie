# Globbie · Hito 2: limpieza segura, restaurar e informe (recorrido completo con el Samsung A57)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** que Detri pueda recorrer la app de punta a punta con su Galaxy A57: copia de seguridad, revisar y aplicar la limpieza (paso 6) con el verificador de seguridad, deshacer cualquier cambio desde «Restaurar e historial» y terminar en el informe final (paso 9), que es el único que dice si se puede reiniciar.

**Architecture:** el núcleo gana una vía de escritura **tipada y privada del crate** (`WriteCommand` → `Adb::shell_write`, `pub(crate)`), a la que solo llegan dos funciones públicas: `debloat::apply_debloat` y `restore::restore`. Las dos pasan por el verificador (`safety`: pre-check antes de cada cambio, post-check después de cada lote) y escriben cada cambio en un historial en disco (`journal`) **antes** de ejecutarlo. Deshacer usa siempre el estado de la copia original (`original_snapshot.json`), nunca valores fijos. La capa de Tauri solo traduce órdenes y la interfaz añade el paso 6, el panel de historial y el paso 9.

**Tech Stack:** el del hito 1 (Rust estable, Tauri 2, React 19 + TS + zustand + Vite, Vitest + Testing Library). Sin dependencias nuevas.

**Spec:** `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` (secciones 2, 6.2, 6.7, 6.9, 6.10, 7 y 10).

**Fuera de este hito (hito 3 y siguientes):** instalar apps (paso 4), instalador de Vivo (paso 5), notificaciones con Doze y AppOps (paso 7), guías del paso 8, la capa 3 de la estrategia (`appops ignore`, que llega con AppOps en el paso 7), reanudar el asistente donde se dejó, exportar los cambios como script y la comprobación tras OTA. En la barra lateral los pasos 4, 7 y 8 salen como «Próximamente»; el paso 5 sale como «No hace falta en este móvil» cuando el perfil no tiene ajustes de instalador (Samsung) y como «Próximamente» en otro caso.

## Global Constraints

- **Solo `user 0` y solo estas cuatro escrituras en el móvil:** `pm uninstall -k --user 0 <pkg>`, `pm disable-user --user 0 <pkg>`, `pm enable --user 0 <pkg>`, `cmd package install-existing --user 0 <pkg>`. Nada de `settings put`, `appops`, `dumpsys deviceidle +`, `reboot` ni nada que toque `/system`.
- **Lotes de 8 como máximo** (`BATCH_SIZE = 8`) y post-check después de cada lote, también al restaurar.
- **Sin copia original del móvil (`sessions/<serial>/original_snapshot.json`) no hay ninguna escritura.**
- **Solo paquetes de los Tier 1 a 3 del perfil.** Tier 4 (`KEEP`, `KEEP_AND_RESTRICT`), intocables del perfil y de `_common`, y cualquier paquete fuera de las listas se rechazan. Novato no ve el Tier 3.
- **Alerta roja:** se detiene todo, **nunca se ofrece reiniciar**, se muestra «Algo no va bien» con «Restaurar el último lote» y «Restaurar todo».
- **Solo el informe con veredicto `PASS_READY_TO_REBOOT` dice que se puede reiniciar.**
- Las reglas de seguridad no dependen del nivel y no se pueden desactivar desde la interfaz.
- Textos de la interfaz en español, todos en `ui/src/i18n/es.json`. Mensajes de error de Rust en español.
- La base de UAD-ng (GPL-3) **no se incluye en la app**: solo se usa como referencia al escribir las listas del perfil.
- Todos los tipos públicos del núcleo que llegan a la interfaz derivan `Serialize` con serde en `snake_case` (enums con `tag = "kind"`); los del historial, también `Deserialize`.
- Mensajes de commit en español, en imperativo.

## Review Focus

1. **El móvil se desconecta o se cambia por otro a mitad de la limpieza:** se para en el acto, ningún cambio se da por hecho sin leer el estado real, y nada se escribe en un móvil cuyo serial no es el de la copia. Pruebas en las Tareas 6 y 8.
2. **One UI se niega a desinstalar o a desactivar una app del sistema** (sale `Failure`, `SecurityException` o código 0 sin cambiar nada): se prueba a desactivar y, si tampoco, el paquete queda como «Protegido por el sistema» (capa 4), sin contarlo como error. Prueba en la Tarea 6.
3. **La app se cierra a mitad de un lote:** el historial ya tiene el cambio como «pendiente» y «Restaurar» lo devuelve igual, porque restaura al estado de la copia original y no da por hecho que se aplicó. Pruebas en las Tareas 5 y 7.
4. **Paquetes que ya estaban quitados o desactivados antes de Globbie** (por ejemplo con Canta): aparecen como «Ya estaba quitado», no entran en el plan, y restaurar nunca los reinstala ni los reactiva. Pruebas en las Tareas 6 y 7.
5. **Pulsar «Aplicar» dos veces o volver a aplicar tras un fallo:** la segunda orden se rechaza mientras corre la primera, y repetir solo actúa sobre lo que sigue instalado. Pruebas en las Tareas 6 y 8.

---

## Estructura de archivos

```
crates/globbie-core/src/
  adb/guard.rs           + filtro opcional de paquete en `pm list packages`
  adb/write.rs           NUEVO  WriteCommand, PackageState (vía de escritura, pub(crate))
  adb/mod.rs             + Adb::shell_write (pub(crate)), Adb::package_state
  safety.rs              NUEVO  Action, ChangeRequest, WriteContext, Rejection, precheck, PostCheck, Problem, postcheck, parse_crashes
  journal.rs             NUEVO  Journal, ChangeEntry, ChangeStatus, RestoreEntry
  debloat.rs             NUEVO  DebloatPlan, PlanItem, ItemStatus, plan_debloat, apply_debloat, ApplyOutcome, Progress
  restore.rs             NUEVO  RestoreTarget, restore, RestoreOutcome
  report.rs              NUEVO  FinalReport, Verdict, final_report
  snapshot.rs            + SnapshotSummary.writes_allowed / installer_step, PackageState::from_lists
  lib.rs                 + módulos nuevos
profiles/samsung-oneui/  listas ampliadas con los 47 paquetes de UAD-ng (Tarea 1)
src-tauri/src/
  state.rs               + snapshot, last_postcheck, write_lock
  commands.rs            + debloat_plan, apply_debloat, history, restore_changes, final_report
ui/src/
  api.ts                 + tipos y llamadas nuevas
  state/store.ts         + estado "skipped", continuar tras la copia, historial abierto
  components/Sidebar.tsx + «No hace falta», enlace a historial activo
  steps/Debloat.tsx      NUEVO  paso 6: revisar cambios, aplicar, alerta roja
  history/History.tsx    NUEVO  Restaurar e historial
  steps/Report.tsx       NUEVO  paso 9
docs/pruebas/hito2-limpieza-a57.md   NUEVO  guía de la prueba real
```

---

### Task 1: Clasificar los 47 paquetes del A57 que UAD-ng recomienda y aún no están en las listas

**Files:**
- Modify: `profiles/samsung-oneui/packages_debloat_samsung.json`, `profiles/samsung-oneui/packages_untouchable_samsung.json`
- Test: `crates/globbie-core/src/profiles/mod.rs` (tests)

**Interfaces:**
- Produces: perfil Samsung en el que cada paquete de la lista de abajo está en exactamente una lista (Tier 3, Tier 4 o intocables).

Paquetes de sistema del A57 (`tests/fixtures/a57/pm_list_s.txt`) que UAD-ng marca como `Recommended` y que el perfil no menciona:

```
com.samsung.android.vtcamerasettings com.samsung.ipservice com.google.android.ondevicepersonalization.services
com.google.android.overlay.modules.healthfitness.forframework com.knox.vpn.proxyhandler
com.google.android.gms.location.history com.samsung.android.cameraxservice com.android.theme.font.notoserifsource
com.samsung.android.bbc.bbcagent com.samsung.android.shortcutbackupservice com.google.android.federatedcompute
com.samsung.android.aircommandmanager com.android.providers.settings.auto_generated_rro_product__
com.samsung.android.dbsc com.sec.location.nfwlocationprivacy com.google.android.feedback com.android.traceur
com.sec.hearingadjust com.google.android.gms.supervision com.samsung.android.ipsgeofence com.samsung.android.hdmapp
com.android.microdroid.empty_payload com.sec.android.app.billing com.samsung.android.mdx.kit
com.samsung.sec.android.teegris.tui_service com.mygalaxy.service com.google.android.adservices.api
com.samsung.android.sdk.handwriting com.samsung.android.networkdiagnostic com.google.mainline.adservices
com.monotype.android.font.samsungone com.android.hotwordenrollment.okgoogle com.wsomacp com.samsung.gpuwatchapp
com.sec.android.app.volumemonitorprovider com.samsung.android.privateaccesstokens com.android.hotwordenrollment.xgoogle
com.sec.enterprise.knox.cloudmdm.smdms com.samsung.android.knox.zt.framework com.sec.location.nsflp2
com.sec.android.app.ve.vebgm com.samsung.android.samsungpositioning com.samsung.android.server.wifi.mobilewips
com.samsung.aasaservice com.samsung.faceservice com.monotype.android.font.foundation com.skms.android.agent
```

Criterio (decisión de Claude, corregible por Detri): va a **intocables** lo que rompe una función que el usuario espera (desbloqueo facial `com.samsung.faceservice`, ubicación `com.sec.location.nsflp2` y `com.samsung.android.samsungpositioning`, pantalla segura de pagos `teegris.tui_service`, Knox de base `knox.zt.framework`, overlays `auto_generated_rro_product__` y `modules.*.forframework`, `microdroid.empty_payload`, fuente del sistema `font.samsungone`). Va a **Tier 4** lo que solo ahorra poco y puede molestar (`mobilewips`, `networkdiagnostic`, `privateaccesstokens`). El resto va a **Tier 3** (se pregunta) con `name` y `notes` en español explicando qué se pierde, y `policy: "DISABLE"` cuando la nota de UAD-ng avise de efectos secundarios. Cada `notes` termina en «UAD-ng: Recomendado.» como el resto del archivo.

- [ ] **Step 1: Prueba que falla**

```rust
#[test]
fn every_uad_recommended_a57_package_is_classified() {
    let p = bundled("samsung-oneui");
    let listed = p.listed_packages();
    for pkg in UAD_RECOMMENDED_NOT_LISTED_ON_A57 { // la lista de arriba, como const &[&str]
        assert!(listed.contains(*pkg), "{pkg} sin clasificar");
    }
    assert!(p.all_untouchable().contains("com.samsung.faceservice"));
    assert!(validate_profile(&p).is_empty());
}
```

- [ ] **Step 2:** `cargo test -p globbie-core every_uad_recommended` → FAIL con el primer paquete sin clasificar.
- [ ] **Step 3:** Añadir los 47 a las listas según el criterio.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS (incluida `samsung_debloat_lists_mark_packages_not_seen_on_the_a57`).
- [ ] **Step 5:** `git commit -m "Clasificar los paquetes del A57 que UAD-ng recomienda quitar"`

---

### Task 2: Escrituras tipadas y lectura del estado de un paquete

**Files:**
- Create: `crates/globbie-core/src/adb/write.rs`
- Modify: `crates/globbie-core/src/adb/guard.rs`, `crates/globbie-core/src/adb/mod.rs`
- Test: en los mismos módulos

**Interfaces:**
- Produces:
  - `pub enum WriteCommand { Uninstall { package: String }, Disable { package: String }, Enable { package: String }, InstallExisting { package: String } }` (Serialize/Deserialize, `tag = "kind"`, snake_case) con `pub fn argv(&self) -> Vec<String>`, `pub fn package(&self) -> &str` y `pub fn display(&self) -> String` (= `"adb shell " + argv.join(" ")`, el texto que ve el nivel Intermedio y el Avanzado).
  - `#[derive(Copy, Serialize, Deserialize, PartialEq, Eq, Debug)] pub struct PackageState { pub installed: bool, pub disabled: bool }`.
  - `impl Adb { pub(crate) fn shell_write(&self, cmd: &WriteCommand) -> Result<CommandOutput, AdbError>; pub fn package_state(&self, pkg: &str) -> Result<PackageState, AdbError> }`.
  - `guard::is_read_only_shell` acepta `["pm","list","packages", flags.., pkg]` con `pkg` que cumpla `is_package`.

`argv` exactos: `["pm","uninstall","-k","--user","0",p]`, `["pm","disable-user","--user","0",p]`, `["pm","enable","--user","0",p]`, `["cmd","package","install-existing","--user","0",p]`. `shell_write` rechaza con `AdbError::WriteBlocked` un paquete que no cumpla `is_package` (hacerla `pub(crate)` en `guard.rs`), usa `DEFAULT_TIMEOUT`, devuelve la salida **aunque el código no sea 0** (quien llama decide leyendo el estado real) y convierte en `DeviceLost` los mismos textos que `shell_read`. `package_state` lee `pm list packages <pkg>` y `pm list packages -d <pkg>` y busca la coincidencia **exacta** (el filtro de `pm` es por subcadena).

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn write_commands_have_exact_argv() { /* las cuatro, comparando con los vectores de arriba */ }
#[test] fn shell_write_rejects_bad_package() {
    assert!(matches!(adb.shell_write(&WriteCommand::Uninstall { package: "x;reboot".into() }), Err(AdbError::WriteBlocked(_))));
}
#[test] fn shell_write_returns_output_on_failure() { // FakeRunner: exit 0, stdout "Failure [DELETE_FAILED_INTERNAL_ERROR]"
    assert_eq!(out.stdout.trim(), "Failure [DELETE_FAILED_INTERNAL_ERROR]");
}
#[test] fn package_state_matches_exact_name() { // `pm list packages com.a.b` devuelve com.a.b y com.a.bx; -d devuelve com.a.bx
    assert_eq!(adb.package_state("com.a.b").unwrap(), PackageState { installed: true, disabled: false });
}
#[test] fn guard_allows_package_filter() {
    assert!(is_read_only_shell(&["pm","list","packages","-d","com.a.b"]));
    assert!(!is_read_only_shell(&["pm","list","packages","com.a.b","-d"]));
    assert!(!is_read_only_shell(&["pm","list","packages","x y"]));
}
```

- [ ] **Step 2:** `cargo test -p globbie-core adb::` → FAIL (no existen).
- [ ] **Step 3:** Implementar. `guard_blocks_writes` sigue pasando: las escrituras no entran por `shell_read`.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS.
- [ ] **Step 5:** `git commit -m "Añadir las escrituras tipadas de adb y leer el estado de un paquete"`

---

### Task 3: Verificador antes de cada cambio (pre-check)

**Files:**
- Create: `crates/globbie-core/src/safety.rs`
- Modify: `crates/globbie-core/src/snapshot.rs` (`PackageState::from_lists`), `crates/globbie-core/src/lib.rs`
- Test: `safety.rs`

**Interfaces:**
- Consumes: `Profile`, `MatchResult`, `Snapshot`, `PackageLists`, `PackageState` (Tarea 2).
- Produces:
  - `pub enum Action { Uninstall, Disable }` (serde snake_case).
  - `pub struct ChangeRequest { pub package: String, pub action: Action }`.
  - `pub struct WriteContext<'a> { pub profile: &'a Profile, pub current: &'a Snapshot, pub original: Option<&'a Snapshot> }` (`current.profile_match` dice si está soportado).
  - `pub enum Rejection { NoOriginalSnapshot, ReadOnlyDevice, Untouchable, NotInProfile, KeepTier, WrongAction, NotInOriginal, AppfilterOnlyDisable, NoOtherBrowser, NoOtherKeyboard, QualcommOnMediaTek }` con `pub fn message_es(&self) -> &'static str`.
  - `pub fn policy_action(profile: &Profile, pkg: &str) -> Option<(u8 /*tier 1..=3*/, Action)>`: `policy` ausente → `Uninstall`, `"DISABLE"` → `Disable`; Tier 4 o `KEEP*` → `None`.
  - `pub fn precheck(ctx: &WriteContext, req: &ChangeRequest, plan: &[ChangeRequest]) -> Result<(), Rejection>`.
  - `impl PackageState { pub fn from_lists(l: &PackageLists, pkg: &str) -> Option<PackageState> }`: `installed = all.contains`, `disabled = disabled.contains`; `None` si no está ni en `all` ni en `uninstalled_user0`.

Orden de las reglas (la primera que falla gana): sin `original` → `NoOriginalSnapshot`; `profile_match` no es `Supported` del mismo `profile.id` o `!profile.allows_writes()` → `ReadOnlyDevice`; en `all_untouchable()` → `Untouchable`; en Tier 4 → `KeepTier`; fuera de Tier 1-3 → `NotInProfile`; `Uninstall` sobre un paquete con `policy: "DISABLE"` → `WrongAction` (`Disable` sí vale sobre un paquete de `Uninstall`: es la capa 2); `com.vivo.appfilter` con `Uninstall` → `AppfilterOnlyDisable`; `PackageState::from_lists(original)` es `None` → `NotInOriginal`; navegador (el nombre contiene `browser`) sin otro de `KNOWN_BROWSERS` instalado, activo y fuera de `plan` → `NoOtherBrowser`; teclado (un segmento es `ime` o contiene `inputmethod`, `honeyboard` o `keyboard`, o el nombre contiene `sogou` o `baidu.input`) cuando el paquete de `default_input_method` de `current.settings` es él mismo, está en `plan`, no está instalado o está desactivado → `NoOtherKeyboard`; `com.qti.*`/`com.qualcomm.*` con `current.device.soc == MediaTek` → `QualcommOnMediaTek`.

`KNOWN_BROWSERS`: `com.android.chrome`, `org.mozilla.firefox`, `org.mozilla.fennec_fdroid`, `com.brave.browser`, `com.microsoft.emmx`, `com.opera.browser`, `com.duckduckgo.mobile.android`, `com.vivaldi.browser`, `app.vanadium.browser`, `com.sec.android.app.sbrowser`, `com.kiwibrowser.browser`. El paquete del teclado se saca de `default_input_method` cortando por `/`.

- [ ] **Step 1: Pruebas que fallan** (contexto con el perfil Samsung real y la copia del fixture A57 como `current` y `original`):

```rust
#[test] fn rejects_without_original() { assert_eq!(precheck(&ctx_without_original, &req("com.samsung.android.rubin.app", Disable), &[]), Err(Rejection::NoOriginalSnapshot)); }
#[test] fn rejects_read_only_profile() // perfil con models vacío → ReadOnlyDevice
#[test] fn rejects_untouchable() // com.samsung.android.kgclient → Untouchable, aunque se meta a mano en un tier
#[test] fn rejects_tier4_and_unknown() // un KEEP → KeepTier; "com.example.nada" → NotInProfile
#[test] fn disable_policy_cannot_be_uninstalled() // rubin con Uninstall → WrongAction; con Disable → Ok
#[test] fn uninstall_policy_may_fall_back_to_disable() // un paquete sin policy con Disable → Ok
#[test] fn vivo_appfilter_only_disable() // perfil vivo con models de prueba
#[test] fn browser_needs_another_browser() // com.vivo.browser sin Chrome → NoOtherBrowser; con Chrome instalado → Ok; con Chrome en el mismo plan → NoOtherBrowser
#[test] fn keyboard_rule_accepts_modified_gboard() // default_input_method = dev.jason.com.google.android.inputmethod.latin/.LatinIME → quitar com.sohu.inputmethod.sogou es Ok
#[test] fn keyboard_rule_blocks_removing_the_default() // default = com.sohu.inputmethod.sogou/... → NoOtherKeyboard
#[test] fn qualcomm_skipped_on_mediatek()
#[test] fn package_missing_from_original_is_rejected() // está en current.all, no en original → NotInOriginal
```

- [ ] **Step 2:** `cargo test -p globbie-core safety::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS.
- [ ] **Step 5:** `git commit -m "Añadir el verificador que revisa cada cambio antes de hacerlo"`

---

### Task 4: Comprobación después de cada lote (post-check) y crashes

**Files:**
- Modify: `crates/globbie-core/src/safety.rs`
- Test: `safety.rs`, fixture nuevo `tests/fixtures/crash/` con dos salidas de `logcat -d -b crash` (una con un `FATAL EXCEPTION` de `com.android.systemui` y otra con un crash nativo `>>> system_server <<<`), escritas a mano.

**Interfaces:**
- Produces:
  - `pub struct CrashEntry { pub process: String, pub header: String }` y `pub fn parse_crashes(log: &str) -> Vec<CrashEntry>`: una entrada por bloque Java (línea con `FATAL EXCEPTION` seguida de `Process: <nombre>, PID: <n>`; `*** FATAL EXCEPTION IN SYSTEM PROCESS` → `system_server`) o nativo (línea con `>>> <nombre> <<<`). `header` = la línea completa que abre el bloque (incluye la hora, así distingue un crash nuevo de uno viejo).
  - `pub enum Problem { VitalMissing(String), VitalDisabled(String), SystemUiDown, KeyboardInvalid(String), NewCrash { process: String, count: usize }, DeviceLost }` con `message_es(&self) -> String`.
  - `#[derive(Serialize)] pub struct PostCheck { pub problems: Vec<Problem> }` con `pub fn ok(&self) -> bool`.
  - `pub fn postcheck(adb: &Adb, profile: &Profile, original: &Snapshot, crash_baseline: &str) -> PostCheck`.

Qué mira, en este orden: `pm path` de cada paquete de `critical_bootloop_and_permissions` (perfil + `_common`) que estaba instalado en `original` (sin salida → `VitalMissing`); `pm list packages -d` cruzado con **todos** los intocables (→ `VitalDisabled`); `pidof com.android.systemui` vacío → `SystemUiDown`; el paquete de `settings get secure default_input_method` no instalado o desactivado → `KeyboardInvalid`; `parse_crashes` de `logcat -d -b crash` menos las de `crash_baseline` (diferencia por `header`), y cualquier crash nuevo de `WATCHED_PROCESSES` → `NewCrash`. Si alguna lectura devuelve `DeviceLost`, el resultado es `PostCheck { problems: vec![Problem::DeviceLost] }`.

`WATCHED_PROCESSES` (decisión de Claude: más estricta que «crashes repetidos» de `CLAUDE.md`, porque una alerta roja de más solo cuesta restaurar un lote): `system_server`, `com.android.systemui`, `com.android.packageinstaller`, `com.google.android.packageinstaller`, `com.android.permissioncontroller`, `com.google.android.permissioncontroller`, `com.vivo.upslide`, `com.sec.android.app.launcher`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn parses_java_and_native_crashes() // fixture → [systemui, system_server]
#[test] fn postcheck_passes_on_clean_a57() // FakeRunner con las salidas del fixture A57 → ok()
#[test] fn postcheck_flags_new_systemui_crash() // baseline vacío, log con systemui → NewCrash { "com.android.systemui", 1 }
#[test] fn old_crashes_do_not_count() // mismo log en baseline y ahora → ok()
#[test] fn postcheck_flags_missing_vital() // pm path com.android.systemui vacío → VitalMissing
#[test] fn postcheck_flags_bad_keyboard() // default_input_method de un paquete en -d → KeyboardInvalid
#[test] fn postcheck_device_lost() // stderr "error: device offline" → [DeviceLost]
```

- [ ] **Step 2:** `cargo test -p globbie-core safety::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS.
- [ ] **Step 5:** `git commit -m "Comprobar el móvil después de cada lote y detectar crashes nuevos"`

---

### Task 5: Historial de cambios en disco

**Files:**
- Create: `crates/globbie-core/src/journal.rs`
- Modify: `crates/globbie-core/src/session.rs` (`SessionStore::journal_path`), `lib.rs`
- Test: `journal.rs`

**Interfaces:**
- Consumes: `WriteCommand`, `PackageState`, `Action`, `SessionStore`.
- Produces:
  - `SessionStore::journal_path(&self, serial: &str) -> PathBuf` = `sessions/<serial saneado>/journal.jsonl` (junto a `original_snapshot.json`; sirve entre sesiones).
  - `pub enum ChangeStatus { Pending, Done { after: PackageState, fallback: bool }, Protected { detail: String }, Failed { detail: String } }`.
  - `pub struct ChangeEntry { pub id: u64, pub batch: u64, pub ts: String, pub session: String, pub package: String, pub name: Option<String>, pub action: Action, pub original: PackageState, pub status: ChangeStatus }`.
  - `pub struct RestoreEntry { pub of: u64, pub ts: String, pub ok: bool, pub detail: String }`.
  - `pub struct Journal` con `open(store: &SessionStore, serial: &str) -> io::Result<Journal>`, `next_batch(&self) -> u64`, `next_id(&self) -> u64`, `record_change(&mut self, e: &ChangeEntry) -> io::Result<()>`, `record_restore(&mut self, e: &RestoreEntry) -> io::Result<()>`, `changes(&self) -> Vec<ChangeEntry>` (la última línea de cada `id` gana, en orden de `id`), `restored(&self, id: u64) -> bool` (hay un `RestoreEntry { ok: true }` posterior a su último cambio).

Cada línea es un JSON con `"type": "change" | "restore"`. Se escribe con `OpenOptions::append` y `sync_data` en cada línea; una línea final cortada (la app se cerró escribiendo) se ignora al leer.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn last_status_wins() // Pending y luego Done con el mismo id → changes()[0].status es Done
#[test] fn survives_reopen() // escribir, soltar, reabrir → mismos changes y next_batch avanza
#[test] fn pending_stays_pending_after_crash() // solo Pending escrito → status Pending al reabrir
#[test] fn truncated_last_line_is_ignored()
#[test] fn restore_marks_change_restored()
#[test] fn serial_with_odd_chars_uses_sanitized_folder() // "192.168.1.5:5555"
```

- [ ] **Step 2:** `cargo test -p globbie-core journal::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS.
- [ ] **Step 5:** `git commit -m "Guardar el historial de cambios del móvil en el PC"`

---

### Task 6: Motor de limpieza: plan, lotes, capas y alerta roja

**Files:**
- Create: `crates/globbie-core/src/debloat.rs`
- Modify: `lib.rs`
- Test: `debloat.rs` (con `FakeRunner` y el fixture A57)

**Interfaces:**
- Consumes: Tareas 2 a 5; `Level` de `settings.rs`.
- Produces:
  - `pub const BATCH_SIZE: usize = 8;`
  - `pub enum ItemStatus { Proposed { selected: bool }, NotPresent, AlreadyDone, Blocked(Rejection) }`.
  - `pub struct PlanItem { pub package: String, pub name: Option<String>, pub notes: Option<String>, pub tier: u8, pub action: Action, pub status: ItemStatus, pub command: String, pub undo: String }` (`command`/`undo` = `WriteCommand::display()`; `undo` es `cmd package install-existing …` para `Uninstall` y `pm enable …` para `Disable`).
  - `pub struct DebloatPlan { pub items: Vec<PlanItem>, pub kept: Vec<PlanItem> /* Tier 4 presentes */, pub protected_count: usize /* intocables presentes */ }`.
  - `pub fn plan_debloat(ctx: &WriteContext, level: Level) -> DebloatPlan`.
  - `pub enum ItemResult { Uninstalled, Disabled, DisabledFallback, Protected(String), AlreadyDone, NotPresent, Rejected(Rejection), Failed(String) }`.
  - `pub enum StopReason { RedAlert(PostCheck), DeviceLost, WrongDevice }`.
  - `pub struct ApplyOutcome { pub results: Vec<(String, ItemResult)>, pub batches: Vec<u64>, pub stopped: Option<StopReason>, pub last_postcheck: Option<PostCheck> }`.
  - `pub struct Progress { pub batch: usize, pub batches: usize, pub done: usize, pub total: usize, pub package: String }`.
  - `pub fn apply_debloat(adb: &Adb, ctx: &WriteContext, journal: &mut Journal, session: &str, selection: &[String], progress: &mut dyn FnMut(&Progress)) -> io::Result<ApplyOutcome>`.

`plan_debloat`: un `PlanItem` por paquete de Tier 1-3 (el Tier 3 no aparece en `Level::Novato`); estado a partir de `ctx.current`: no instalado y no en `uninstalled_user0` → `NotPresent`; desinstalado o, con `Action::Disable`, ya desactivado → `AlreadyDone`; `precheck` falla → `Blocked`; si no, `Proposed { selected: tier <= 2 }`.

`apply_debloat`, por pasos:
1. Antes de nada, `adb.devices()` debe dar `Ready` con `serial == ctx.current.serial`; si no → `stopped: WrongDevice`, sin escribir nada.
2. Leer `logcat -d -b crash` como base para el post-check.
3. Cada paquete de `selection` pasa por `policy_action` y `precheck` con el plan entero; si no pasa → `Rejected`, sin tocarlo. Si un paquete devuelve `NoOriginalSnapshot` o `ReadOnlyDevice`, no se aplica ninguno.
4. En lotes de `BATCH_SIZE`, para cada paquete: `package_state` (no instalado → `NotPresent`; ya en el estado buscado → `AlreadyDone`); `record_change(Pending)` **antes** de ejecutar; ejecutar la capa 1 (`Uninstall`) o directamente la 2 (`Disable`); volver a leer `package_state`; si la capa 1 no lo quitó, se prueba la 2 y se vuelve a leer; según el estado final se registra `Done { fallback }` o `Protected` (capa 4: no cambió nada; `detail` = stdout + stderr recortados a 300 caracteres). `progress` se llama antes de cada paquete.
5. Después de cada lote, `postcheck`. Si `!ok()` → `stopped: RedAlert` (o `DeviceLost` si el problema es `DeviceLost`) y no se empieza otro lote.
6. Un `AdbError::DeviceLost` a mitad de paquete deja el cambio en `Pending` y para con `DeviceLost`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn plan_hides_tier3_for_novato_and_preselects_tiers_1_2()
#[test] fn plan_marks_missing_and_already_removed() // paquete del T1 ausente del A57 → NotPresent; uno en uninstalled_user0 → AlreadyDone
#[test] fn applies_in_batches_of_eight_with_postcheck_each() // 10 paquetes → 2 lotes, 2 post-checks (contar `pidof` en calls())
#[test] fn uninstall_refused_falls_back_to_disable() // uninstall "Failure [-1000]" y el paquete sigue → disable-user → DisabledFallback
#[test] fn refused_twice_is_protected_not_failed() // las dos capas sin efecto → Protected
#[test] fn journal_has_pending_before_command() // FakeRunner que comprueba que la línea Pending ya está escrita al recibir `pm uninstall`
#[test] fn red_alert_stops_before_next_batch() // post-check del lote 1 con crash nuevo de systemui → ningún `pm` del lote 2
#[test] fn wrong_device_writes_nothing() // devices dice otro serial → WrongDevice y cero escrituras
#[test] fn device_lost_mid_batch_leaves_pending()
#[test] fn rejected_package_is_never_touched() // kgclient en selection → Rejected y ninguna orden con kgclient
#[test] fn rerun_only_touches_what_is_still_installed() // segunda pasada: lo ya quitado → AlreadyDone
```

- [ ] **Step 2:** `cargo test -p globbie-core debloat::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS; `cargo clippy -p globbie-core -- -D warnings` limpio.
- [ ] **Step 5:** `git commit -m "Aplicar la limpieza en lotes con el verificador y la alerta roja"`

---

### Task 7: Restaurar e informe final

**Files:**
- Create: `crates/globbie-core/src/restore.rs`, `crates/globbie-core/src/report.rs`
- Modify: `lib.rs`
- Test: en los mismos módulos

**Interfaces:**
- Consumes: Tareas 2 a 6.
- Produces:
  - `pub enum RestoreTarget { Change(u64), Batch(u64), All }` (serde `tag = "kind"`, snake_case).
  - `pub struct RestoreOutcome { pub restored: Vec<String>, pub failed: Vec<(String, String)>, pub postcheck: Option<PostCheck>, pub stopped: Option<StopReason> }`.
  - `pub fn restore(adb: &Adb, profile: &Profile, original: &Snapshot, journal: &mut Journal, target: RestoreTarget) -> io::Result<RestoreOutcome>`.
  - `pub enum Verdict { PassReadyToReboot, NotReady { reasons: Vec<String> } }` (serde: `"PASS_READY_TO_REBOOT"` para el primero).
  - `pub struct FinalReport { pub verdict: Verdict, pub model: String, pub uninstalled: usize, pub disabled: usize, pub protected: Vec<String>, pub failed: Vec<String>, pub pending: Vec<String>, pub restored: usize, pub postcheck: Option<PostCheck> }`.
  - `pub fn final_report(current: &Snapshot, journal: &Journal, last_postcheck: Option<&PostCheck>) -> FinalReport`.

`restore`: toma del historial los cambios del objetivo con estado `Pending` o `Done` y no restaurados, en orden inverso de `id`. Para cada uno, el objetivo es `PackageState::from_lists(&original.packages, pkg)` (nunca `ChangeEntry.original` si discrepan: manda la copia original). Con `package_state`: si no está instalado y el original sí → `InstallExisting`; volver a leer; si `disabled` difiere del original → `Enable` o `Disable`; volver a leer; si coincide con el original → `RestoreEntry { ok: true }`, si no → `ok: false` con el detalle. Mismo control de serial que en la limpieza (contra `original.serial`), base de crashes leída al empezar, lotes de 8 y post-check tras cada lote (con alerta roja). Nunca toca un paquete que no esté en el historial.

`final_report`: `PassReadyToReboot` solo si `last_postcheck` existe y es `ok()`, no hay cambios `Pending` ni `Failed`. Cada otra causa es una frase en español en `reasons` («Hay cambios sin confirmar: …», «La última comprobación encontró problemas: …», «Todavía no se ha hecho ningún cambio»). `Protected` no impide el `PASS`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn restore_reinstalls_and_matches_original()
#[test] fn restore_keeps_originally_disabled_package_disabled() // en original estaba en -d → tras install-existing se manda disable-user
#[test] fn restore_pending_change_works() // Pending (la app se cerró) → se restaura igual
#[test] fn restore_is_noop_when_already_original() // nada que mandar → ok sin órdenes de escritura
#[test] fn restore_batch_only_touches_that_batch()
#[test] fn restore_all_goes_in_reverse_order()
#[test] fn restore_never_touches_unjournaled_packages()
#[test] fn report_pass_only_with_clean_postcheck_and_no_pending()
#[test] fn report_lists_protected_without_failing()
```

- [ ] **Step 2:** `cargo test -p globbie-core restore:: report::` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `cargo test -p globbie-core` → PASS.
- [ ] **Step 5:** `git commit -m "Restaurar cambios desde la copia original y generar el informe final"`

---

### Task 8: Comandos de Tauri

**Files:**
- Modify: `src-tauri/src/state.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `crates/globbie-core/src/snapshot.rs`
- Test: `src-tauri/src/commands.rs` (tests de las funciones puras), `snapshot.rs`

**Interfaces:**
- Consumes: Tareas 3 a 7.
- Produces:
  - `SnapshotSummary` gana `writes_allowed: bool` (perfil `Supported` y `allows_writes()`) e `installer_step: bool` (el perfil tiene `installer_bypass_flags`). `Snapshot::summary(&self, profiles: &[Profile]) -> SnapshotSummary`.
  - `AppState` gana `snapshot: Mutex<Option<Snapshot>>` (la de esta ejecución, la pone `capture_backup`), `last_postcheck: Mutex<Option<PostCheck>>` y `write_lock: Mutex<()>`.
  - Comandos (todos con `StepId::Debloat` salvo `final_report`, con `StepId::Report`):
    - `debloat_plan() -> DebloatPlan`
    - `apply_debloat(packages: Vec<String>) -> ApplyOutcome`, que emite `debloat-progress` con `Progress`
    - `history() -> Vec<ChangeEntry>` (con `restored: bool` en un DTO `HistoryItem { entry, restored }`)
    - `restore_changes(target: RestoreTarget) -> RestoreOutcome`
    - `final_report() -> FinalReport`, que además lo guarda como `report.json` en la sesión
  - Mensajes de error (constantes, contrato con la interfaz como en el hito 1): `NO_BACKUP_ERROR = "Haz primero la copia de seguridad"`, `BUSY_ERROR = "Ya hay cambios en marcha; espera a que terminen"`.

`apply_debloat` y `restore_changes` usan `write_lock.try_lock()`; si está tomado → `BUSY_ERROR`. Cargan el original con `serde_json` desde `store.original_snapshot_path(serial)`; si no existe, el pre-check rechaza (no se duplica la regla aquí). Guardan el `PostCheck` del resultado en `last_postcheck`. El serializado de los tipos del núcleo se usa tal cual (serde), sin DTOs duplicados salvo `HistoryItem`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn summary_reports_writes_allowed_for_a57() // perfil samsung + fixture → true; perfil vivo sin modelos → false
#[test] fn summary_installer_step_false_for_samsung()
#[test] fn errors_match_the_ui_contract() // NO_BACKUP_ERROR y BUSY_ERROR iguales a las de ui/src/api.ts (leyendo el archivo, como backup_errors_match_the_ui_contract)
```

- [ ] **Step 2:** `cargo test -p globbie-core` y `cargo test -p globbie-app` (en el CI de Windows) → FAIL.
- [ ] **Step 3:** Implementar y registrar los comandos en `generate_handler!`.
- [ ] **Step 4:** `cargo test -p globbie-core` PASS en local; CI `windows` verde.
- [ ] **Step 5:** `git commit -m "Exponer la limpieza, el historial y el informe a la interfaz"`

---

### Task 9: Interfaz · Continuar tras la copia y paso 6 (Revisar cambios y aplicar)

**Files:**
- Create: `ui/src/steps/Debloat.tsx`, `ui/src/steps/Debloat.test.tsx`
- Modify: `ui/src/api.ts`, `ui/src/state/store.ts`, `ui/src/components/Sidebar.tsx`, `ui/src/steps/Backup.tsx`, `ui/src/App.tsx`, `ui/src/i18n/es.json`, `ui/src/theme.css`
- Test: `Debloat.test.tsx`, `Sidebar.test.tsx`, `Backup.test.tsx`

**Interfaces:**
- Consumes: comandos y tipos de la Tarea 8.
- Produces: `StepStatus` gana `"skipped"`; acción `continueAfterBackup(summary)`: marca `install_apps`, `notifications` y `phone_settings` como `locked` («Próximamente»), `installer_bypass` como `skipped` si `!summary.installer_step`, y deja activo `debloat`. `completeDebloat()` deja `debloat: "done"` y activo `report`.

Comportamiento:
- En la copia, el botón **«Continuar con la limpieza»** solo aparece si `writes_allowed`; si no, sigue el aviso de solo lectura del hito 1.
- Pantalla «Revisar cambios»: una tarjeta numerada por tier («1 · Telemetría y publicidad», «2 · Extras de fábrica», «3 · Opcionales: tú eliges»), y debajo «Se conservan» (Tier 4) y «Protegidos: N paquetes» con candado. Cada fila: nombre, «Qué hace» (`notes`), etiqueta «Se desinstala» o «Se desactiva», interruptor **Mantener** (Tier 1-2) o **Quitar** (Tier 3, apagado por defecto). Desde Intermedio, el paquete, `command` y «Para deshacer: `undo`». Las filas `NotPresent` se agrupan en «No vienen en tu móvil (N)», las `AlreadyDone` en «Ya estaban quitados (N)» y las `Blocked` muestran `message_es` con candado.
- Aviso fijo arriba: «Si algo va mal, restaura antes de reiniciar el móvil.»
- **«Aplicar N cambios»** → confirmación («Se quitarán N apps en lotes de 8. Después de cada lote Globbie comprueba que el móvil sigue bien.») → barra de progreso con «Lote b de B · paquete» (evento `debloat-progress`) → resultados por paquete.
- `stopped.kind === "red_alert"` → panel rojo «Algo no va bien. **No reinicies el móvil.**» con los problemas y los botones «Restaurar el último lote» (`{kind:"batch", id: último}`) y «Restaurar todo». `device_lost`/`wrong_device` → vuelve a «Conectar el móvil» con su mensaje.
- Sin alerta → botón «Ver el informe final».

- [ ] **Step 1: Pruebas que fallan** (api mockeada como en los tests del hito 1)

```tsx
test("novato no ve el tier 3 y aplica solo lo marcado")
test("Mantener excluye un paquete de la orden apply_debloat")
test("intermedio ve el comando y cómo deshacerlo")
test("la alerta roja ofrece restaurar el lote y nunca reiniciar") // no hay texto "reinicia" salvo "No reinicies"
test("con BUSY_ERROR muestra el aviso y no duplica la orden")
test("la barra lateral marca el paso 5 como 'No hace falta' en Samsung")
test("sin writes_allowed no aparece Continuar con la limpieza")
```

- [ ] **Step 2:** `npm --prefix ui test` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `npm --prefix ui test` PASS; `npm --prefix ui run build` sin errores.
- [ ] **Step 5:** `git commit -m "Añadir el paso de limpieza con la revisión de cambios"`

---

### Task 10: Interfaz · Restaurar e historial y paso 9 (Informe final)

**Files:**
- Create: `ui/src/history/History.tsx`, `ui/src/history/History.test.tsx`, `ui/src/steps/Report.tsx`, `ui/src/steps/Report.test.tsx`
- Modify: `ui/src/components/Sidebar.tsx`, `ui/src/state/store.ts`, `ui/src/App.tsx`, `ui/src/i18n/es.json`

**Interfaces:**
- Consumes: `history`, `restore_changes`, `final_report` (Tarea 8).
- Produces: `historyOpen: boolean` y `setHistoryOpen` en el store; el enlace «Restaurar e historial» de la barra lateral se activa en cuanto hay copia.

Comportamiento:
- **Historial:** lotes de más reciente a más antiguo, con fecha y hora local; cada cambio con su estado («Desinstalado», «Desactivado», «Desactivado (no se dejó desinstalar)», «Protegido por el sistema», «Sin confirmar», «Restaurado»). Botones «Deshacer» por cambio, «Deshacer este lote» y «Restaurar todo» (este último con confirmación). Aviso destacado: «Restaura antes de reiniciar si algo va mal. Funciona mientras el móvil esté conectado.» Tras restaurar se vuelve a pedir `history()` y se muestra el resultado y, si hay alerta roja, el mismo panel rojo del paso 6.
- **Informe (paso 9):** `final_report()` al entrar. `PASS_READY_TO_REBOOT` → tarjeta verde «Todo en orden. Ya puedes reiniciar el móvil.» con los recuentos. `NotReady` → tarjeta ámbar con cada motivo y «Abrir Restaurar e historial». Lista de «Protegidos por el sistema» con una frase: «One UI no deja quitar estas apps sin root; se quedan como estaban.» Botón «Exportar los registros» (el del hito 1), que ya incluye `report.json`.

- [ ] **Step 1: Pruebas que fallan**

```tsx
test("deshacer un cambio llama a restore_changes con {kind:'change', id}")
test("restaurar todo pide confirmación")
test("los cambios pendientes salen como 'Sin confirmar'")
test("el informe solo dice que se puede reiniciar con PASS_READY_TO_REBOOT")
test("el informe NotReady lista los motivos y abre el historial")
```

- [ ] **Step 2:** `npm --prefix ui test` → FAIL.
- [ ] **Step 3:** Implementar.
- [ ] **Step 4:** `npm --prefix ui test` PASS; `npm --prefix ui run build` sin errores.
- [ ] **Step 5:** `git commit -m "Añadir Restaurar e historial y el informe final"`

---

### Task 11: Guía de la prueba real con el A57 y documentación

**Files:**
- Create: `docs/pruebas/hito2-limpieza-a57.md`
- Modify: `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` (estado del hito 2 y decisiones de Claude de este plan), `profiles/README.md` (qué hace cada acción y cómo se deshace)

**Interfaces:** ninguna nueva.

La guía, para Detri, en pasos cortos:
1. Instalar el artefacto `Globbie-instalador` del CI.
2. Hacer los pasos 1 a 3 como en el hito 1, con el mismo A57: la copia original ya existe y no se sobrescribe.
3. **Primera pasada pequeña, en Intermedio:** dejar marcados solo 3 paquetes del Tier 1 (`com.samsung.android.rubin.app`, `android.autoinstalls.config.samsung`, `com.facebook.services`), aplicar y comprobar en el móvil que han desaparecido o salen desactivados.
4. Deshacer ese lote desde «Restaurar e historial» y comprobar que vuelven.
5. Aplicar Tier 1 y 2 completos; anotar los «Protegidos por el sistema».
6. Usar el móvil unos minutos (llamada, cámara, teclado, notificaciones de WhatsApp) **antes** de reiniciar; abrir el informe; reiniciar solo si dice «Todo en orden».
7. Tras reiniciar, volver a conectar y hacer otra copia; exportar el ZIP y dejarlo en la carpeta del proyecto.
8. Si algo va mal: no reiniciar, «Restaurar todo», exportar los registros.

- [ ] **Step 1:** Escribir la guía y actualizar el diseño y `profiles/README.md`.
- [ ] **Step 2:** `cargo test -p globbie-core` y `npm --prefix ui test` siguen en verde (nada de código).
- [ ] **Step 3:** `git commit -m "Escribir la guía de la prueba de limpieza con el A57"`

---

## Decisiones de Claude en este plan (corregibles)

- La capa 3 (`appops ignore`) llega en el hito 3 con AppOps; aquí un paquete que no se deja desinstalar ni desactivar queda como «Protegido por el sistema».
- Cualquier crash nuevo de un proceso vigilado dispara la alerta roja, aunque no se repita.
- El estado de cada paquete se lee después de cada cambio con `pm list packages <paquete>` (filtro añadido al guardián de lectura).
- Los 47 paquetes de UAD-ng: lo que rompe una función que el usuario espera va a intocables (desbloqueo facial, ubicación, pagos seguros); lo dudoso, al Tier 4; el resto, al Tier 3 para que lo elija el usuario.
- «Mantener» está en todos los niveles; el Tier 3 solo en Intermedio y Avanzado, como dice el diseño.
