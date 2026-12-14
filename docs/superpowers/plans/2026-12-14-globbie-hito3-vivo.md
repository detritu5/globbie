# Globbie hito 3: pasos 4, 5, 7 y 8 con el Vivo X500 Pro Max — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Que la app recorra con el Vivo X500 Pro Max real los pasos que faltan: 4 Instalar apps, 5 Quitar bloqueo del instalador, 7 Notificaciones y 8 Ajustes en el móvil, con historial, restauración y reanudación por móvil; y que la limpieza desinstale de verdad las apps chinas de `/data/preload`, con confirmación en el móvil.

**Architecture:** El núcleo Rust gana órdenes de escritura nuevas (ajustes, Doze, AppOps, teclado, abrir pantallas, instalar APK), todas cerradas y validadas en `adb/write.rs`, y un tipo de cambio nuevo, el «ajuste» (`Tweak`), que se anota en el mismo `journal.jsonl` antes de hacerse, pasa por el verificador (`safety::precheck_tweak`), se comprueba leyendo el estado real y se restaura al valor de la copia original. Cada paso es un módulo pequeño (`install_apps`, `bypass`, `notifications`, `progress`) que reutiliza los lotes, el post-check y las paradas de la limpieza. La interfaz añade tres pantallas y un visor de guías con «Abrir en el móvil», comprobación automática y cuenta atrás.

**Fuera de este hito:** «Comprobar tras actualizar» (OTA, sección 6.8 bis) y pasar el perfil de Vivo a `tested: true` (eso llega tras la pasada real de la guía de la Tarea 16).

**Tech Stack:** Rust (globbie-core, Tauri 2 en `src-tauri`), React 19 + TypeScript + zustand + Vitest en `ui/`, `reqwest` detrás del trait `Http`, `zip` para `.apkm/.apks`.

**Spec:** `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` (secciones 3, 4, 6.2, 6.6, 6.7, 6.8, 6.10, 7, 8, 10). Fuentes del usuario para textos y órdenes: `plan.md` (fases 1, 2, 4 y 5) y `docs/01-manual-ui-steps.md` / `docs/02-china-rom-alternatives.md` de su carpeta local (copia en la sesión: `/mnt/user-data/uploads/Globbie/`). Datos reales del Vivo: `crates/globbie-core/tests/fixtures/x500/`.

## Global Constraints

- **Solo `user 0` y reversible:** `pm uninstall -k --user 0`, `pm disable-user --user 0`, `appops`, `settings`, `dumpsys deviceidle`. Nada que modifique `/system`. Única excepción, pedida por Detri (14 dic): las apps de `/data/preload` con `policy` `UNINSTALL_ON_PHONE` las desinstala el propio usuario pulsando «Aceptar» en la ventana de Android que abre Globbie (Tarea 15); al restaurar, si `install-existing` falla, se dice que hay que instalarla desde una tienda.
- Toda escritura pasa por el verificador; sus reglas no dependen del nivel ni se pueden desactivar desde la interfaz. Sin copia inicial, ninguna escritura.
- `com.vivo.appfilter`: solo `pm disable-user --user 0`; nunca `uninstall`. `com.android.packageinstaller` nunca se toca.
- Cualquier teclado: solo si Gboard u otro teclado válido es ya el predeterminado. Al restaurar, «primero se reactiva y se pone como predeterminado el teclado original, y solo después se quita Gboard».
- **Fuentes verificadas:** GitHub Releases oficiales de los repos de `apps_catalog.json` y servidores de Google. Las apps de Google se instalan con el enlace de Play Store abierto en el móvil (`market://details?id=<paquete>`) o arrastrando el usuario un `.apk`/`.apkm`/`.apks`. Nada de APKMirror automático.
- Cada APK descargado: ZIP real (empieza por `PK\x03\x04`) y más de 100 KB; si no, no se instala. Si un repo falla, se informa y se sigue con los demás.
- Instalar: `adb install -r` (reintento con `-t` si `INSTALL_FAILED_TEST_ONLY`; si `INSTALL_FAILED_USER_RESTRICTED`, guía de «Instalación mediante USB»); divididos con `adb install-multiple -r`.
- Gboard: `ime enable` + `ime set` y verificar `default_input_method`.
- Novato instala las apps de prioridad 1 y 2; Intermedio y Avanzado pueden desmarcar. Apps opcionales solo si el usuario las marca; ShizuCallRecorder desde Intermedio, CallVault solo en Avanzado con aviso; excluyentes; aviso de consentimiento antes de instalar una grabadora de llamadas.
- Notificaciones: por app `dumpsys deviceidle whitelist +<pkg>`, `cmd appops set <pkg> RUN_IN_BACKGROUND allow`, `RUN_ANY_IN_BACKGROUND allow`, `WAKE_LOCK allow`; lista de «4 reglas manuales» por app para el paso 8.
- Lotes de máximo 8 (`BATCH_SIZE`) y post-check tras cada lote; alerta roja = parar, no reiniciar, ofrecer restaurar.
- **Al deshacer se usan los valores guardados en la copia inicial** (un ajuste que no existía se borra).
- «Restaurar todo»: las apps que instaló Globbie se quedan salvo que el usuario marque «Desinstalar también las apps que instaló Globbie».
- Reanudar donde lo dejó: estado por número de serie del móvil.
- Textos de la interfaz en español, en `ui/src/i18n/es.json`. Lenguaje para novatos, sin comandos en Novato.
- Ilustraciones dibujadas por Claude como SVG imitando OriginOS en español (no capturas reales), mismo estilo oscuro que `profiles/vivo-originos7/illustrations/*.svg`.
- Serde de enums con datos: `#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]`, como el resto del núcleo.
- `shell_write` sigue siendo `pub(crate)`; ninguna orden de escritura llega a `adb` sin pasar por `WriteCommand::validate`.
- No tocar el `h1.logo` de `ui/src/components/Sidebar.tsx` ni `src-tauri/icons/*` (los cambia la PR 3 del logo).

## Review Focus

1. **El Vivo pide confirmar cada `adb install` en pantalla y nadie toca:** la orden tarda hasta el límite; se espera que esa app quede «Sin confirmar en el móvil», se siga con la siguiente y la app no se congele. Prueba en la Tarea 6.
2. **«Restaurar todo» con Gboard puesto por Globbie:** si se quita o desactiva Gboard antes de devolver el teclado original, el móvil se queda sin teclado. Se espera: teclado original activado y predeterminado primero, Gboard desactivado después. Prueba en la Tarea 3.
3. **Repetir un paso (volver atrás y aplicar otra vez):** el segundo intento no puede pisar el valor original anotado (AppOps leído en vivo, ajustes); restaurar debe volver al de la primera vez. Prueba en la Tarea 2.
4. **GitHub devuelve un límite de peticiones (403), una página HTML, un asset de 2 KB o ningún asset que encaje:** esa app se salta con su motivo y las demás siguen. Prueba en la Tarea 5.
5. **Se desconecta el móvil a mitad del paso 5 o 7:** el ajuste queda `Pending` en el historial, la app vuelve a «Conectar» y «Restaurar» lo termina después. Prueba en la Tarea 2.

---

## Decisiones de Claude para este hito (corregibles por Detri)

- **D1 Teclado (regla 5):** el paso 4 ofrece poner como predeterminado el Gboard oficial o cualquier Gboard ya instalado cuyo paquete termine en `com.google.android.inputmethod.latin` (el modificado de Detri). En Novato, si hay Gboard oficial, se pone ese; si no, se pregunta. El verificador de la limpieza sigue aceptando cualquier teclado predeterminado utilizable (como en el hito 2).
- **D2 AppOps:** la copia de seguridad no guarda AppOps, así que el valor original se lee del móvil justo antes del primer cambio de ese par (paquete, operación) y se anota en el historial; una segunda pasada reutiliza el de la primera.
- **D3 Doze:** solo se añade (`+pkg`); al restaurar se quita (`-pkg`) solo si no estaba en la lista de la copia original.
- **D4 Abrir Play Store o una pantalla de Ajustes** no cambia nada en el móvil: se registra en la consola pero no en el historial.
- **D5 Capa 3 de la limpieza:** un paquete de los Tier 1 a 3 que acabó «Protegido por el sistema» recibe `RUN_IN_BACKGROUND ignore` y `RUN_ANY_IN_BACKGROUND ignore` como ajustes restaurables. Nunca a un intocable.
- **D6 Samsung:** el paso 5 sigue «No hace falta»; los pasos 4 y 7 funcionan con su catálogo; el paso 8 queda «No hace falta» si el perfil no lista guías.
- **D7 Descargas:** se guardan en `work/apks/<id>/<tag>/` y se reutilizan si la versión publicada no cambió. Sin token de GitHub (60 consultas por hora bastan para 15 repos).
- **D8 Puerta del paso 4:** InstallerX Revived y Shevery instalados (en el Vivo de Detri ya lo están), Gboard predeterminado si se eligió en este paso y ningún fallo de instalación de prioridad 1 sin explicar.
- **D9 Apps de `/data/preload` (Tarea 15):** prueba real del 14 dic: OriginOS 7 rechaza `pm uninstall` desde ADB (`DELETE_FAILED_INTERNAL_ERROR`, con o sin `--user 0`), pero `am start -a android.intent.action.DELETE -d package:<pkg>` abre la ventana de desinstalar y, al aceptarla, la app se va. Si el usuario no acepta (salta o pasan 60 s), la app se vuelve a desactivar para que no quede activa. Vale para todos los niveles, también Novato, porque solo pide pulsar «Aceptar».

---

## Archivos

| Archivo | Responsabilidad |
| :--- | :--- |
| `crates/globbie-core/src/adb/write.rs` | Órdenes de escritura cerradas, su `argv` y su validación |
| `crates/globbie-core/src/adb/guard.rs` | Lecturas nuevas: `cmd appops get`, `ime list -a -s` |
| `crates/globbie-core/src/adb/mod.rs` | `Adb::install` (host) |
| `crates/globbie-core/src/tweaks.rs` (nuevo) | Tipo `Tweak`, lectura de su estado, aplicar en lotes con historial |
| `crates/globbie-core/src/journal.rs` | Líneas `Tweak` e `Install` |
| `crates/globbie-core/src/restore.rs` | Restaurar ajustes y, si se pide, apps instaladas |
| `crates/globbie-core/src/safety.rs` | `precheck_tweak`, regla del congelado de appfilter |
| `crates/globbie-core/src/profiles/mod.rs` | `vivo_appfilter_freeze`, `phone_settings_guides`, diapositivas con `open`/`check`/`wait_minutes` |
| `crates/globbie-core/src/catalog.rs` (nuevo) | Catálogo de apps tipado a partir de `profile.apps` |
| `crates/globbie-core/src/downloads.rs` (nuevo) | GitHub Releases: elegir asset, descargar, verificar |
| `crates/globbie-core/src/install_apps.rs` (nuevo) | Paso 4: plan, instalar, Google, teclado, puerta |
| `crates/globbie-core/src/bypass.rs` (nuevo) | Paso 5: plan, aplicar, puerta |
| `crates/globbie-core/src/notifications.rs` (nuevo) | Paso 7 y capa 3 de la limpieza |
| `crates/globbie-core/src/progress.rs` (nuevo) | `progress.json` por móvil, guías confirmadas, comprobaciones |
| `crates/globbie-core/src/report.rs` | Informe con ajustes y estado de los pasos |
| `profiles/vivo-originos7/guides/*.json`, `illustrations/*.svg` | Guías de los pasos 4 y 8 |
| `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | Órdenes Tauri nuevas |
| `ui/src/steps/InstallApps.tsx`, `InstallerBypass.tsx`, `Notifications.tsx`, `PhoneSettings.tsx` (nuevos) | Pantallas |
| `ui/src/guides/SlideViewer.tsx`, `ui/src/state/store.ts`, `ui/src/App.tsx`, `ui/src/api.ts`, `ui/src/components/Sidebar.tsx`, `ui/src/history/History.tsx`, `ui/src/i18n/es.json` | Integración |
| `docs/pruebas/hito3-vivo.md` (nuevo), spec y `profiles/README.md` | Guía de prueba y decisiones |

---

### Task 1: Órdenes de escritura y lecturas nuevas

**Files:**
- Modify: `crates/globbie-core/src/adb/write.rs`, `crates/globbie-core/src/adb/guard.rs`, `crates/globbie-core/src/adb/mod.rs`, y los llamadores de `WriteCommand::package()` (`debloat.rs`, `restore.rs`)
- Test: tests de esos módulos

**Interfaces:**
- Produces (en `adb/write.rs`, reexportado en `adb`):
  ```rust
  pub enum AppOp { RunInBackground, RunAnyInBackground, WakeLock }        // "RUN_IN_BACKGROUND", ...
  pub enum AppOpMode { Allow, Ignore, Deny, Default }                      // "allow", ...
  impl AppOp { pub fn as_str(&self) -> &'static str; pub fn parse(s: &str) -> Option<AppOp> }
  impl AppOpMode { pub fn as_str(&self) -> &'static str; pub fn parse(s: &str) -> Option<AppOpMode> }
  pub enum WriteCommand {
      Uninstall { package }, Disable { package }, Enable { package }, InstallExisting { package },
      UninstallApp { package },                                   // pm uninstall --user 0 <pkg>
      SettingsPut { namespace: Namespace, key: String, value: String },
      SettingsDelete { namespace: Namespace, key: String },
      DozeWhitelistAdd { package }, DozeWhitelistRemove { package },
      AppOpsSet { package, op: AppOp, mode: AppOpMode },
      ImeEnable { id: String }, ImeDisable { id: String }, ImeSet { id: String },
      ForceStop { package },
      OpenMarket { package },
      OpenSettings { action: String, package: Option<String> },
  }
  impl WriteCommand {
      pub fn package(&self) -> Option<&str>;     // paquete afectado; ime: el de antes de «/»
      pub fn validate(&self) -> Result<(), String>;
      pub fn argv(&self) -> Vec<String>; pub fn display(&self) -> String;
  }
  ```
  `Adb::shell_write` llama a `validate()` en lugar de `is_package`. Nuevo `pub(crate) fn install(&self, files: &[PathBuf], allow_test: bool) -> Result<CommandOutput, AdbError>` en `adb/mod.rs`, con `INSTALL_TIMEOUT = 300 s`.
- Serde: `WriteCommand` mantiene `tag = "kind"`; `AppOp`/`AppOpMode` en `SCREAMING_SNAKE_CASE`/`lowercase` como sus `as_str`.

- [ ] **Step 1: Tests de `argv` exactos** (`write_commands_have_exact_argv`, ampliado):

```rust
assert_eq!(SettingsPut{namespace: Namespace::Secure, key: "package_verifier_user_consent".into(), value: "-1".into()}.argv(),
           v(&["settings","put","secure","package_verifier_user_consent","-1"]));
assert_eq!(SettingsDelete{namespace: Namespace::Global, key: "k_1".into()}.argv(), v(&["settings","delete","global","k_1"]));
assert_eq!(DozeWhitelistAdd{package: p()}.argv(), v(&["dumpsys","deviceidle","whitelist","+com.a.b"]));
assert_eq!(DozeWhitelistRemove{package: p()}.argv(), v(&["dumpsys","deviceidle","whitelist","-com.a.b"]));
assert_eq!(AppOpsSet{package: p(), op: AppOp::WakeLock, mode: AppOpMode::Allow}.argv(), v(&["cmd","appops","set","com.a.b","WAKE_LOCK","allow"]));
assert_eq!(ImeSet{id: "com.a.b/.Ime".into()}.argv(), v(&["ime","set","com.a.b/.Ime"]));
assert_eq!(ImeEnable{id: "com.a.b/com.a.b.LatinIME".into()}.argv(), v(&["ime","enable","com.a.b/com.a.b.LatinIME"]));
assert_eq!(ForceStop{package: p()}.argv(), v(&["am","force-stop","com.a.b"]));
assert_eq!(OpenMarket{package: p()}.argv(), v(&["am","start","-a","android.intent.action.VIEW","-d","market://details?id=com.a.b"]));
assert_eq!(OpenSettings{action: "android.settings.APPLICATION_DETAILS_SETTINGS".into(), package: Some(p())}.argv(),
           v(&["am","start","-a","android.settings.APPLICATION_DETAILS_SETTINGS","-d","package:com.a.b"]));
assert_eq!(UninstallApp{package: p()}.argv(), v(&["pm","uninstall","--user","0","com.a.b"]));
```

- [ ] **Step 2: Test `write_command_validate_rejects_bad_fields`:** `Err` para paquete `x;reboot`, clave `a b`, valor con `;`, `$`, espacio o más de 200 caracteres, id de teclado sin `/` o con espacio, acción `android.settings.X;reboot` o que no empiece por `android.settings.` o `com.android.settings.`; `Ok` para el valor `-1`, `0`, `com.a.b/.Ime` y `com.android.settings.TTS_SETTINGS`. Reglas: valor `^[A-Za-z0-9_.:/+-]{0,200}$`; id `paquete/clase` con clase `^\.?[A-Za-z0-9_.$]+$`; acción `^(android\.settings|com\.android\.settings)\.[A-Z0-9_]+$`.
- [ ] **Step 3: Test del guardián:** `is_read_only_shell` acepta `["cmd","appops","get","com.a.b","WAKE_LOCK"]` y `["ime","list","-a","-s"]`; rechaza `["cmd","appops","get","com.a.b","CAMERA"]` (operación fuera de `AppOp`) y `["cmd","appops","set",...]`.
- [ ] **Step 4: Test `install_builds_argv`:** con `FakeRunner`, `install(&[a.apk], false)` → `adb -s S install -r <a.apk>`; con dos archivos y `allow_test = true` → `install-multiple -r -t <a> <b>`; un archivo sin `.apk` o que no existe → `Err(AdbError::WriteBlocked(_))` sin llamar al runner; el timeout usado es 300 s.
- [ ] **Step 5: Run** `cargo test -p globbie-core adb::` — FAIL (variantes no definidas).
- [ ] **Step 6: Implementar** las variantes, `validate`, `package() -> Option<&str>` (ajustar `debloat.rs`/`restore.rs`, que solo usan variantes con paquete), el guardián y `install`.
- [ ] **Step 7: Run** `cargo test -p globbie-core` y `cargo clippy --all-targets -p globbie-core` — todo PASS, sin avisos.
- [ ] **Step 8: Commit** `git commit -m "Órdenes de escritura de ajustes, Doze, AppOps, teclado e instalación"`

---

### Task 2: Ajustes (`Tweak`) con historial y verificador

**Files:**
- Create: `crates/globbie-core/src/tweaks.rs`
- Modify: `crates/globbie-core/src/journal.rs`, `crates/globbie-core/src/safety.rs`, `crates/globbie-core/src/profiles/mod.rs`, `crates/globbie-core/src/lib.rs`, `profiles/vivo-originos7/system_settings_flags.json` (ya trae `vivo_appfilter_freeze`)
- Test: en esos módulos (fixture del Vivo real: `test_support::x500_snapshot`, `vivo_profile`)

**Interfaces:**
- Consumes: `WriteCommand`, `AppOp`, `AppOpMode` (Tarea 1); `debloat::{check_device, check_batch, BATCH_SIZE, StopReason, Progress}`; `safety::{WriteContext, PostCheck, Rejection}`.
- Produces:
  ```rust
  // tweaks.rs
  pub enum Tweak {                                   // serde tag="kind", content="detail"
      Setting { namespace: Namespace, key: String, value: String },
      DozeAllow { package: String },
      AppOp { package: String, op: AppOp, mode: AppOpMode },
      EnableIme { id: String },
      DefaultIme { id: String },
  }
  pub enum TweakState {                              // valor real leído o el original
      Setting(SettingValue), Doze { whitelisted: bool }, AppOp { mode: String },
      Ime { enabled: bool }, DefaultIme { id: Option<String> },
  }
  pub enum TweakResult { Applied, AlreadyDone, Rejected(Rejection), Failed(String) }
  pub struct TweakOutcome { pub results: Vec<(Tweak, TweakResult)>, pub batches: Vec<u64>,
                            pub stopped: Option<StopReason>, pub last_postcheck: Option<PostCheck> }
  impl Tweak { pub fn label_es(&self) -> String; pub fn command(&self) -> WriteCommand;
               pub fn target(&self) -> TweakState; }
  pub fn read_state(adb: &Adb, t: &Tweak) -> Result<TweakState, AdbError>;
  pub fn original_state(t: &Tweak, original: &Snapshot, journal: &Journal) -> Option<TweakState>;
  pub fn apply_tweaks(adb: &Adb, ctx: &WriteContext, journal: &mut Journal, session: &str,
                      step: StepId, tweaks: &[Tweak], progress: &mut dyn FnMut(&Progress))
                      -> io::Result<TweakOutcome>;
  // journal.rs
  pub enum TweakStatus { Pending, Done, Failed { detail: String } }   // tag="kind", content="detail"
  pub struct TweakEntry { pub id: u64, pub batch: u64, pub ts: String, pub session: String,
                          pub step: StepId, pub tweak: Tweak, pub original: TweakState, pub status: TweakStatus }
  pub struct InstallEntry { pub id: u64, pub ts: String, pub session: String, pub package: String,
                            pub source: String, pub version: Option<String> }
  impl Journal { pub fn record_tweak(&mut self, e: &TweakEntry) -> io::Result<()>;
                 pub fn tweaks(&self) -> Vec<TweakEntry>;          // último estado por id
                 pub fn record_install(&mut self, e: &InstallEntry) -> io::Result<()>;
                 pub fn installs(&self) -> Vec<InstallEntry>; }
  // safety.rs
  pub enum Rejection { /* …existentes…, */ SettingNotInProfile, NotInstalled, NotAllowedHere }
  pub fn precheck_tweak(ctx: &WriteContext, t: &Tweak, step: StepId) -> Result<(), Rejection>;
  // profiles/mod.rs
  pub struct FreezeSpec { pub package: String }
  pub struct SettingsFlags { /* …, */ #[serde(default)] pub vivo_appfilter_freeze: Option<FreezeSpec> }
  ```
- Las líneas nuevas del historial son `Line::Tweak(TweakEntry)` y `Line::Install(InstallEntry)`; `id` comparte contador con los cambios de paquetes (`next_id`) y `batch` con sus lotes. Un historial del hito 2 se sigue leyendo igual.

Reglas de `precheck_tweak` (primera que falla gana; las comunes, como en `precheck`: `NoOriginalSnapshot`, `ReadOnlyDevice`):
- `Setting`: `(namespace, key, value)` igual a un `installer_bypass_flags` del perfil (`value == target_value`) y `step == InstallerBypass`; si no, `SettingNotInProfile`.
- `DozeAllow` y `AppOp{mode: Allow}`: el paquete está instalado ahora (`NotInstalled`), no está desactivado, y `step` es `InstallerBypass` o `Notifications` (`NotAllowedHere`).
- `AppOp{mode: Ignore}`: solo `step == Debloat`, paquete con `policy_action` en Tier 1–3 y no intocable (`Untouchable` / `NotInProfile`); `RunInBackground` o `RunAnyInBackground`, nunca `WakeLock` (`NotAllowedHere`).
- `AppOp{mode: Deny | Default}`: siempre `NotAllowedHere` (solo los usa la restauración, que no pasa por aquí).
- `EnableIme`/`DefaultIme`: `step == InstallApps`, paquete del id instalado y terminado en `com.google.android.inputmethod.latin` (`NotAllowedHere`).
- En `precheck` (paquetes): `ChangeRequest{ package == vivo_appfilter_freeze.package, action: Disable }` se acepta aunque no esté en los Tier; `Uninstall` sigue siendo `AppfilterOnlyDisable`.

Algoritmo de `apply_tweaks` (mismo esqueleto que `apply_debloat`): comprobar móvil (`check_device`, serial de la copia), leer `logcat -d -b crash` como base, refrescar `current`; por cada ajuste: `precheck_tweak` → `Rejected`; `read_state` → si ya es `target()`, `AlreadyDone` sin escribir ni anotar; si no, `original = original_state(...)` y, si es `None` (solo AppOps sin anotación previa), el estado leído; anotar `Pending`, mandar `command()`, volver a leer: igual a `target()` → `Done` / `Applied`, si no `Failed`. Lotes de `BATCH_SIZE` con `check_batch` tras cada lote; misma semántica de `DeviceLost`, `RedAlert` y `JournalFailed` que la limpieza.

`original_state`: `Setting` → valor de `original.settings` (o `Absent`); `DozeAllow` → `whitelisted` si alguna línea `user,<pkg>,…` o `system,<pkg>,…` de `original.deviceidle_whitelist` lo nombra; `EnableIme` → `original.ime_enabled` contiene el id; `DefaultIme` → `default_input_method` de la copia; `AppOp` → `original` de la primera `TweakEntry` del historial con el mismo paquete y operación, o `None`.

`read_state`: `settings get` (`null` → `Absent`); `dumpsys deviceidle whitelist`; `cmd appops get <pkg> <OP>` (`"RUN_IN_BACKGROUND: allow; time=…"` → `"allow"`; `"No operations."` → `"default"`); `ime list -s`; `settings get secure default_input_method`.

- [ ] **Step 1: Tests del verificador** en `safety.rs` con `Fixture::x500()`:
  - `tweak_setting_only_profile_flags`: `Setting{Global,"package_verifier_enable","0"}` en `InstallerBypass` → `Ok`; mismo con valor `"2"` → `SettingNotInProfile`; mismo en `Notifications` → `SettingNotInProfile`.
  - `tweak_doze_needs_installed_app`: `DozeAllow{"com.rosan.installer.x.revived"}` en `Notifications` → `Ok`; `DozeAllow{"com.whatsapp"}` → `NotInstalled` (no está con ese nombre en la copia redactada).
  - `tweak_ignore_only_listed_in_debloat`: `AppOp{"com.vivo.epm", RunInBackground, Ignore}` en `Debloat` → `Ok`; mismo para `com.vivo.abe` → `Untouchable`; mismo en `Notifications` → `NotAllowedHere`; `WakeLock` → `NotAllowedHere`.
  - `tweak_ime_only_gboard`: `DefaultIme{"com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService"}` → `NotAllowedHere`.
  - `appfilter_freeze_is_allowed_only_as_disable`: con el perfil real de Vivo, `req("com.vivo.appfilter", Disable)` → `Ok`, `Uninstall` → `AppfilterOnlyDisable`.
- [ ] **Step 2: Tests del historial:** `tweak_and_install_lines_roundtrip` (escribir `Pending` y `Done` del mismo id → `tweaks()` devuelve uno, `Done`; `installs()` devuelve lo anotado; reabrir el archivo da lo mismo) y `hito2_journal_still_reads` (un `journal.jsonl` con solo líneas `change`/`restore`/`alert` abre sin `skipped_lines`).
- [ ] **Step 3: Tests de `apply_tweaks`** con `PhoneSim` ampliado (Tarea 2 añade a `test_support::PhoneSim` respuestas para `settings get/put/delete`, `dumpsys deviceidle whitelist [+-]pkg`, `cmd appops get/set`, `ime list -s`, `ime enable/disable/set`):
  - `applies_setting_and_journals_original`: aplica los 3 flags del perfil de Vivo → 3 `Applied`; `tweaks()[i].original` = `Setting(Absent)` (la copia real dice `null` para los tres); `writes()` en el orden de los flags; un post-check.
  - `already_done_writes_nothing`: si el móvil ya tiene `package_verifier_enable=0` → `AlreadyDone`, ninguna escritura ni línea.
  - `appop_original_is_read_once` (Review Focus 3): primera pasada con el móvil en `default` → original `AppOp{mode:"default"}`; se cambia a mano el móvil a `ignore`; segunda pasada → la nueva entrada lleva `original` `"default"`, no `"ignore"`.
  - `lost_mid_batch_leaves_pending` (Review Focus 5): `lose_after_writes(1)` → `stopped == DeviceLost`, la entrada del segundo ajuste queda `Pending`.
  - `unverified_change_is_failed`: el móvil acepta `settings put` pero devuelve el valor viejo → `Failed`, entrada `Failed`.
- [ ] **Step 4: Run** `cargo test -p globbie-core` — FAIL.
- [ ] **Step 5: Implementar** `tweaks.rs`, líneas del historial, `precheck_tweak`, regla de appfilter y `FreezeSpec` (el JSON de Vivo ya tiene `vivo_appfilter_freeze.package`; Samsung no lo tiene → `None`).
- [ ] **Step 6: Run** `cargo test -p globbie-core`, `cargo clippy --all-targets -p globbie-core` — PASS.
- [ ] **Step 7: Commit** `git commit -m "Ajustes restaurables con historial y verificador"`

---

### Task 3: Restaurar ajustes y apps instaladas

**Files:**
- Modify: `crates/globbie-core/src/restore.rs`, `crates/globbie-core/src/report.rs`
- Test: en esos módulos

**Interfaces:**
- Consumes: `TweakEntry`, `TweakState`, `InstallEntry`, `Journal::{tweaks, installs}` (Tarea 2).
- Produces:
  ```rust
  pub struct RestoreOptions { pub uninstall_installed: bool }      // Default: false
  pub fn restore(adb, profile, original, journal, target: RestoreTarget, opts: RestoreOptions) -> io::Result<RestoreOutcome>;
  pub fn restorable_tweaks(journal: &Journal, target: RestoreTarget) -> Vec<TweakEntry>;
  ```
  `RestoreOutcome.restored`/`failed` incluyen ajustes con `Tweak::label_es()` como nombre. `RestoreTarget::Change(id)` y `Batch(b)` también cubren ajustes. `FinalReport` gana `pub tweaks_failed: Vec<String>` y `pub tweaks_pending: Vec<String>`; un ajuste `Failed`/`Pending` sin restaurar o con restauración fallida impide `PASS_READY_TO_REBOOT` (motivo en español).

Orden de «Restaurar todo»: primero los paquetes (como hoy), después los ajustes en orden de `id` descendente, y por último, si `uninstall_installed`, las apps de `installs()` que no estaban en la copia original (`WriteCommand::UninstallApp`, verificando que desaparecen). Para cada ajuste se vuelve a `original`: `Setting(Absent)` → `SettingsDelete`; `Setting(Value(v))` → `SettingsPut`; `Doze{whitelisted:false}` → `DozeWhitelistRemove`; `AppOp{mode}` → `AppOpsSet` con `AppOpMode::parse(mode)`; `DefaultIme{id: Some(orig)}` → `ImeEnable{orig}` y luego `ImeSet{orig}`; `Ime{enabled:false}` → `ImeDisable`. Si el estado real ya es el original, cuenta como restaurado sin escribir. Lotes de `BATCH_SIZE` con post-check. Nunca `UninstallApp` de un paquete que estaba en la copia original ni de un intocable.

- [ ] **Step 1: Test `restore_all_puts_keyboard_back_before_disabling_gboard`** (Review Focus 2): historial con `EnableIme{gboard}` (id 10) y `DefaultIme{gboard}` (id 11, original `com.vivo.ai.ime.nex/…`); restaurar todo → `writes()` es exactamente, en orden: `ime enable com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService`, `ime set com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService`, `ime disable <gboard>`.
- [ ] **Step 2: Test `restore_setting_absent_deletes`:** `Setting{Secure,"package_verifier_user_consent","-1"}` con original `Absent` → `settings delete secure package_verifier_user_consent`; con original `Value("1")` → `settings put … 1`.
- [ ] **Step 3: Test `restore_doze_keeps_original_entries`:** `DozeAllow{"com.google.android.gms"}` (estaba en la lista original del Vivo) → ninguna escritura, cuenta como restaurado; `DozeAllow{"com.rosan.installer.x.revived"}` → `dumpsys deviceidle whitelist -com.rosan.installer.x.revived`.
- [ ] **Step 4: Test `restore_installed_apps_only_when_asked`:** `installs()` con `com.herrkaizer.solcube` (no está en la copia) y `com.hamondev.shevery` (sí está) → sin opción: ninguna desinstalación; con `uninstall_installed: true`: solo `pm uninstall --user 0 com.herrkaizer.solcube`.
- [ ] **Step 5: Test `report_blocks_pass_on_failed_tweak`:** un ajuste `Failed` sin restaurar → `Verdict::NotReady` con el motivo y `tweaks_failed` con su etiqueta; tras restaurarlo bien → vuelve a depender solo de lo demás.
- [ ] **Step 6: Run** los tests — FAIL; **implementar**; **run** `cargo test -p globbie-core` — PASS.
- [ ] **Step 7: Commit** `git commit -m "Restaurar ajustes y, si se pide, las apps instaladas"`

---

### Task 4: Paso 5 — Quitar el bloqueo del instalador

**Files:**
- Create: `crates/globbie-core/src/bypass.rs`
- Test: `bypass.rs`

**Interfaces:**
- Consumes: `tweaks::apply_tweaks`, `debloat::apply_debloat` (acepta appfilter por la regla de la Tarea 2), `safety::postcheck`.
- Produces:
  ```rust
  pub enum BypassItem { Flag(SettingFlag), Freeze { package: String }, Shield { package: String } }  // serde tag/content
  pub struct BypassPlan { pub items: Vec<(BypassItem, ItemStatus)>, pub needed: bool }
  pub fn plan_bypass(ctx: &WriteContext) -> BypassPlan;
  pub struct BypassOutcome { pub tweaks: TweakOutcome, pub freeze: Option<ApplyOutcome> }
  pub fn apply_bypass(adb: &Adb, ctx: &WriteContext, journal: &mut Journal, session: &str,
                      progress: &mut dyn FnMut(&Progress)) -> io::Result<BypassOutcome>;
  pub struct Gate { pub open: bool, pub reasons: Vec<String> }     // también lo usan las Tareas 6 y 8
  pub fn bypass_gate(adb: &Adb, profile: &Profile, original: &Snapshot) -> Result<Gate, AdbError>;
  ```
  `ItemStatus` es el de `debloat` (`Pending`, `AlreadyDone`…; reutilizar). `needed == false` si el perfil no tiene flags ni `vivo_appfilter_freeze` (Samsung).

Orden de `apply_bypass` (de `plan.md` fase 2): (1) si `com.rosan.installer.x.revived` no está instalado, no se hace nada y se devuelve un `TweakOutcome` vacío con `stopped: None` y la puerta lo explica; (2) los flags como `Tweak::Setting` en `StepId::InstallerBypass`; (3) `WriteCommand::ForceStop{appfilter}` (registrado en consola, no en historial) y `apply_debloat` con `["com.vivo.appfilter"]`; (4) «blindar» InstallerX Revived: `DozeAllow` + `AppOp RunInBackground Allow` + `AppOp RunAnyInBackground Allow`.

`bypass_gate`: `com.vivo.appfilter` en `pm list packages -d`, `pm path com.android.packageinstaller` no vacío y `postcheck(...)` sin problemas; cada fallo es un motivo en español.

- [ ] **Step 1: Tests** con el Vivo real:
  - `plan_bypass_lists_flags_freeze_and_shield`: 3 `Flag` + `Freeze{"com.vivo.appfilter"}` + 3 `Shield` en ese orden; `needed`.
  - `samsung_needs_no_bypass`: con `a57_snapshot()` y el perfil Samsung → `needed == false`, `items` vacío.
  - `apply_bypass_order`: `writes()` empieza por los 3 `settings put`, sigue `am force-stop com.vivo.appfilter`, `pm disable-user --user 0 com.vivo.appfilter`, `dumpsys deviceidle whitelist +com.rosan.installer.x.revived` y los 2 `cmd appops set … allow`; nunca aparece `com.android.packageinstaller` en una escritura.
  - `apply_bypass_needs_installerx`: sin InstallerX en `current` → ninguna escritura y `bypass_gate` da el motivo «Falta InstallerX Revived: instálalo en el paso 4».
  - `gate_closed_if_packageinstaller_missing`: `pm path com.android.packageinstaller` vacío → `open == false`.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** `cargo test -p globbie-core bypass::` — PASS.
- [ ] **Step 3: Commit** `git commit -m "Paso 5: quitar el bloqueo del instalador de Vivo"`

---

### Task 5: Catálogo tipado y descargas de GitHub

**Files:**
- Create: `crates/globbie-core/src/catalog.rs`, `crates/globbie-core/src/downloads.rs`
- Test: en ambos (con `http::FakeHttp`)

**Interfaces:**
- Consumes: `http::Http`, `profile.apps: serde_json::Value`, `settings::Level`.
- Produces:
  ```rust
  // catalog.rs
  pub enum AssetMode { SingleReleaseApk, AllMatchingApks }
  pub struct GithubApp { pub id: String, pub name: String, pub package: String, pub secondary_package: Option<String>,
                         pub github_repo: String, pub asset_mode: AssetMode, pub asset_prefer_regex: String,
                         pub asset_exclude_regex: String, pub priority: u8, pub whitelist_pem: bool }
  pub struct GoogleApp { pub id: String, pub name: String, pub package: String, pub priority: u8, pub whitelist_pem: bool }
  pub struct OptionalApp { pub id: String, pub name: String, pub package: String, pub github_repo: String,
                           pub asset_prefer_regex: Option<String>, pub level_min: Level,
                           pub exclusive_group: Option<String>, pub requires: Option<String>, pub warning: Option<String> }
  pub struct PlayApp { pub package: String, pub role: String }
  pub struct Catalog { pub github: Vec<GithubApp>, pub google: Vec<GoogleApp>, pub optional: Vec<OptionalApp>, pub play_after_gms: Vec<PlayApp> }
  pub fn parse_catalog(apps: &serde_json::Value) -> Result<Catalog, String>;
  // downloads.rs
  pub struct Asset { pub name: String, pub url: String, pub size: u64 }
  pub struct Release { pub tag: String, pub assets: Vec<Asset> }
  pub enum DownloadError { RateLimited, NoRelease(String), NoMatchingAsset, NotAnApk(String), TooSmall(u64), Network(String) }  // message_es()
  pub fn latest_release(http: &dyn Http, repo: &str) -> Result<Release, DownloadError>;
  pub fn pick_assets(release: &Release, prefer: &str, exclude: &str, mode: AssetMode) -> Vec<Asset>;
  pub fn fetch_app(http: &dyn Http, cache: &Path, app_id: &str, repo: &str, prefer: &str, exclude: &str,
                   mode: AssetMode, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<Vec<PathBuf>, DownloadError>;
  ```
  Campos de JSON: `github_core_tools`, `google_apps_apkmirror` (solo se leen `id`, `name`, `package`, `priority`, `whitelist_pem`; `apkmirror_url` se ignora), `optional_apps` (`level_min` `"intermedio"`/`"avanzado"`), `play_store_recommended_post_gms`. `GithubApp.asset_mode` por defecto `SingleReleaseApk`. Samsung usa el mismo formato.

Reglas: `latest_release` pide exactamente `https://api.github.com/repos/<repo>/releases/latest` (`repo` = `^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$`); `Status(403)`/`Status(429)` → `RateLimited`; `Status(404)` → `NoRelease`; JSON sin `assets` → `NoRelease`. `pick_assets`: solo nombres que terminan en `.apk`, que cumplen `prefer` y no `exclude` (sin distinguir mayúsculas); el `url` debe empezar por `https://github.com/<repo>/releases/download/`; `SingleReleaseApk` → el primero tras ordenar prefiriendo nombres con `arm64` y luego `universal`; `AllMatchingApks` → todos. `fetch_app` guarda en `cache/<app_id>/<tag>/<name>`, reutiliza un archivo ya verificado y verifica: primeros 4 bytes `PK\x03\x04` (si no, borra y `NotAnApk`) y tamaño > 100 KB (`TooSmall`).

- [ ] **Step 1: Tests de catálogo:** `parses_vivo_catalog` (13 `github`, 9 `google`, 2 `optional`, 7 `play_after_gms`; MiCTS con `secondary_package == Some("com.parallelc.vistrigger")` y `AllMatchingApks`; CallVault `level_min == Avanzado`, `exclusive_group == Some("call_recording")`) y `parses_samsung_catalog` (sin error).
- [ ] **Step 2: Tests de descargas** (Review Focus 4):
  - `picks_arm64_over_others`: assets `app-x86.apk`, `app-armeabi-v7a.apk`, `app-arm64-v8a.apk`, `app-universal.apk`, `app-debug.apk` con `exclude = "debug|x86|armeabi-v7a"` → `app-arm64-v8a.apk`.
  - `micts_takes_both_apks`: `MiCTS_1.apk`, `VISTrigger_1.apk`, `notes.txt` → los dos APK.
  - `foreign_url_is_ignored`: asset con `url` de otro host → no se elige → `NoMatchingAsset`.
  - `rate_limit_and_html_and_tiny` : 403 → `RateLimited`; cuerpo `<!DOCTYPE html>` de 200 KB → `NotAnApk` y el archivo no queda en caché; ZIP de 2 KB → `TooSmall(2048)`.
  - `reuses_cached_download`: segunda llamada con el mismo `tag` no vuelve a pedir el asset (`FakeHttp::requests()` solo tiene la consulta de la versión).
- [ ] **Step 3: Run** — FAIL; **implementar**; **run** — PASS.
- [ ] **Step 4: Commit** `git commit -m "Catálogo de apps tipado y descargas verificadas de GitHub"`

---

### Task 6: Paso 4 — Instalar apps de GitHub y archivos arrastrados

**Files:**
- Create: `crates/globbie-core/src/install_apps.rs`
- Test: `install_apps.rs`

**Interfaces:**
- Consumes: `Catalog`, `fetch_app` (Tarea 5), `Adb::install` (Tarea 1), `Journal::record_install` (Tarea 2), `bypass::Gate` (Tarea 4).
- Produces:
  ```rust
  pub enum AppSource { Github, Google, Optional, Dropped }
  pub enum AppStatus { Missing, Installed, Disabled }
  pub struct AppRow { pub id: String, pub name: String, pub packages: Vec<String>, pub source: AppSource,
                      pub priority: u8, pub status: AppStatus, pub preselected: bool, pub locked: bool,
                      pub warning: Option<String> }
  pub struct InstallPlan { pub rows: Vec<AppRow>, pub gms_enabled: bool }
  pub fn plan_install(catalog: &Catalog, current: &Snapshot, level: Level) -> InstallPlan;
  pub enum InstallResult { Installed, AlreadyInstalled, NotConfirmedOnPhone, UserRestricted,
                           Download(DownloadError), Failed(String) }   // message_es()
  pub fn install_github(adb: &Adb, http: &dyn Http, cache: &Path, journal: &mut Journal, session: &str,
                        catalog: &Catalog, ids: &[String], progress: &mut dyn FnMut(&InstallProgress))
                        -> io::Result<Vec<(String, InstallResult)>>;
  pub fn install_dropped(adb: &Adb, journal: &mut Journal, session: &str, file: &Path, work: &Path)
                        -> io::Result<(Option<String>, InstallResult)>;     // paquete nuevo detectado
  pub struct InstallProgress { pub id: String, pub phase: String, pub done: usize, pub total: usize, pub bytes: Option<(u64, Option<u64>)> }
  ```

Reglas:
- `plan_install`: filas `Github` y `Optional` (y `Google` en la Tarea 7). `status` por `current.packages` (`Disabled` si está en `disabled`). Novato: `preselected = priority <= 2 && Missing`, `locked = true`; Intermedio/Avanzado: igual de preseleccionadas pero `locked = false`. Opcionales: nunca preseleccionadas; ocultas si `level < level_min`; `warning` = aviso de consentimiento (todas las de `exclusive_group == "call_recording"`) más, si `warning == "fork_flagged_by_upstream"`, el aviso del fork. Seleccionar dos del mismo `exclusive_group` es un error que la orden Tauri rechaza.
- `install_github`: por app, `fetch_app`; luego `adb.install(&files, false)`; salida con `INSTALL_FAILED_TEST_ONLY` → reintento con `allow_test = true`; `INSTALL_FAILED_USER_RESTRICTED` → `UserRestricted`; `Timeout` → `NotConfirmedOnPhone` y se sigue con la siguiente (Review Focus 1); después se comprueba con `pm list packages <pkg>` cada paquete esperado; si está → `Installed` y `record_install{source: "github:<repo>", version: Some(tag)}`. Un fallo de descarga no para las demás. `DeviceLost` sí para (resultado `Failed` para el resto).
- `install_dropped`: `.apk` → `install(&[file])`; `.apkm`/`.apks` → abrir como ZIP, extraer solo entradas `*.apk` de la raíz a `work/dropped/<nombre>/`, `install(&splits)`; ZIP ilegible o cifrado → `Failed("Este archivo no se puede abrir; descárgalo de nuevo")`. El paquete instalado se detecta comparando `pm list packages -3` antes y después; se anota con `source: "archivo"`.

- [ ] **Step 1: Tests** con `FakeHttp` y `PhoneSim` (respuesta de `install` configurable):
  - `novato_preselects_priority_1_and_2_locked`: con el catálogo y la copia del Vivo, filas de Shevery, InstallerX y Canta `Installed`; SolCube `Missing`, `preselected`, `locked`; Pluck (prioridad 3) no preseleccionada; CallVault no aparece en Novato ni en Intermedio y sí en Avanzado con `warning`.
  - `installs_and_journals`: instalar `solcube` → `writes()` contiene `install -r <cache>/solcube/v1/SolCube.apk`; resultado `Installed`; `installs()` tiene `com.herrkaizer.solcube`.
  - `timeout_is_not_confirmed_and_continues` (Review Focus 1): la primera instalación tarda más del límite (`timed_out`), la segunda funciona → `[NotConfirmedOnPhone, Installed]`.
  - `test_only_retries_with_t` y `user_restricted_is_reported`.
  - `download_failure_skips_app`: GitHub 403 para la primera → `Download(RateLimited)`, la segunda se instala.
  - `dropped_apkm_installs_splits`: `.apkm` con `base.apk`, `split_config.arm64_v8a.apk` e `info.json` → `install-multiple -r base.apk split_config.arm64_v8a.apk`; el paquete nuevo de `pm list packages -3` se devuelve y se anota.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** — PASS.
- [ ] **Step 3: Commit** `git commit -m "Paso 4: instalar apps de GitHub y archivos arrastrados"`

---

### Task 7: Paso 4 — Apps de Google, teclado y puerta

**Files:**
- Modify: `crates/globbie-core/src/install_apps.rs`
- Test: `install_apps.rs`

**Interfaces:**
- Consumes: `tweaks::apply_tweaks` con `Tweak::{EnableIme, DefaultIme}` en `StepId::InstallApps`; `WriteCommand::OpenMarket`.
- Produces:
  ```rust
  pub fn open_in_play_store(adb: &Adb, current: &Snapshot, package: &str) -> Result<(), String>;
  pub fn installed_now(adb: &Adb, package: &str) -> Result<bool, AdbError>;
  pub struct KeyboardChoice { pub id: String, pub label: String, pub official: bool, pub is_default: bool }
  pub fn keyboard_choices(adb: &Adb) -> Result<Vec<KeyboardChoice>, AdbError>;     // de `ime list -a -s`
  pub fn set_keyboard(adb: &Adb, ctx: &WriteContext, journal: &mut Journal, session: &str, id: &str,
                      progress: &mut dyn FnMut(&Progress)) -> io::Result<TweakOutcome>;
  pub fn install_gate(adb: &Adb, original: &Snapshot, journal: &Journal, keyboard_chosen: bool) -> Result<Gate, AdbError>;
  ```
- `plan_install` añade filas `Google` (`preselected` si `Missing` y `priority <= 2`) y `InstallPlan.gms_enabled = com.google.android.gms` instalado y no desactivado.

Reglas:
- `open_in_play_store`: `Err("Activa primero «Gestión de servicios básicos de Google»")` si GMS falta o está desactivado (en el Vivo real lo está); `Err("Falta Play Store: instálala desde la V-Appstore")` si `com.android.vending` falta o está desactivada; si no, `shell_write(OpenMarket)` y se registra en consola. El paquete debe ser de una fila `Google` o de `play_after_gms`.
- `keyboard_choices`: solo ids cuyo paquete termina en `com.google.android.inputmethod.latin`; `official` si el paquete es exactamente ese; `is_default` según `default_input_method`.
- `set_keyboard`: `apply_tweaks` con `[EnableIme{id}, DefaultIme{id}]`; después `default_input_method` debe ser `id` (si no, el resultado del segundo es `Failed`).
- `install_gate`: abiertas si `com.rosan.installer.x.revived` y `com.hamondev.shevery` están instalados; si `keyboard_chosen`, el predeterminado es un Gboard; motivos en español por cada falta.

- [ ] **Step 1: Tests:**
  - `gms_disabled_blocks_play_links`: copia real del Vivo → `gms_enabled == false` y `open_in_play_store(.., "com.android.chrome")` → `Err` con el texto exacto; tras marcar GMS como habilitado en el simulador → `Ok` y `writes()` termina en `am start -a android.intent.action.VIEW -d market://details?id=com.android.chrome`.
  - `play_link_only_for_catalog_apps`: `com.example.otra` → `Err`.
  - `keyboard_choices_lists_gboards`: `ime list -a -s` con `com.vivo.ai.ime.nex/…`, `dev.jason.com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME` y `com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME` → dos opciones, la oficial con `official == true`.
  - `set_keyboard_enables_then_sets`: `writes()` = `ime enable <id>`, `ime set <id>`; historial con originales `Ime{enabled:false}` y `DefaultIme{Some("com.vivo.ai.ime.nex/com.vivo.ai.ime.main.IMEService")}`.
  - `gate_open_on_real_vivo`: copia real (ya tiene InstallerX y Shevery), `keyboard_chosen = false` → `open`.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** — PASS.
- [ ] **Step 3: Commit** `git commit -m "Paso 4: apps de Google desde Play Store, teclado y puerta"`

---

### Task 8: Paso 7 — Notificaciones, y capa 3 de la limpieza

**Files:**
- Create: `crates/globbie-core/src/notifications.rs`
- Modify: `crates/globbie-core/src/debloat.rs` (capa 3)
- Test: ambos

**Interfaces:**
- Consumes: `tweaks::apply_tweaks`, `Catalog` (apps con `whitelist_pem`), `SettingsFlags.default_pem_whitelist_candidates`.
- Produces:
  ```rust
  pub struct NotifRow { pub package: String, pub name: Option<String>, pub preselected: bool, pub done: bool }
  pub struct NotifPlan { pub rows: Vec<NotifRow>, pub extra_allowed: bool }
  pub fn plan_notifications(profile: &Profile, catalog: &Catalog, current: &Snapshot, level: Level) -> NotifPlan;
  pub fn notif_tweaks(package: &str) -> [Tweak; 4];       // DozeAllow + 3 AppOp Allow, en el orden de plan.md
  pub fn apply_notifications(adb, ctx, journal, session, packages: &[String], progress) -> io::Result<TweakOutcome>;
  pub struct ManualRules { pub package: String, pub name: Option<String> }
  pub fn manual_rules(journal: &Journal) -> Vec<ManualRules>;  // apps con sus 4 ajustes Done/AlreadyDone, para el paso 8
  pub fn notifications_gate(adb: &Adb, journal: &Journal) -> Result<Gate, AdbError>;
  ```
- `ApplyOutcome` de la limpieza gana `pub layer3: Option<TweakOutcome>`.

Reglas:
- Filas: candidatos del perfil más paquetes de catálogo con `whitelist_pem`, solo si están instalados ahora y no desactivados (el verificador los rechazaría); `preselected = true`. `extra_allowed = level != Novato`: Intermedio/Avanzado pueden añadir cualquier app de terceros instalada (`current.packages.third_party`), que la orden Tauri valida contra esa lista. `done` si los 4 ajustes ya están en su valor.
- `apply_notifications`: `notif_tweaks` de cada paquete, en `StepId::Notifications`.
- Capa 3 en `apply_debloat`: tras terminar los lotes sin parada, los paquetes con `ItemResult::Protected` reciben `AppOp{RunInBackground, Ignore}` y `AppOp{RunAnyInBackground, Ignore}` vía `apply_tweaks` en `StepId::Debloat`; su resultado va a `layer3`. Con parada, no hay capa 3.
- `notifications_gate`: abierta si cada paquete aplicado en el paso tiene sus 4 ajustes en el valor objetivo (leído de nuevo).

- [ ] **Step 1: Tests:**
  - `vivo_candidates_installed_only`: copia real → filas para `com.android.vending`, `com.hamondev.shevery` y `com.rosan.installer.x.revived`; ninguna para `com.google.android.gms` (desactivado de fábrica hasta el paso 4) ni para `com.whatsapp` (en la copia redactada se llama `com.example.userappNNN`); con GMS habilitado en el simulador, aparece.
  - `notif_tweaks_order`: `[DozeAllow, AppOp RunInBackground Allow, AppOp RunAnyInBackground Allow, AppOp WakeLock Allow]`.
  - `apply_and_gate`: aplicar a Shevery → 4 `Applied`, `notifications_gate` abierta; `manual_rules` la incluye.
  - `layer3_on_protected`: el simulador rechaza quitar y desactivar `com.vivo.globalsearch` → `results` dice `Protected` y `layer3` tiene 2 `Applied` con `ignore`; un intocable nunca llega a la capa 3.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** — PASS.
- [ ] **Step 3: Commit** `git commit -m "Paso 7: notificaciones y capa 3 de la limpieza"`

---

### Task 9: Guías con «Abrir», comprobación y espera; progreso por móvil

**Files:**
- Create: `crates/globbie-core/src/progress.rs`
- Modify: `crates/globbie-core/src/profiles/mod.rs`, `profiles/vivo-originos7/profile.json`, `profiles/samsung-oneui/profile.json`
- Test: ambos

**Interfaces:**
- Produces:
  ```rust
  // profiles/mod.rs: campos nuevos de Slide y SlideDto (todos con #[serde(default)])
  pub struct OpenOnPhone { pub action: String, pub package: Option<String> }
  pub enum SlideCheck {                                    // tag="kind", content="detail"
      Setting { namespace: Namespace, key: String, equals: String },
      DefaultImeIsGboard,
      PackageEnabled { package: String },
      PackageInstalled { package: String },
  }
  pub struct Slide { /* …, */ pub open: Option<OpenOnPhone>, pub check: Option<SlideCheck>, pub wait_minutes: Option<u32> }
  pub struct Profile { /* …, */ #[serde(default)] pub phone_settings_guides: Vec<String> }   // de profile.json
  // progress.rs
  pub enum StepMark { Done, Skipped }
  pub struct DeviceProgress { pub steps: BTreeMap<StepId, StepMark>, pub guides_done: BTreeSet<String>,
                              pub keyboard_chosen: bool, pub updated: String }
  pub fn load_progress(store: &SessionStore, serial: &str) -> DeviceProgress;          // vacío si no existe o está dañado
  pub fn save_progress(store: &SessionStore, serial: &str, p: &DeviceProgress) -> io::Result<()>;  // escritura atómica (tmp + rename)
  pub fn run_check(adb: &Adb, c: &SlideCheck) -> Result<bool, AdbError>;
  pub fn open_on_phone(adb: &Adb, o: &OpenOnPhone) -> Result<(), String>;               // WriteCommand::OpenSettings
  impl SessionStore { pub fn progress_path(&self, serial: &str) -> PathBuf }             // sessions/<serial>/progress.json
  ```
- `load_guide` valida `open.action` con la misma regla que `WriteCommand::OpenSettings::validate` y rechaza `wait_minutes` > 60.
- `profile.json` de Vivo: `"phone_settings_guides": ["tts-voz-google", "apps-predeterminadas", "gestos-escritorio", "instalador-seguridad", "entrada-segura", "installerx-shevery", "reglas-notificaciones", "gestos-globales", "launcher"]`. Samsung: `[]`.

- [ ] **Step 1: Tests:**
  - `slide_extras_parse_and_validate`: guía de prueba en un `tempdir` con `open` válido, `check` de cada tipo y `wait_minutes: 30` → se carga; `open.action = "android.settings.X;reboot"` → `ProfileError::Invalid`; `wait_minutes: 90` → `Invalid`.
  - `old_guides_still_load`: `connect-usb` de Vivo y Samsung cargan con `open`, `check` y `wait_minutes` a `None`.
  - `progress_roundtrip_and_damaged_file`: guardar y leer da lo mismo; un `progress.json` con basura → `DeviceProgress::default()`; un serial con `/` se limpia con `sanitize_serial`.
  - `checks_read_the_phone`: `Setting{Secure,"tts_default_synth","com.google.android.tts"}` con el simulador → `true`/`false` según el valor; `DefaultImeIsGboard` con `com.vivo.ai.ime.nex/…` → `false`.
  - `vivo_profile_lists_phone_guides`: `vivo_profile().phone_settings_guides.len() == 9`.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** — PASS (la prueba de que cada guía listada existe llega en la Tarea 10).
- [ ] **Step 3: Commit** `git commit -m "Guías con abrir, comprobar y esperar; progreso por móvil"`

---

### Task 10: Contenido de las guías de Vivo (pasos 4 y 8)

**Files:**
- Create: `profiles/vivo-originos7/guides/{servicios-google,tts-voz-google,apps-predeterminadas,gestos-escritorio,instalador-seguridad,entrada-segura,installerx-shevery,reglas-notificaciones,gestos-globales,launcher}.json` y sus SVG en `profiles/vivo-originos7/illustrations/`
- Modify: `crates/globbie-core/src/profiles/mod.rs` (test)

**Interfaces:**
- Consumes: el formato de la Tarea 9.

Contenido (fuente: `docs/01-manual-ui-steps.md`, secciones indicadas; textos en español para novatos, 2 o 3 frases por diapositiva, rutas de menú exactas de ese documento):

| Guía | Sección de docs/01 | `open` (acción) | `check` | Notas |
| :--- | :--- | :--- | :--- | :--- |
| `servicios-google` | A.2 | `android.settings.SYNC_SETTINGS` | `PackageEnabled{com.google.android.gms}` | Se usa en el paso 4, no en el 8 |
| `tts-voz-google` | B.1 | `com.android.settings.TTS_SETTINGS` | `Setting{Secure, tts_default_synth, com.google.android.tts}` | |
| `apps-predeterminadas` | B.2 | `android.settings.MANAGE_DEFAULT_APPS_SETTINGS` | — | Navegador: el que tenga (Chrome o Iceraven) |
| `gestos-escritorio` | B.3 | — | — | Jovi y Super Pocket |
| `instalador-seguridad` | C.1 | `android.settings.SECURITY_SETTINGS` | — | |
| `entrada-segura` | C.2 | `android.settings.INPUT_METHOD_SETTINGS` | — | |
| `installerx-shevery` | C.3 y D | `android.settings.APPLICATION_DEVELOPMENT_SETTINGS` | — | Emparejar Shevery, Authorizer: Shizuku |
| `reglas-notificaciones` | E | `android.settings.APPLICATION_DETAILS_SETTINGS` (el paquete lo pone la interfaz, por app de `manual_rules`) | — | Las 4 reglas |
| `gestos-globales` | F (vía 1 SolCube; vía 2 en una diapositiva `only_novato: false`) | — | — | |
| `launcher` | G | `android.settings.HOME_SETTINGS` | — | Última diapositiva `wait_minutes: 30` («entre 10 y 30 minutos») |

- Una ilustración por pantalla distinta (unas 18), `viewBox="0 0 360 640"`, tema oscuro como las existentes, textos de OriginOS en español, zona a tocar con `highlight` en %. Sin logotipos ni capturas reales.

- [ ] **Step 1: Test `every_phone_guide_loads`:** para cada id de `phone_settings_guides` de Vivo y para `servicios-google`, `load_guide` funciona, tiene al menos 2 diapositivas, cada `highlight` está dentro de 0–100 y la guía `launcher` termina con `wait_minutes == Some(30)`.
- [ ] **Step 2: Run** — FAIL (faltan archivos).
- [ ] **Step 3: Escribir** las guías y los SVG.
- [ ] **Step 4: Run** `cargo test -p globbie-core profiles::` — PASS. Renderizar 3 ilustraciones con Playwright a PNG (escala 1) y mirarlas: texto legible, nada fuera del marco.
- [ ] **Step 5: Commit** `git commit -m "Guías de Vivo para Google, voz, teclado, instalador, notificaciones, gestos y launcher"`

---

### Task 11: Órdenes Tauri de los pasos 4, 5, 7 y 8

**Files:**
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/state.rs` (si hace falta guardar la elección del teclado), `crates/globbie-core/src/report.rs`
- Test: `src-tauri` (`cargo test -p globbie-app`) y `report.rs`

**Interfaces:**
- Consumes: todo lo anterior. Mismo patrón que `debloat_plan`/`apply_debloat`: `blocking`, `take_write_lock`, `refresh_current`, `profile_of`, `open_journal`, `remember_postcheck`, eventos de progreso.
- Produces (nombres de las órdenes y sus tipos, que usa `ui/src/api.ts`):
  ```rust
  install_plan() -> InstallPlan
  install_apps(ids: Vec<String>) -> Vec<(String, InstallResult)>            // evento "install-progress"
  install_dropped(path: String) -> (Option<String>, InstallResult)
  open_play_store(package: String) -> ()
  package_installed(package: String) -> bool
  keyboard_choices() -> Vec<KeyboardChoice>
  set_keyboard(id: String) -> TweakOutcome                                  // evento "tweak-progress"
  bypass_plan() -> BypassPlan
  apply_bypass() -> BypassOutcome                                           // evento "tweak-progress"
  notifications_plan() -> NotifPlan
  apply_notifications(packages: Vec<String>) -> TweakOutcome                // evento "tweak-progress"
  manual_rules() -> Vec<ManualRules>
  step_gate(step: StepId) -> Gate                                           // install_apps, installer_bypass, notifications, phone_settings
  get_progress() -> DeviceProgress
  mark_step(step: StepId, mark: StepMark) -> DeviceProgress                 // solo si step_gate(step).open (o Skipped si el paso no hace falta)
  confirm_guide(guide_id: String) -> DeviceProgress
  run_slide_check(guide_id: String, slide: usize) -> bool
  open_slide(guide_id: String, slide: usize, package: Option<String>) -> ()
  restore_changes(target, uninstall_installed: bool) -> RestoreOutcome      // parámetro nuevo
  ```
  `HistoryView` gana las filas de ajustes (`TweakEntry` con su etiqueta y si se restauró). La puerta del paso 8 (`phone_settings`) está abierta cuando todas las guías de `phone_settings_guides` están en `guides_done`. `FinalReport` gana `pub steps: BTreeMap<StepId, StepMark>` desde `progress.json`.

Validaciones del lado del PC (además del verificador): `install_apps` solo con ids del plan del nivel guardado y como mucho uno por `exclusive_group`; `apply_notifications` solo con paquetes del plan o, fuera de Novato, de `third_party` actual; `set_keyboard` solo con ids de `keyboard_choices`; `open_slide` solo con guías del perfil y, si la diapositiva pide paquete, uno de `manual_rules`.

- [ ] **Step 1: Tests** (con `FakeRunner`, como los del hito 2 en `src-tauri`): `install_apps_rejects_two_call_recorders`, `novato_cannot_add_extra_notification_apps`, `mark_step_requires_open_gate`, `restore_passes_uninstall_installed_flag`, y en `report.rs` `report_lists_step_marks`.
- [ ] **Step 2: Run** — FAIL; **implementar** y registrar las órdenes en `lib.rs`; **run** `cargo test -p globbie-app` y `cargo test -p globbie-core` — PASS; `cargo clippy --all-targets` limpio.
- [ ] **Step 3: Commit** `git commit -m "Órdenes de la app para los pasos 4, 5, 7 y 8"`

---

### Task 12: Interfaz del paso 4 (Instalar apps)

**Files:**
- Create: `ui/src/steps/InstallApps.tsx`, `ui/src/steps/InstallApps.test.tsx`
- Modify: `ui/src/api.ts`, `ui/src/App.tsx`, `ui/src/i18n/es.json`, `ui/src/state/store.ts`

**Interfaces:**
- Consumes: órdenes de la Tarea 11; `SlideViewer` para la guía `servicios-google`.
- Produces: `store.completeInstallApps()` (marca `install_apps` hecho con `mark_step` y deja activo `installer_bypass`, o `debloat` si el paso 5 es `skipped`). `continueAfterBackup` deja de marcar los pasos 4, 7 y 8 como «Próximamente»: pasa al paso 4.

Pantalla, en este orden:
1. Tarjeta «Herramientas» con las filas `Github` (casillas; en Novato marcadas y bloqueadas; «Ya instalada» para las presentes) y botón «Descargar e instalar». Aviso fijo: «Mira el móvil: puede pedirte que confirmes cada instalación». Progreso por app (descarga en %, instalando, resultado con `message_es`).
2. Tarjeta «Apps opcionales» (Intermedio/Avanzado): grabación de llamadas como radio «Ninguna / ShizuCallRecorder / CallVault (solo Avanzado)», con el aviso de consentimiento y, para CallVault, el del fork, que hay que aceptar.
3. Tarjeta «Apps de Google»: si `gms_enabled` es falso, la guía `servicios-google` y el botón «Ya lo he activado» (vuelve a pedir el plan); si es cierto, una fila por app que falta con «Abrir en Play Store», que tras pulsar comprueba cada 3 s con `package_installed` durante 5 minutos y marca «Instalada».
4. Zona para arrastrar `.apk`/`.apkm`/`.apks` (evento de Tauri de archivos soltados) con el resultado.
5. Tarjeta «Teclado»: opciones de `keyboard_choices`; en Novato, si hay oficial, se aplica al pulsar «Poner Gboard»; con el modificado se muestra «Gboard (otra versión)».
6. «Continuar», habilitado cuando `step_gate("install_apps").open`; si no, los motivos.

- [ ] **Step 1: Tests (Vitest, `invoke` simulado como en `Debloat.test.tsx`):** `novato_rows_are_locked`, `gms_off_shows_google_guide`, `play_store_button_polls_until_installed` (con temporizadores falsos), `callvault_requires_warning_ack`, `continue_disabled_until_gate_open`.
- [ ] **Step 2: Run** `npm --prefix ui test -- --run InstallApps` — FAIL; **implementar**; **run** `npm --prefix ui test -- --run` y `npm --prefix ui run build` — PASS.
- [ ] **Step 3: Commit** `git commit -m "Pantalla del paso 4: instalar apps"`

---

### Task 13: Interfaz de los pasos 5 y 7

**Files:**
- Create: `ui/src/steps/InstallerBypass.tsx`, `ui/src/steps/Notifications.tsx` y sus `.test.tsx`
- Modify: `ui/src/api.ts`, `ui/src/App.tsx`, `ui/src/i18n/es.json`, `ui/src/state/store.ts`, `ui/src/history/History.tsx`, `ui/src/steps/Debloat.tsx` (capa 3 en el resultado)

**Interfaces:**
- Consumes: `bypass_plan`, `apply_bypass`, `notifications_plan`, `apply_notifications`, `manual_rules`, `step_gate`, `mark_step`; `RedAlertPanel` y `LostPanel` existentes, `lastStop` del store.
- Produces: `store.completeInstallerBypass()` (→ `debloat`), `store.completeDebloat()` pasa a `notifications` en lugar de `report`, `store.completeNotifications()` (→ `phone_settings`, o `report` si el paso 8 es `skipped`).

Pantallas con el mismo patrón «Revisar cambios» del paso 6: cada fila dice «Qué hace» en lenguaje llano; desde Intermedio, la orden exacta y cómo se deshace (la de restaurar). Paso 5: tres ajustes, congelar `com.vivo.appfilter`, blindar InstallerX; si falta InstallerX, mensaje y botón «Volver al paso 4». Paso 7: lista con casillas (preseleccionadas), «Añadir otra app» desde Intermedio (selector de apps de terceros), y al terminar la lista de apps para las 4 reglas manuales que se llevará al paso 8. Paradas: alerta roja y móvil perdido igual que en la limpieza. Historial: las filas de ajustes con su etiqueta y «Deshacer»; «Restaurar todo» con la casilla «Desinstalar también las apps que instaló Globbie».

- [ ] **Step 1: Tests:** `bypass_shows_rows_and_commands_by_level` (Novato sin órdenes, Intermedio con `adb shell settings put global package_verifier_enable 0`), `bypass_without_installerx_points_to_step4`, `bypass_red_alert_shows_panel`, `notifications_novato_cannot_add`, `notifications_lists_manual_rules_after_apply`, `history_shows_tweaks_and_uninstall_checkbox`, `debloat_shows_layer3_result`.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** `npm --prefix ui test -- --run` y build — PASS.
- [ ] **Step 3: Commit** `git commit -m "Pantallas de los pasos 5 y 7 e historial con ajustes"`

---

### Task 14: Interfaz del paso 8, reanudar y barra lateral

**Files:**
- Create: `ui/src/steps/PhoneSettings.tsx`, `ui/src/steps/PhoneSettings.test.tsx`
- Modify: `ui/src/guides/SlideViewer.tsx` (+ test), `ui/src/state/store.ts` (+ test), `ui/src/App.tsx`, `ui/src/components/Sidebar.tsx` (solo estados de los pasos; no el `h1.logo`), `ui/src/steps/Backup.tsx`, `ui/src/steps/Report.tsx`, `ui/src/i18n/es.json`

**Interfaces:**
- Consumes: `get_progress`, `confirm_guide`, `run_slide_check`, `open_slide`, `manual_rules`, `step_gate`, `mark_step`; `GuideDto` con `open`, `check`, `wait_minutes`.
- Produces: `store.applyProgress(p: DeviceProgress)` que pone `done`/`skipped` en los pasos guardados y deja activo el primero sin marcar (tras la copia); se llama al terminar la copia de seguridad de un móvil que ya tiene `progress.json`.

`SlideViewer`: botón «Abrir en el móvil» si la diapositiva tiene `open`; botón «Comprobar» si tiene `check` (verde «Hecho» si `true`; si `false`, «Todavía no: revisa el paso»); cuenta atrás `mm:ss` si tiene `wait_minutes`, con «Saltar espera» solo en Avanzado. Paso 8: lista de las guías de `phone_settings_guides` con su estado; cada una se abre en el visor y termina con «Hecho» (`confirm_guide`); la guía `reglas-notificaciones` se repite por cada app de `manual_rules`, pasando el paquete a `open_slide`. «Continuar al informe» cuando la puerta está abierta. El informe muestra los pasos marcados.

- [ ] **Step 1: Tests:** `slide_open_and_check_buttons`, `countdown_runs_and_skip_only_avanzado` (temporizadores falsos), `phone_settings_requires_all_guides`, `rules_guide_repeats_per_app`, `resume_marks_steps_from_progress` (store: con `steps: {install_apps: done, installer_bypass: done}` el activo es `debloat`), `sidebar_shows_steps_4_to_8_enabled`.
- [ ] **Step 2: Run** — FAIL; **implementar**; **run** `npm --prefix ui test -- --run`, `npm --prefix ui run build`, `cargo test --workspace` — PASS.
- [ ] **Step 3: Commit** `git commit -m "Paso 8 con guías comprobables, reanudar por móvil y barra lateral"`

---

### Task 15: Desinstalar en el móvil las apps de `/data/preload`

**Files:**
- Modify: `crates/globbie-core/src/adb/write.rs`, `crates/globbie-core/src/safety.rs`, `crates/globbie-core/src/debloat.rs`, `crates/globbie-core/src/restore.rs`, `crates/globbie-core/src/report.rs`, `profiles/vivo-originos7/packages_debloat_vivo_cn.json` (las 44 entradas con la nota de `/data/preload` ganan `"policy": "UNINSTALL_ON_PHONE"`), `profiles/README.md`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `ui/src/api.ts`, `ui/src/steps/Debloat.tsx`, `ui/src/i18n/es.json`
- Test: los de esos módulos, `ui/src/steps/Debloat.test.tsx`

**Interfaces:**
- Consumes: `WriteCommand` y `validate()` (Tarea 1), `apply_debloat` y `postcheck` (hito 2), `Journal`.
- Produces:
  ```rust
  // adb/write.rs
  WriteCommand::UninstallPrompt { package }   // am start -a android.intent.action.DELETE -d package:<pkg>
  // safety.rs
  pub enum Action { Uninstall, Disable, UninstallOnPhone }   // policy "UNINSTALL_ON_PHONE"
  // debloat.rs
  pub enum ItemResult { ..., WaitingOnPhone, UninstalledOnPhone, SkippedOnPhone }
  pub enum PromptState { Gone, StillInstalled }
  pub fn start_phone_uninstall(adb, ctx, journal, session, package: &str) -> Result<(), DebloatError>;
  pub fn poll_phone_uninstall(adb, package: &str) -> Result<PromptState, AdbError>;   // pm list packages <pkg>
  pub fn finish_phone_uninstall(adb, ctx, journal, package: &str, gave_up: bool) -> Result<ItemResult, DebloatError>;
  ```
  Órdenes Tauri `phone_uninstall_start(package)`, `phone_uninstall_poll(package)`, `phone_uninstall_finish(package, gave_up)`.

Reglas:
- `apply_debloat` no toca los `UninstallOnPhone`: los deja en `results` como `WaitingOnPhone` y la pantalla los ofrece después de los lotes (y de la capa 3), en un bloque «Desinstalar en el móvil (N apps)» con «Empezar», solo si no hubo parada.
- `start_phone_uninstall`: `precheck` con `Action::UninstallOnPhone` (mismas reglas que `Uninstall`: intocables, navegador, teclado); anota en el historial `ChangeEntry{action: UninstallOnPhone, status: Pending}`; si está desactivada, `Enable` primero; luego `UninstallPrompt`.
- La pantalla muestra «Pulsa «Aceptar» en el móvil para desinstalar <nombre>» con «Ya lo he aceptado» y «Saltar esta app», y sondea `poll_phone_uninstall` cada 2 s hasta 60 s. `Gone` → `finish(gave_up=false)` → `Done`/`UninstalledOnPhone`. Saltar o 60 s sin cambio → `finish(gave_up=true)` → `Disable` otra vez → `SkippedOnPhone` (historial `Done` con `fallback: true`).
- Tras la última app de la tanda: `postcheck` como tras un lote; alerta roja = parar igual que en la limpieza.
- Restaurar un `UninstallOnPhone`: `install-existing`; si falla, `restore_failed` con el texto «Hay que volver a instalarla desde una tienda (V-Appstore o Play Store)».
- Informe: cuenta aparte «Desinstaladas en el móvil».

- [ ] **Step 1: Tests del núcleo:**
  - `uninstall_prompt_argv`: `UninstallPrompt{package: p()}.argv()` == `["am","start","-a","android.intent.action.DELETE","-d","package:com.a.b"]`; `validate` rechaza `x;reboot`.
  - `policy_uninstall_on_phone`: `policy_action(vivo, "com.taobao.taobao")` == `Some((2, UninstallOnPhone))`; `precheck` con `Uninstall` → `WrongAction`; con `UninstallOnPhone` → `Ok`; para `com.vivo.pem` → `Untouchable`.
  - `apply_leaves_preload_waiting`: con la copia real del x500, `apply_debloat` sobre `com.vivo.epm` y `com.taobao.taobao` → epm sigue el camino de siempre y taobao queda `WaitingOnPhone` sin ninguna orden al móvil.
  - `phone_uninstall_accepted`: `PhoneSim` con taobao desactivada → `start` manda `pm enable --user 0` y luego `am start ... DELETE`; el simulador quita el paquete; `poll` → `Gone`; `finish(false)` → `UninstalledOnPhone` e historial `Done`.
  - `phone_uninstall_skipped`: igual pero el paquete sigue → `finish(true)` manda `pm disable-user --user 0` → `SkippedOnPhone`.
  - `restore_phone_uninstall_needs_store`: el simulador rechaza `install-existing` → `restore_failed` con el texto de la tienda.
- [ ] **Step 2: Run** `cargo test -p globbie-core` — FAIL; **implementar**; **run** — PASS, y `cargo clippy --all-targets` sin avisos.
- [ ] **Step 3: Tests de interfaz** (`Debloat.test.tsx`): tras aplicar con 2 apps `waiting_on_phone`, sale el bloque con «Empezar»; al empezar se ve el texto de «Aceptar» con el nombre de la primera; `poll` devuelve `gone` → pasa a la segunda; «Saltar esta app» llama a `phone_uninstall_finish(pkg, true)`; al acabar, resumen «1 desinstalada en el móvil, 1 desactivada».
- [ ] **Step 4: Run** `npx vitest run` y `npx tsc --noEmit` — FAIL; **implementar** las órdenes Tauri, `api.ts`, la pantalla y los textos; **run** — PASS.
- [ ] **Step 5: Commit** `git commit -m "Desinstalar en el móvil, con confirmación, las apps chinas de /data/preload"`

---

### Task 16: Guía de prueba con el Vivo y documentación

**Files:**
- Create: `docs/pruebas/hito3-vivo.md`
- Modify: `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` (sección «Decisiones de Claude del hito 3 (corregibles)» con D1–D9 y la reclasificación del perfil de Vivo del 14 de diciembre), `profiles/README.md` (tabla de acciones: ajustes, Doze, AppOps, teclado e instalar, con su forma de deshacer), `README.md` solo si lista los pasos disponibles.

Guía de prueba para Detri, en español llano, con el mismo formato que `docs/pruebas/hito2-limpieza-a57.md`: antes de empezar (instalador del CI, cable, cargar el móvil, nivel Intermedio recomendado), luego paso a paso 3 → 4 → 5 → 6 → 7 → 8 → 9 con qué debe ver en cada pantalla y qué hacer en el móvil (activar los servicios básicos de Google, confirmar instalaciones), una prueba de «Restaurar el último lote» tras el paso 5 y volver a aplicar, qué hacer si sale la alerta roja (no reiniciar, restaurar), y qué mandar de vuelta (ZIP de registros desde «Exportar»). Incluye el bloque «Desinstalar en el móvil» del paso 6 (pulsar «Aceptar» en cada ventana) y la prueba de restaurar primero una sola app china preinstalada (`/data/preload`) desinstalada, antes del lote completo, y qué hacer si no vuelve (instalarla desde la V-Appstore).

- [ ] **Step 1: Escribir** los documentos.
- [ ] **Step 2: Comprobar** que cada nombre de botón citado existe en `ui/src/i18n/es.json` (`grep`) y que las rutas de menú coinciden con las guías de la Tarea 10.
- [ ] **Step 3: Commit** `git commit -m "Guía de prueba del hito 3 con el Vivo y decisiones en el diseño"`
