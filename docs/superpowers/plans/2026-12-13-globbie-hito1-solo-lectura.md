# Globbie · Hito 1: preparar el PC, conectar el móvil y copia de solo lectura

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** una app de Windows instalable que lleva al usuario por los pasos 1 a 3 del asistente (preparar el PC, conectar el móvil, copia de seguridad) sin escribir nada en el móvil, y exporta la copia para revisar las listas con datos reales.

**Architecture:** workspace de Cargo con un núcleo en Rust sin dependencias de Tauri (`crates/globbie-core`, todo lo que se prueba), una capa fina de Tauri 2 (`src-tauri`, comandos y eventos) y la interfaz en React + TypeScript (`ui/`). Todo acceso a procesos pasa por `CommandRunner` y toda llamada a red por `Http`, para sustituirlos por falsos en las pruebas. En este hito el núcleo **no tiene ninguna forma de escribir en el móvil**: el acceso a `adb shell` solo existe a través de una lista de órdenes de lectura.

**Tech Stack:** Rust estable (edición 2021), Tauri 2, React + TypeScript + Vite, zustand, Vitest + Testing Library, crates `serde`, `serde_json`, `thiserror`, `time`, `roxmltree`, `sha1`, `sha2`, `hex`, `zip`, `reqwest` (blocking + rustls), `regex`, `tempfile` (dev).

**Spec:** `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md`

**Hitos siguientes (planes aparte, no en este):** 2) conexión inalámbrica por QR, detección de "Windows ve el móvil pero adb no" y Google USB Driver; 3) verificador, historial, restaurar y reanudar donde se dejó; 4) instalar apps (incluida la grabación de llamadas opcional); 5) instalador, limpieza y notificaciones; 6) guías del paso 8, informe final y comprobación tras OTA. El hito 2 empieza ajustando `profile.json` con la copia real que salga de este. Las pruebas de interfaz con Playwright de la sección 10 del diseño llegan con el flujo completo; en este hito la interfaz se prueba con Vitest.

## Global Constraints

- Windows 10 (22H2) y Windows 11; instalador NSIS **por usuario**, sin permisos de administrador (`installMode: "currentUser"`).
- Datos de la app en `%LOCALAPPDATA%\Globbie\` (platform-tools en `platform-tools\`, registros en `sessions\<serial>\<YYYYMMDD-HHMMSS>\`).
- Platform-tools solo de servidores de Google: índice `https://dl.google.com/android/repository/repository2-3.xml` (respaldo `repository2-1.xml`), base de descarga `https://dl.google.com/android/repository/`, enlace fijo de respaldo `https://dl.google.com/android/repository/platform-tools-latest-windows.zip`.
- Antes de descargar, el usuario acepta el *Android Software Development Kit License Agreement*; se guarda el SHA-256 del texto aceptado.
- El adb de Android Studio (`%LOCALAPPDATA%\Android\Sdk\platform-tools`) **nunca se modifica**.
- **Cero escrituras en el móvil en este hito.** Solo las órdenes de la lista de `guard.rs` (Tarea 3).
- Textos de la interfaz en español, todos en `ui/src/i18n/es.json`; nada de texto fijo en los componentes.
- Ilustraciones propias en SVG; de Prune (GPL-3) solo ideas, ningún código ni recurso.
- Tema: fondo `#0D1117`, superficie `#151A22`, acento `#3DDC97`, ámbar `#F0B45B`; fuentes Inter, Space Grotesk, JetBrains Mono (consola).
- Niveles: `novato` (por defecto, sin consola), `intermedio` (consola plegada), `avanzado` (consola abierta).
- Mensajes de commit en español, en imperativo.

## Review Focus

1. **Un adb antiguo en el `PATH` con su servidor en marcha** (p. ej. el de un tutorial viejo): Globbie debe detenerlo y usar el suyo; si no, los dos servidores se pisan y el móvil "aparece y desaparece". Prueba en Tarea 6.
2. **Dos dispositivos a la vez** (otro móvil, un emulador o el mismo móvil por USB y por Wi-Fi): el paso 2 no deja seguir y explica que hay que dejar uno. Prueba en Tarea 7.
3. **El móvil se desconecta o vuelve a `unauthorized` a mitad de la copia:** no se guarda una copia a medias como buena. Prueba en Tarea 9.
4. **La descarga devuelve una página HTML** (portal cautivo, proxy) **o se corta:** no se instala nada y la copia anterior sigue funcionando. Prueba en Tarea 6.
5. **Carpeta de usuario con espacios y acentos** (`C:\Users\José Pérez\AppData\Local`): registros, descarga e instalación funcionan igual. Pruebas en Tareas 2 y 6.

---

## Estructura de archivos

```
Cargo.toml                         workspace: crates/globbie-core, src-tauri
crates/globbie-core/
  src/lib.rs                       reexporta módulos
  src/runner.rs                    CommandRunner, CommandOutput, RealRunner, FakeRunner, LoggingRunner
  src/session.rs                   SessionStore, SessionDir, CommandRecord, CommandSink, StepId
  src/settings.rs                  AppSettings, Level
  src/http.rs                      Http, HttpError, ReqwestHttp, FakeHttp
  src/adb/mod.rs                   Adb, AdbError
  src/adb/guard.rs                 is_read_only_shell
  src/adb/parse.rs                 AdbVersion, parse_adb_version, DeviceEntry, DeviceState, Transport, parse_devices, parse_getprop, parse_package_list
  src/toolchain/mod.rs             ToolchainState, evaluate, update_target, stop_foreign_servers
  src/toolchain/discover.rs        AdbSource, AdbCandidate, DiscoverEnv, discover
  src/toolchain/index.rs           SdkIndex, PlatformToolsRelease, Checksum, parse_repository_xml, fetch_index
  src/toolchain/install.rs         install_platform_tools, InstallError
  src/device.rs                    ConnectionState, connection_state
  src/profiles/mod.rs              Profile y tipos de listas, load_profiles, match_profile, MatchResult
  src/profiles/validate.rs         validate_profile, ProfileIssue
  src/snapshot.rs                  Snapshot y tipos, capture_snapshot, save_snapshot
  tests/fixtures/                  salidas grabadas (adb, getprop, XML del SDK, zips)
profiles/
  _common/untouchable.json         intocables genéricos de Android y Google
  vivo-originos7/profile.json
  vivo-originos7/{packages_blacklist_untouchable,packages_debloat_vivo_cn,system_settings_flags,apps_catalog}.json
  vivo-originos7/guides/connect-usb.json
  vivo-originos7/illustrations/*.svg
src-tauri/                         Tauri 2: main.rs, lib.rs, commands.rs, tauri.conf.json, capabilities/
ui/                                Vite + React + TS
  src/api.ts                       envoltorio tipado de invoke/listen
  src/state/store.ts               zustand
  src/i18n/es.json, src/i18n/t.ts
  src/theme.css
  src/components/{Sidebar,Console,LevelPicker}.tsx
  src/guides/{types.ts,SlideViewer.tsx}
  src/steps/{PreparePc,ConnectPhone,Backup}.tsx
.github/workflows/ci.yml
docs/pruebas/hito1-solo-lectura.md
```

---

### Task 1: Estructura base del repositorio

**Files:**
- Create: `Cargo.toml`, `crates/globbie-core/Cargo.toml`, `crates/globbie-core/src/lib.rs`, `src-tauri/` (proyecto Tauri 2 mínimo), `ui/` (Vite + React + TS + Vitest), `.github/workflows/ci.yml`, `.gitignore`
- Test: `crates/globbie-core/src/lib.rs` (prueba de humo), `ui/src/App.test.tsx`

**Interfaces:**
- Produces: `globbie_core::VERSION: &str` (= `env!("CARGO_PKG_VERSION")`); crate de app `globbie-app` que depende de `globbie-core`; `ui/` con scripts `dev`, `build`, `test` (`vitest run`), `tauri`.

- [ ] **Step 1: Prueba de humo del núcleo y de la interfaz**

```rust
#[test]
fn version_is_set() { assert!(!globbie_core::VERSION.is_empty()); }
```
```tsx
test("muestra el nombre de la app", () => {
  render(<App />);
  expect(screen.getByText("Globbie")).toBeInTheDocument();
});
```

- [ ] **Step 2: Comprobar que fallan** — `cargo test -p globbie-core` y `npm --prefix ui test`: fallan por no existir.

- [ ] **Step 3: Crear la estructura**

Workspace con `resolver = "2"`. `tauri.conf.json`: `productName` "Globbie", `version` "0.1.0", `identifier` "app.globbie.desktop", ventana 1280×800 mínima 1100×720, `frontendDist` `../ui/dist`, `devUrl` `http://localhost:5173`, `bundle.targets` `["nsis"]`, `bundle.windows.nsis.installMode` `"currentUser"`, `bundle.resources` `{"../profiles/": "profiles/"}`. Plugin `tauri-plugin-dialog` (para guardar el zip de exportación). `App.tsx` muestra "Globbie". Versiones: la última estable de cada dependencia al crear la tarea, fijadas por los lockfiles.

CI (`ci.yml`, en `push` a `claude/**`, `pull_request` y `workflow_dispatch`):
- `core-linux` (ubuntu-latest): `cargo test -p globbie-core`; `npm ci && npm test` en `ui/`.
- `windows` (windows-latest): Rust estable, Node 22, `cargo test -p globbie-core`, `cargo test -p globbie-core -- --ignored live_`, `npm ci`, `npm run tauri build`, subir `src-tauri/target/release/bundle/nsis/*.exe` como artefacto `Globbie-instalador`.

El crate `globbie-app` necesita webkit en Linux; en local solo se comprueba `globbie-core` y `ui/`. La compilación de Tauri la valida el job de Windows.

- [ ] **Step 4: Comprobar** — `cargo test -p globbie-core` PASS; `npm --prefix ui test` PASS; `npm --prefix ui run build` sin errores.

- [ ] **Step 5: Commit** — `git commit -m "Crear la estructura base: núcleo, app Tauri, interfaz y CI"`

---

### Task 2: Ejecutor de procesos, registros de sesión y ajustes

**Files:**
- Create: `crates/globbie-core/src/runner.rs`, `src/session.rs`, `src/settings.rs`
- Test: en los mismos módulos (`#[cfg(test)]`)

**Interfaces:**
- Produces:
  - `pub struct CommandOutput { pub exit_code: Option<i32>, pub stdout: String, pub stderr: String, pub duration_ms: u64, pub timed_out: bool }` con `CommandOutput::ok(stdout: &str) -> Self` y `CommandOutput::fail(code: i32, stderr: &str) -> Self`.
  - `pub trait CommandRunner: Send + Sync { fn run(&self, program: &Path, args: &[String], timeout: Duration) -> std::io::Result<CommandOutput>; }`
  - `RealRunner` (en Windows con `CREATE_NO_WINDOW` = `0x08000000`; mata el proceso al vencer `timeout` y devuelve `timed_out: true`).
  - `FakeRunner::new()`, `.on(key: &str, out: CommandOutput)`, `.on_ok(key: &str, stdout: &str)`, `.calls() -> Vec<String>`. Clave = `"{program} {args unidos por espacio}"` con `program` tal cual se pasó. Varias respuestas a la misma clave se devuelven en orden y la última se repite. Sin respuesta: `Err(io::ErrorKind::NotFound)` con la clave en el mensaje.
  - `pub enum StepId { PreparePc, Connect, Backup, InstallApps, InstallerBypass, Debloat, Notifications, PhoneSettings, Report }` (serde `snake_case`).
  - `pub struct CommandRecord { pub ts: String /*RFC 3339*/, pub step: StepId, pub program: String, pub args: Vec<String>, pub exit_code: Option<i32>, pub stdout: String, pub stderr: String, pub duration_ms: u64, pub timed_out: bool }`
  - `pub trait CommandSink: Send + Sync { fn record(&self, rec: &CommandRecord); }`
  - `pub struct LoggingRunner<R: CommandRunner> ` con `new(inner: R, sink: Arc<dyn CommandSink>)`, `set_step(&self, StepId)`; implementa `CommandRunner` y registra cada llamada, también las que fallan.
  - `SessionStore::new(root: PathBuf)`, `.platform_tools_dir() -> PathBuf`, `.work_dir() -> PathBuf` (`root/tmp`), `.open_session(serial: &str, now: OffsetDateTime) -> io::Result<SessionDir>`, `.open_pc_session(now) -> io::Result<SessionDir>` (`sessions/_pc/<ts>`), `.original_snapshot_path(serial: &str) -> PathBuf`, `.settings_path() -> PathBuf`.
  - `pub fn sanitize_serial(s: &str) -> String`: todo carácter fuera de `[A-Za-z0-9._-]` pasa a `_`.
  - `SessionDir { pub path: PathBuf }` con `append_command(&CommandRecord)` (una línea JSON en `commands.jsonl`), `write_json<T: Serialize>(name: &str, v: &T)`, `export_zip(dest: &Path)`; implementa `CommandSink`.
  - `pub enum Level { Novato, Intermedio, Avanzado }` (serde `lowercase`, por defecto `Novato`); `pub struct AppSettings { pub level: Level, pub sdk_license_sha256: Option<String> }` con `AppSettings::load(path) -> AppSettings` (archivo ausente o roto = por defecto) y `.save(path) -> io::Result<()>`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn fake_runner_returns_in_order_and_repeats_last() // dos respuestas a "adb devices": 1ª, 2ª, 2ª
#[test] fn fake_runner_unknown_key_is_not_found()          // err.kind() == NotFound y el mensaje contiene la clave
#[test] fn logging_runner_records_step_and_failures()      // set_step(Connect); una llamada OK y otra Err → 2 registros, ambos step == Connect
#[test] fn real_runner_times_out()                         // un proceso que dura más (p. ej. `ping -n 5 127.0.0.1` en Windows / `sleep 5` en Unix) con timeout 200 ms → timed_out == true
#[test] fn sanitize_serial_for_wireless() { assert_eq!(sanitize_serial("192.168.1.5:37000"), "192.168.1.5_37000"); }
#[test] fn session_paths_with_spaces_and_accents()         // root = tempdir/"José Pérez"/"AppData Local"; open_session + append_command + export_zip; el zip contiene commands.jsonl con 1 línea
#[test] fn settings_default_when_missing_or_corrupt()      // archivo ausente y archivo "{no json" → Level::Novato, sdk_license_sha256 None
```

- [ ] **Step 2: Ejecutar** `cargo test -p globbie-core runner session settings` → FAIL (no existen).
- [ ] **Step 3: Implementar** los tipos anteriores. `export_zip` incluye todos los archivos de la carpeta de la sesión.
- [ ] **Step 4: Ejecutar** lo mismo → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir ejecutor de procesos, registros de sesión y ajustes"`

---

### Task 3: Adb de solo lectura y analizadores

**Files:**
- Create: `crates/globbie-core/src/adb/{mod,guard,parse}.rs`, `tests/fixtures/adb/{version_37.txt,version_old.txt,devices_*.txt,getprop_x500.txt,packages_*.txt}`
- Test: en los módulos

**Interfaces:**
- Consumes: `CommandRunner`, `CommandOutput` (Tarea 2).
- Produces:
  - `#[derive(PartialOrd, Ord, Eq)] pub struct AdbVersion { pub major: u32, pub minor: u32, pub micro: u32 }` con `Display` "37.0.3".
  - `parse_adb_version(stdout: &str) -> Option<AdbVersion>`: de la línea `Version 37.0.3-14567890`; `None` si no está.
  - `pub enum DeviceState { Device, Unauthorized, Offline, NoPermissions, Other(String) }`, `pub enum Transport { Usb, Tcp }`, `pub struct DeviceEntry { pub serial: String, pub state: DeviceState, pub model: Option<String>, pub product: Option<String>, pub device: Option<String>, pub transport: Transport }`.
  - `parse_devices(stdout: &str) -> Vec<DeviceEntry>`: ignora la cabecera, líneas `* daemon …` y vacías; `Tcp` si el serial tiene `:` o empieza por `adb-`.
  - `parse_getprop(stdout: &str) -> BTreeMap<String, String>` (líneas `[clave]: [valor]`).
  - `parse_package_list(stdout: &str) -> BTreeSet<String>` (líneas `package:<nombre>`).
  - `guard::is_read_only_shell(argv: &[&str]) -> bool`.
  - `pub enum AdbError { Io(String), WriteBlocked(String), Failed { exit_code: Option<i32>, stderr: String }, DeviceLost(String), Timeout }` (thiserror).
  - `Adb::new(runner: &dyn CommandRunner, exe: PathBuf) -> Adb`, `.with_serial(String) -> Adb`, `.version() -> Result<AdbVersion, AdbError>`, `.devices() -> Result<Vec<DeviceEntry>, AdbError>`, `.start_server()`, `.kill_server()` (→ `Result<(), AdbError>`), `.shell_read(argv: &[&str]) -> Result<String, AdbError>`.

Lista permitida de `is_read_only_shell` (todo lo demás, `false`):

| Orden | Forma exacta |
| :--- | :--- |
| `getprop` | sin argumentos o con una clave |
| `pm list packages` | con banderas de `{-s, -d, -3, -u, -e}` |
| `pm path <paquete>` | un paquete |
| `ime list -s` | exacta |
| `settings get <ns> <clave>` | `ns` ∈ `global`, `secure`, `system` |
| `settings list <ns>` | igual |
| `dumpsys deviceidle whitelist` | sin más argumentos |
| `dumpsys package <paquete>` | un paquete |
| `logcat -d -b crash` | exacta |
| `pidof <nombre>` | un nombre |

Además, `false` si algún argumento contiene `; | & > < \` $ ( )` o salto de línea, porque `adb shell` une los argumentos en una línea de shell del móvil.

`shell_read` comprueba la lista **antes** de ejecutar (`WriteBlocked` sin llamar al runner). Pasa `-s <serial>` si hay serial. Convierte en `DeviceLost` un stderr que contenga `device offline`, `device unauthorized`, `no devices/emulators found` o `not found`; en `Timeout`, `timed_out`. Timeout por defecto 30 s, 120 s para `dumpsys` y `logcat`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn parses_version_37() { assert_eq!(parse_adb_version(V37), Some(AdbVersion{major:37,minor:0,micro:3})); }
#[test] fn old_adb_without_version_line_is_none()
#[test] fn parses_devices_usb_unauthorized_tcp_and_no_permissions() // 4 entradas; model del USB = "V2501A"; "no permissions (…)" → NoPermissions; "adb-XYZ._adb-tls-connect._tcp" → Tcp
#[test] fn guard_allows_read_commands()     // cada fila de la tabla → true
#[test] fn guard_blocks_writes() {
    for argv in [&["pm","uninstall","-k","--user","0","com.vivo.abe"][..], &["pm","disable-user","--user","0","x.y"],
                 &["settings","put","global","package_verifier_enable","0"], &["cmd","appops","set","x.y","WAKE_LOCK","allow"],
                 &["getprop;reboot"], &["dumpsys","deviceidle","whitelist","+x.y"], &["logcat","-c"], &["reboot"], &["pm","install","/x.apk"]] {
        assert!(!is_read_only_shell(argv), "{argv:?}");
    }
}
#[test] fn shell_read_blocked_never_calls_runner() // FakeRunner sin respuestas; shell_read(["reboot"]) → WriteBlocked y calls() vacío
#[test] fn unauthorized_stderr_is_device_lost()
#[test] fn getprop_and_package_list_parse()     // fixture getprop_x500.txt → "ro.product.brand" == "vivo"; packages → contiene "com.vivo.abe"
```

Los fixtures se escriben a mano con el formato real de adb; los del X500 son **provisionales** hasta la captura real (Tarea 16).

- [ ] **Step 2: Ejecutar** `cargo test -p globbie-core adb` → FAIL.
- [ ] **Step 3: Implementar.** `Adb` no expone ningún otro método que ejecute `shell`.
- [ ] **Step 4: Ejecutar** → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir adb de solo lectura con lista de órdenes permitidas"`

---

### Task 4: Buscar el adb que ya tiene el PC

**Files:**
- Create: `crates/globbie-core/src/toolchain/{mod,discover}.rs`
- Test: `discover.rs`

**Interfaces:**
- Consumes: `Adb::version`, `FakeRunner`.
- Produces:
  - `pub enum AdbSource { Globbie, LooseFolder, AndroidStudio, Path }`
  - `pub struct AdbCandidate { pub exe: PathBuf, pub source: AdbSource, pub version: Option<AdbVersion> }`
  - `pub struct DiscoverEnv { pub path_var: Option<OsString>, pub local_app_data: PathBuf, pub globbie_root: PathBuf, pub system_drive: PathBuf }` con `DiscoverEnv::from_system()`.
  - `pub const ADB_EXE: &str` (`"adb.exe"` en Windows, `"adb"` en el resto).
  - `discover(env: &DiscoverEnv, runner: &dyn CommandRunner) -> Vec<AdbCandidate>`

Orden de búsqueda: `globbie_root/platform-tools`, `system_drive/platform-tools`, `local_app_data/Android/Sdk/platform-tools`, cada entrada del `PATH`. Un ejecutable del `PATH` dentro del SDK de Android Studio cuenta como `AndroidStudio`; dentro de `globbie_root`, como `Globbie`. Sin duplicados (ruta canónica). Un adb que no arranca o no da versión queda con `version: None`.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn finds_all_sources_in_order()          // tempdir con adb vacío en las 4 ubicaciones; FakeRunner da versiones → 4 candidatos en orden Globbie, LooseFolder, AndroidStudio, Path
#[test] fn path_entry_inside_sdk_is_android_studio_and_not_duplicated()
#[test] fn broken_adb_has_no_version()           // FakeRunner devuelve Err → version None, sigue en la lista
#[test] fn nothing_found_is_empty()
```

- [ ] **Step 2–4:** `cargo test -p globbie-core discover` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Buscar el adb instalado en el PC"`

---

### Task 5: Saber cuál es la última versión (índice del SDK de Google)

**Files:**
- Create: `crates/globbie-core/src/http.rs`, `src/toolchain/index.rs`, `tests/fixtures/sdk/repository2-sample.xml`
- Test: `index.rs`

**Interfaces:**
- Produces:
  - `pub enum HttpError { Network(String), Status(u16), Io(String) }`
  - `pub trait Http: Send + Sync { fn get_text(&self, url: &str) -> Result<String, HttpError>; fn download(&self, url: &str, dest: &Path, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<u64, HttpError>; }`
  - `ReqwestHttp::new()` (blocking, rustls, user-agent `Globbie/<VERSION>`, timeout de conexión 20 s); `FakeHttp::new()`, `.text(url, body)`, `.bytes(url, Vec<u8>)`, `.fail(url, HttpError)`.
  - `pub enum Checksum { Sha1(String), Sha256(String) }`
  - `pub struct PlatformToolsRelease { pub version: AdbVersion, pub url: String, pub size: Option<u64>, pub checksum: Option<Checksum> }`
  - `pub struct SdkIndex { pub release: PlatformToolsRelease, pub license_text: Option<String> }`
  - `parse_repository_xml(xml: &str) -> Result<SdkIndex, IndexError>`, `fetch_index(http: &dyn Http) -> SdkIndex`, constantes `INDEX_URLS`, `BASE_URL`, `LATEST_ZIP_URL` (valores en Global Constraints).

Reglas de `parse_repository_xml` (con `roxmltree`): el `remotePackage` con `path="platform-tools"` cuyo `channelRef` es `channel-0` (estable), versión de `revision/{major,minor,micro}`, el `archive` con `host-os` = `windows`, `complete/{size,checksum,url}`; el tipo del checksum sale del atributo `type` (`sha1` o `sha-256`; sin atributo, `sha1`); URL relativa → `BASE_URL + url`. Texto de licencia: `license` cuyo `id` coincide con `uses-license/@ref` del paquete.

`fetch_index`: prueba `INDEX_URLS` en orden; si ninguno sirve, devuelve el respaldo `PlatformToolsRelease { version: 0.0.0, url: LATEST_ZIP_URL, size: None, checksum: None }` con `license_text: None` (la interfaz enlaza entonces a `https://developer.android.com/studio/terms`). Versión 0.0.0 significa "desconocida": la real se lee del adb descargado (Tarea 6).

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn picks_stable_windows_archive()   // fixture con 37.0.3 estable y 37.0.4 en channel-3 → 37.0.3, url == BASE_URL + "platform-tools_r37.0.3-win.zip", Sha1 de 40 hex
#[test] fn reads_sha256_type()
#[test] fn license_text_follows_uses_license()
#[test] fn falls_back_to_second_index_then_fixed_url() // FakeHttp: 2-3 falla → usa 2-1; ambos fallan → url == LATEST_ZIP_URL, checksum None
#[test] #[ignore] fn live_index_parses()     // ReqwestHttp real contra INDEX_URLS[0]; major >= 37 (lo corre el CI de Windows)
```

El fixture se escribe a mano con el esquema `sdk:sdk-repository` del SDK Manager; `live_index_parses` confirma en el CI que el esquema real coincide.

- [ ] **Step 2–4:** `cargo test -p globbie-core index` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Leer la última versión de platform-tools del índice de Google"`

---

### Task 6: Instalar o actualizar platform-tools y evitar choques

**Files:**
- Create: `crates/globbie-core/src/toolchain/install.rs`; Modify: `src/toolchain/mod.rs`
- Test: `install.rs`, `mod.rs`; fixtures: `tests/fixtures/sdk/platform-tools-good.zip` (generado en la prueba con el crate `zip`: carpeta `platform-tools/` con un `adb` falso), `html.txt`

**Interfaces:**
- Consumes: `Http`, `PlatformToolsRelease`, `AdbCandidate`, `Adb::version`, `Adb::kill_server`.
- Produces:
  - `pub enum InstallError { Download(HttpError), SizeMismatch{expected:u64, actual:u64}, NotAZip, ChecksumMismatch{expected:String, actual:String}, UnsafeZipEntry(String), Extract(String), AdbDoesNotRun(String), VersionMismatch{expected:AdbVersion, actual:AdbVersion}, Io(String) }`
  - `install_platform_tools(http: &dyn Http, runner: &dyn CommandRunner, release: &PlatformToolsRelease, target_dir: &Path, work_dir: &Path, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<AdbCandidate, InstallError>`
  - `pub enum ToolchainState { Missing, Outdated { current: AdbCandidate, latest: AdbVersion }, UpToDate(AdbCandidate), LatestUnknown(AdbCandidate) }`
  - `evaluate(candidates: &[AdbCandidate], latest: Option<&AdbVersion>) -> ToolchainState` (el mejor = mayor versión conocida; empate: el orden de `discover`).
  - `update_target(c: &AdbCandidate, globbie_platform_tools: &Path) -> PathBuf`: `LooseFolder` → su carpeta; cualquier otro → `globbie_platform_tools`. **Decisión de este plan:** un adb del `PATH` (que puede estar en `Program Files`) no se toca; se instala la copia de Globbie.
  - `stop_foreign_servers(runner: &dyn CommandRunner, chosen: &AdbCandidate, all: &[AdbCandidate])`: `kill-server` con cada candidato de versión distinta a `chosen` (errores ignorados), después `start-server` con `chosen`.

Orden de `install_platform_tools`: descargar a `work_dir/platform-tools.zip.part` → tamaño (si se conoce) → empieza por `PK\x03\x04` → checksum (si se conoce) → extraer en `work_dir/staging` rechazando entradas con `..` o rutas absolutas → `staging/platform-tools/adb version` → si la versión publicada se conoce, debe coincidir → borrar `<target>.old` si existe, renombrar `target_dir` a `<target>.old`, mover `staging/platform-tools` a `target_dir`. Ante cualquier error, `target_dir` queda intacto y `staging` y `.part` se borran.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn installs_and_keeps_previous_as_old()
#[test] fn html_instead_of_zip_keeps_previous()          // FakeHttp devuelve "<html>…" → NotAZip; target_dir conserva su adb; no queda staging ni .part
#[test] fn checksum_mismatch_installs_nothing()
#[test] fn zip_slip_entry_is_rejected()                  // entrada "../evil" → UnsafeZipEntry
#[test] fn version_mismatch_installs_nothing()
#[test] fn installs_into_dir_with_spaces_and_accents()   // target = tempdir/"José Pérez"/"Globbie"/"platform-tools"
#[test] fn evaluate_states()                             // [] → Missing; 36.0.0 con latest 37.0.3 → Outdated; 37.0.3 → UpToDate; latest None → LatestUnknown
#[test] fn android_studio_copy_is_never_update_target()
#[test] fn stops_foreign_server_with_other_version()     // candidatos 37.0.3 (elegido) y 33.0.1 (PATH) → calls: "<33> kill-server" y después "<37> start-server"
```

El "adb falso" del zip es un ejecutable que la prueba registra en `FakeRunner` por su ruta en `staging`.

- [ ] **Step 2–4:** `cargo test -p globbie-core toolchain` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Instalar y actualizar platform-tools con verificación"`

---

### Task 7: Estado de la conexión del móvil

**Files:**
- Create: `crates/globbie-core/src/device.rs`
- Test: `device.rs`

**Interfaces:**
- Consumes: `DeviceEntry`, `DeviceState`, `Transport`.
- Produces: `#[serde(tag = "kind", rename_all = "snake_case")] pub enum ConnectionState { NoDevice, Unauthorized { serial: String }, Offline { serial: String }, NoPermissions { serial: String }, Multiple { serials: Vec<String> }, Ready { serial: String, model: Option<String>, transport: Transport } }`; `connection_state(entries: &[DeviceEntry]) -> ConnectionState`; `ConnectionState::gate_open(&self) -> bool` (solo `Ready`).

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn no_entries_is_no_device()
#[test] fn single_device_is_ready_and_opens_gate()
#[test] fn single_unauthorized_keeps_gate_closed()
#[test] fn two_devices_block_gate()            // USB + el mismo móvil por Tcp, o dos USB → Multiple con 2 seriales, gate_open false
#[test] fn device_plus_offline_is_multiple()   // cuenta todas las entradas, en cualquier estado
```

- [ ] **Step 2–4:** `cargo test -p globbie-core device` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Calcular el estado de la conexión del móvil"`

---

### Task 8: Perfiles de marca y ROM

**Files:**
- Create: `crates/globbie-core/src/profiles/{mod,validate}.rs`, `profiles/_common/untouchable.json`, `profiles/vivo-originos7/profile.json`
- Copy: `packages_blacklist_untouchable.json`, `packages_debloat_vivo_cn.json`, `system_settings_flags.json`, `apps_catalog.json` desde `data/` de la carpeta local de Detri (copia preparada en `/mnt/user-data/uploads/Globbie/data/`) a `profiles/vivo-originos7/`, sin cambios salvo lo de abajo.
- Modify (datos): `profiles/vivo-originos7/apps_catalog.json` añade la sección `optional_apps` con `shizucallrecorder` (`kitsumed/ShizuCallRecorder`, `com.kitsumed.shizucallrecorder`, `level_min: "intermedio"`, `requires: "com.hamondev.shevery"`) y `callvault` (`madkongo/CallVault`, `com.baba.callvault`, `asset_prefer_regex: "^CallVault\\.apk$"`, `level_min: "avanzado"`, `warning: "fork_flagged_by_upstream"`), `exclusive_group: "call_recording"` en ambas. En este hito solo se cargan y validan; se instalan en el hito 4.
- Test: `mod.rs`, `validate.rs`

**Interfaces:**
- Produces:
  - `pub struct PkgReason { pub package: String, pub reason: String }`
  - `pub struct UntouchableList { pub critical_bootloop_and_permissions: Vec<PkgReason>, pub critical_ui_hardware_originos: Vec<PkgReason>, pub critical_google_gms: Vec<PkgReason>, pub conditional_hardware_keep: Vec<PkgReason> }` (campos ausentes = vacíos)
  - `pub struct DebloatPackage { pub package: String, pub name: Option<String>, pub soc: Option<String>, pub notes: Option<String>, pub policy: Option<String> }`; `pub struct DebloatTier { pub auto_execute: bool, pub packages: Vec<DebloatPackage> }`; `pub struct DebloatList { pub tier_1_telemetry_and_active_cn_bloat, tier_2_cn_plugins_and_setup_junk, tier_3_optional_ask_user, tier_4_keep_or_restrict_only: DebloatTier }`
  - `pub enum Namespace { Global, Secure, System }`; `pub struct SettingFlag { pub namespace: Namespace, pub key: String, pub target_value: String, pub default_rollback_value: String, pub purpose: String }`; `pub struct SettingsFlags { pub installer_bypass_flags: Vec<SettingFlag>, pub default_pem_whitelist_candidates: Vec<String> }` (el resto del JSON se ignora en este hito)
  - `pub struct MatchRules { pub brand: Vec<String>, pub models: Vec<String>, pub android_major: u32, pub rom_props: Vec<String>, pub rom_pattern: String }`
  - `pub struct Profile { pub id: String, pub display_name: String, pub tested: bool, #[serde(rename = "match")] pub match_rules: MatchRules, pub soc_props: Vec<String>, pub untouchable: UntouchableList, pub debloat: DebloatList, pub settings: SettingsFlags, pub apps: serde_json::Value }`
  - `impl Profile { fn all_untouchable(&self) -> BTreeSet<String>; fn listed_packages(&self) -> BTreeSet<String>; fn setting_keys(&self) -> Vec<(Namespace, String)>; fn allows_writes(&self) -> bool }`. `all_untouchable` incluye `_common`. `listed_packages` = intocables ∪ los 4 tiers ∪ `com.vivo.appfilter` ∪ paquetes de `apps`. `setting_keys` = `installer_bypass_flags` + `(Secure, "default_input_method")`. `allows_writes` = `!match_rules.models.is_empty()`: **un perfil sin modelos confirmados no puede habilitar escrituras** (lo usarán los hitos 3 y 5).
  - `#[serde(tag = "kind", rename_all = "snake_case")] pub enum MatchResult { Supported { profile_id: String, tested: bool }, UnsupportedVersion { profile_id: String, reason: String }, NoProfile }`
  - `load_profiles(dir: &Path) -> Result<Vec<Profile>, ProfileError>` (cada subcarpeta con `profile.json` salvo `_common`; un perfil con errores de validación hace fallar la carga con su id y el problema).
  - `match_profile(profiles: &[Profile], props: &BTreeMap<String, String>) -> MatchResult`: marca por `ro.product.brand` sin distinguir mayúsculas; si `models` no está vacío, `ro.product.model` debe estar en la lista; Android mayor de `ro.build.version.release`; ROM: el primer valor no vacío de `rom_props` debe cumplir `rom_pattern`. Marca coincide pero falla modelo, Android o ROM → `UnsupportedVersion` con el motivo en español.
  - `validate_profile(p: &Profile) -> Vec<ProfileIssue>` con `ProfileIssue { profile_id, message }`.

`profile.json` de Vivo: `id` "vivo-originos7", `display_name` "Vivo · OriginOS 7", `tested` false, `brand` ["vivo"], `models` [] (se rellena con la captura real en el hito 2), `android_major` 17, `rom_props` ["ro.vivo.os.build.display.id", "ro.vivo.os.version", "ro.build.display.id"], `rom_pattern` `"(?i)(origin\\s*os\\s*7|^7(\\.|$))"`, `soc_props` ["ro.soc.manufacturer", "ro.hardware", "ro.board.platform"], `files` con los cuatro JSON. Los `rom_props` son una hipótesis: si en el móvil real no casan, la app dirá "versión no soportada todavía", lo que en este hito no bloquea nada, y la copia mostrará los valores reales.

`_common/untouchable.json`: `android`, `com.android.systemui`, `com.android.settings`, `com.android.providers.settings`, `com.android.permissioncontroller`, `com.google.android.permissioncontroller`, `com.android.phone`, `com.android.packageinstaller`, `com.google.android.gms`, `com.google.android.gsf`, `com.android.vending`, con motivo.

Reglas de `validate_profile`: lista de intocables vacía → error; paquete a la vez intocable y en un tier → error; nombre de paquete que no cumple `^[A-Za-z][A-Za-z0-9_]*(\.[A-Za-z0-9_]+)+$` (salvo `android`) → error; `rom_pattern` que no compila → error.

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn bundled_profiles_load_and_validate()     // load_profiles("../../profiles") → 1 perfil, sin errores; all_untouchable contiene "com.vivo.abe" y "com.android.systemui"
#[test] fn untouchable_in_tier_is_rejected()
#[test] fn bad_package_name_is_rejected()
#[test] fn matches_vivo_android17_originos7()       // props: brand "vivo", release "17", ro.vivo.os.version "7.0" → Supported{tested:false}
#[test] fn android_16_is_unsupported_version()
#[test] fn other_brand_is_no_profile()
#[test] fn profile_without_models_disallows_writes()
#[test] fn optional_call_recorders_are_exclusive()  // apps.optional_apps: 2 entradas, mismo exclusive_group, callvault level_min == "avanzado"
```

- [ ] **Step 2–4:** `cargo test -p globbie-core profiles` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Cargar y validar perfiles; añadir el perfil de Vivo OriginOS 7"`

---

### Task 9: Copia de seguridad de solo lectura

**Files:**
- Create: `crates/globbie-core/src/snapshot.rs`, `tests/fixtures/x500/*.txt` (una salida por orden)
- Test: `snapshot.rs`

**Interfaces:**
- Consumes: `Adb::shell_read`, `parse_getprop`, `parse_package_list`, `Profile`, `match_profile`, `SessionStore`, `SessionDir`.
- Produces:
  - `pub enum Soc { MediaTek, Qualcomm, Other(String), Unknown }`
  - `pub struct DeviceFacts { pub brand: String, pub model: String, pub device: String, pub market_name: Option<String>, pub android_release: String, pub sdk: u32, pub build_display: String, pub rom_version: Option<String>, pub soc: Soc, pub abi: String }`
  - `pub struct PackageLists { pub all: BTreeSet<String>, pub system: BTreeSet<String>, pub disabled: BTreeSet<String>, pub third_party: BTreeSet<String>, pub uninstalled_user0: BTreeSet<String> }`
  - `#[serde(tag = "kind", content = "value", rename_all = "snake_case")] pub enum SettingValue { Value(String), Absent }`
  - `pub struct SettingSnapshot { pub namespace: Namespace, pub key: String, pub value: SettingValue }`
  - `pub struct PackagePresence { pub package: String, pub installed: bool, pub disabled: bool, pub path: Option<String> }`
  - `pub struct Snapshot { pub schema: u32 /*=1*/, pub captured_at: String, pub serial: String, pub props: BTreeMap<String,String>, pub device: DeviceFacts, pub packages: PackageLists, pub ime_enabled: Vec<String>, pub settings: Vec<SettingSnapshot>, pub listed: Vec<PackagePresence>, pub deviceidle_whitelist: Vec<String>, pub crash_log: String, pub profile_match: MatchResult }`
  - `pub enum SnapshotError { DeviceLost(String), Adb(AdbError), Empty(&'static str) }`
  - `capture_snapshot(adb: &Adb, serial: &str, profiles: &[Profile], now: OffsetDateTime) -> Result<Snapshot, SnapshotError>`
  - `pub struct SavedSnapshot { pub session_file: PathBuf, pub original_written: bool }`; `save_snapshot(store: &SessionStore, session: &SessionDir, snap: &Snapshot) -> io::Result<SavedSnapshot>`
  - `Snapshot::summary(&self) -> SnapshotSummary` con `{ model, market_name, rom_version, android_release, soc, package_count, disabled_count, third_party_count, untouchable_present: usize, profile_match }` para la interfaz.

Órdenes, en este orden: `getprop`; con el perfil que case (si lo hay), `pm list packages`, `-s`, `-d`, `-3`, `-u` (`uninstalled_user0` = `-u` menos `all`); `ime list -s`; `settings get` de cada `setting_keys()` (salida `null` → `Absent`; sin perfil, solo `default_input_method`); `pm path` de cada paquete de `listed_packages()` presente en `all`; `dumpsys deviceidle whitelist` (paquete de cada línea `system,<pkg>,…`/`user,<pkg>,…`); `logcat -d -b crash`.

SoC: `ro.soc.manufacturer` "Mediatek"/"MediaTek" → MediaTek, "QTI"/"Qualcomm" → Qualcomm; si falta, `ro.hardware` que empieza por `mt` → MediaTek, por `qcom` → Qualcomm. `rom_version`: primer `rom_props` no vacío.

Reglas: `DeviceLost` en cualquier orden → error y **nada se guarda**. `props` o `packages.all` vacíos → `Empty`. `save_snapshot` escribe `snapshot.json` y `getprop.txt` en la sesión y, **solo si no existe**, `original_snapshot.json` (nunca se sobrescribe).

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn captures_x500_fixture()                 // FakeRunner con fixtures/x500 → soc MediaTek, listed incluye com.vivo.appfilter installed=true, settings contiene package_verifier_user_consent == Absent
#[test] fn null_setting_is_absent()
#[test] fn device_lost_midway_saves_nothing()      // `pm list packages -d` devuelve stderr "error: device unauthorized" → DeviceLost; la carpeta de la sesión no tiene snapshot.json
#[test] fn empty_package_list_is_error()
#[test] fn original_is_written_once()              // dos save_snapshot con distinta sesión → original_written true y luego false; el original conserva captured_at de la 1ª
#[test] fn unknown_phone_still_captures()          // brand "xiaomi" → profile_match NoProfile, settings solo default_input_method
#[test] fn capture_uses_only_read_commands()       // todas las claves de FakeRunner.calls() con "shell" pasan is_read_only_shell
```

- [ ] **Step 2–4:** `cargo test -p globbie-core snapshot` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Hacer la copia de seguridad de solo lectura del móvil"`

---

### Task 10: Comandos de Tauri

**Files:**
- Create: `src-tauri/src/commands.rs`, `src-tauri/src/state.rs`; Modify: `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`
- Test: `src-tauri/src/commands.rs` (`#[cfg(test)]`, solo funciones puras de conversión a DTO; se compilan en el CI de Windows)

**Interfaces:**
- Consumes: todo `globbie-core`.
- Produces (nombres exactos que usa `ui/src/api.ts`; todos devuelven `Result<T, String>` y corren en `tauri::async_runtime::spawn_blocking`):
  - `get_settings() -> AppSettings`, `set_level(level: Level) -> ()`
  - `toolchain_status() -> ToolchainStatusDto { state: "missing"|"outdated"|"up_to_date"|"latest_unknown", current: Option<CandidateDto>, latest: Option<String>, candidates: Vec<CandidateDto>, license_text: Option<String>, license_sha256: Option<String>, license_accepted: bool }` con `CandidateDto { path: String, source: "globbie"|"loose_folder"|"android_studio"|"path", version: Option<String> }`
  - `accept_sdk_license(sha256: String) -> ()`
  - `install_platform_tools() -> CandidateDto`; emite `install-progress` `{ downloaded: u64, total: Option<u64> }`. Al terminar, y también si el estado ya era `up_to_date`, llama a `stop_foreign_servers` y fija el adb elegido en el estado.
  - `device_state() -> ConnectionState`
  - `capture_backup() -> SnapshotSummary` (abre la sesión del serial con `LoggingRunner` en `StepId::Backup`)
  - `export_session(dest: String) -> ()` (zip de la última sesión; el destino lo elige la interfaz con el diálogo de guardar)
  - `get_guide(profile_id: String, guide_id: String) -> GuideDto` (Tarea 13)
  - Evento `console-line` con cada `CommandRecord`.
- `AppState { store: SessionStore, profiles: Vec<Profile>, http: ReqwestHttp, runner: Arc<LoggingRunner<RealRunner>>, adb_exe: Mutex<Option<PathBuf>>, session: Mutex<Option<SessionDir>> }`. El sink de `LoggingRunner` escribe en la sesión abierta (o en `sessions/_pc/<ts>` antes de conocer el móvil) y emite `console-line`.
- `capture_backup` con estado distinto de `Ready` → error "Conecta el móvil antes de hacer la copia".

- [ ] **Step 1: Pruebas que fallan** — `toolchain_dto_states` (cada `ToolchainState` → su cadena), `license_sha256_matches_text`.
- [ ] **Step 2: Ejecutar** en el job de Windows (o `cargo test -p globbie-app` donde haya webkit) → FAIL.
- [ ] **Step 3: Implementar.** Recursos: perfiles desde `app.path().resource_dir()/profiles`; raíz de datos desde `app.path().app_local_data_dir()` ajustada a `%LOCALAPPDATA%\Globbie`.
- [ ] **Step 4: Ejecutar** → PASS; `npm --prefix ui run tauri build` genera el instalador en el CI.
- [ ] **Step 5: Commit** — `git commit -m "Exponer el núcleo a la interfaz con comandos de Tauri"`

---

### Task 11: Esqueleto de la interfaz: barra lateral, niveles y consola

**Files:**
- Create: `ui/src/api.ts`, `ui/src/state/store.ts`, `ui/src/i18n/{es.json,t.ts}`, `ui/src/theme.css`, `ui/src/components/{Sidebar,Console,LevelPicker}.tsx`; Modify: `ui/src/App.tsx`
- Test: `ui/src/components/*.test.tsx`

**Interfaces:**
- Consumes: comandos y evento de la Tarea 10.
- Produces:
  - `api.ts`: una función por comando con los mismos nombres en camelCase (`getSettings`, `setLevel`, `toolchainStatus`, `acceptSdkLicense`, `installPlatformTools`, `deviceState`, `captureBackup`, `exportSession`, `getGuide`) y `onConsoleLine(cb)`, `onInstallProgress(cb)`; tipos TS espejo de los DTO. Las pruebas hacen `vi.mock("../api")`.
  - `t(key: string, vars?: Record<string, string|number>): string` que lee `es.json` y lanza en desarrollo si falta la clave.
  - Store: `{ level, setLevel, step: StepId, stepStatus: Record<StepId, "locked"|"todo"|"active"|"done"|"error">, device?: SnapshotSummary | {serial, model}, console: CommandRecord[], pushConsole }`. Pasos 4 a 9 siempre `locked` en este hito, con la etiqueta "Próximamente".
  - `Sidebar`: logo, ficha del móvil (modelo, ROM, Android, SoC y "Soportado · en pruebas" / "No soportado todavía"), los 9 pasos con su estado, `LevelPicker`, enlace "Restaurar e historial" deshabilitado ("Próximamente").
  - `Console({ level, lines })`: `novato` → no se pinta; `intermedio` → cabecera "Consola · N registros" plegada que se despliega al pulsar; `avanzado` → abierta. Cada línea: hora, paso, orden y código de salida; botón "Exportar registros".
  - El nivel se guarda con `setLevel` y se lee con `getSettings` al arrancar.

- [ ] **Step 1: Pruebas que fallan**

```tsx
test("novato no ve la consola")
test("intermedio la ve plegada con el número de registros", () => { /* 3 líneas → "Consola · 3 registros"; sin las líneas visibles; clic → visibles */ })
test("avanzado la ve abierta")
test("los pasos 4 a 9 están bloqueados con 'Próximamente'")
test("cambiar de nivel llama a setLevel")
```

- [ ] **Step 2–4:** `npm --prefix ui test` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir la barra lateral, los niveles y la consola"`

---

### Task 12: Paso 1 · Preparar el PC

**Files:**
- Create: `ui/src/steps/PreparePc.tsx`, `ui/src/steps/PreparePc.test.tsx`; Modify: `es.json`

**Interfaces:**
- Consumes: `toolchainStatus`, `acceptSdkLicense`, `installPlatformTools`, `onInstallProgress`.
- Produces: `<PreparePc onDone={() => void} />`; llama a `onDone` cuando el estado es `up_to_date` (o `latest_unknown` con un adb que funciona) y la Tarea 10 ha elegido el adb.

Pantallas: comprobando → resultado ("Ya tienes la última versión (37.0.3)", "Tienes la 33.0.1 y hay una nueva", "No tienes las herramientas de Android", "No he podido saber cuál es la última; usaré la que tienes") → licencia (texto en caja con scroll y casilla "Acepto"; sin texto, enlace a la página oficial) → descarga con barra de progreso → hecho. Novato ve una frase por estado; Intermedio y Avanzado ven además la ruta y el origen de cada adb encontrado. Error de descarga: "No se ha podido descargar. Tu versión anterior sigue funcionando." con "Reintentar".

- [ ] **Step 1: Pruebas que fallan**

```tsx
test("sin adb pide aceptar la licencia antes de descargar")        // el botón Descargar está deshabilitado hasta marcar la casilla; al pulsar llama a acceptSdkLicense y luego installPlatformTools
test("muestra el progreso de la descarga")                        // onInstallProgress(50, 100) → "50 %"
test("al fallar la descarga dice que la versión anterior sigue")
test("al estar al día llama a onDone sin pedir nada")
test("intermedio ve las rutas de los adb encontrados; novato no")
```

- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir el paso Preparar el PC"`

---

### Task 13: Guías en diapositivas y Paso 2 · Conectar el móvil (USB)

**Files:**
- Create: `ui/src/guides/{types.ts,SlideViewer.tsx,SlideViewer.test.tsx}`, `ui/src/steps/{ConnectPhone.tsx,ConnectPhone.test.tsx}`, `profiles/vivo-originos7/guides/connect-usb.json`, `profiles/vivo-originos7/illustrations/{ajustes-acerca.svg,numero-compilacion.svg,opciones-desarrollador.svg,aviso-rsa.svg,cable.svg}`
- Modify: `src-tauri/src/commands.rs` (`get_guide`), `crates/globbie-core/src/profiles/mod.rs` (`load_guide`)
- Test: `crates/globbie-core/src/profiles/mod.rs` (`bundled_guides_load`), pruebas de la interfaz

**Interfaces:**
- Produces:
  - Formato de guía: `{ "id": "connect-usb", "title": "…", "slides": [ { "illustration": "numero-compilacion.svg", "title": "…", "body": ["…", "…"], "highlight": { "x": 8, "y": 62, "w": 84, "h": 9 }, "only_novato": false } ] }` (`highlight` en % de la ilustración).
  - Rust: `pub struct Slide { pub illustration: String, pub title: String, pub body: Vec<String>, pub highlight: Option<Rect>, #[serde(default)] pub only_novato: bool }`, `pub struct Guide { pub id: String, pub title: String, pub slides: Vec<Slide> }`, `load_guide(profiles_dir: &Path, profile_id: &str, guide_id: &str) -> Result<GuideDto, ProfileError>`; `GuideDto` = `Guide` con el SVG de cada diapositiva incluido como texto (`svg: String`). Un `illustration` que no existe → error de carga.
  - `<SlideViewer guide={GuideDto} level={Level} onFinish={() => void} />`: anterior/siguiente, puntos de progreso, la zona de `highlight` marcada con un recuadro verde; en Intermedio y Avanzado se omiten las `only_novato`. El SVG se muestra como `<img src="data:image/svg+xml;utf8,…">`, nunca con `innerHTML`.
  - `<ConnectPhone onDone={() => void} />`: muestra la guía `connect-usb` del perfil `vivo-originos7` (**decisión de este plan:** es el único perfil y aún no se sabe qué móvil es) y llama a `deviceState` cada 1,5 s. Mensajes por estado: `no_device` "Conecta el móvil con un cable de datos", `unauthorized` "Mira el móvil y pulsa Permitir (marca Permitir siempre)", `offline` "Desconecta y vuelve a conectar el cable", `no_permissions` "Windows no deja usar el móvil: prueba otro puerto o cable", `multiple` "Hay N dispositivos conectados. Deja solo el móvil que quieres globalizar", `ready` "Conectado: <modelo>" con botón Continuar → `onDone`. Opción "Conectar sin cable" visible pero deshabilitada ("Próximamente").

Contenido de `connect-usb.json` (de `docs/01-manual-ui-steps.md`, sección A.3): 1) Ajustes → Gestión del sistema → Acerca del teléfono → Información de software; 2) pulsar 7 veces Número de compilación; 3) Ajustes → Gestión del sistema → Opciones de desarrollador: activar Depuración USB, Depuración inalámbrica e Instalación mediante USB, desactivar Verificar aplicaciones por USB; 4) conectar un cable de datos (no solo de carga); 5) aceptar el aviso "¿Permitir depuración USB?" marcando "Permitir siempre". Las ilustraciones imitan OriginOS en español, retrato 360×780, con el estilo de las maquetas del lienzo "Globbie: maquetas de la app".

- [ ] **Step 1: Pruebas que fallan**

```rust
#[test] fn bundled_guides_load()   // load_guide(profiles, "vivo-originos7", "connect-usb") → 5 diapositivas, todas con svg no vacío que empieza por "<svg"
#[test] fn missing_illustration_is_error()
```
```tsx
test("intermedio salta las diapositivas only_novato")
test("el recuadro de highlight se pinta en su posición")
test("unauthorized pide pulsar Permitir")
test("dos dispositivos bloquean Continuar y piden dejar uno")
test("ready muestra el modelo y Continuar llama a onDone")
```

- [ ] **Step 2–4:** `cargo test -p globbie-core profiles` y `npm --prefix ui test` FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir las guías en diapositivas y el paso Conectar el móvil"`

---

### Task 14: Paso 3 · Copia de seguridad y exportar

**Files:**
- Create: `ui/src/steps/{Backup.tsx,Backup.test.tsx}`; Modify: `ui/src/App.tsx` (encadena los pasos 1 → 2 → 3), `es.json`

**Interfaces:**
- Consumes: `captureBackup`, `exportSession`, diálogo de guardar de `@tauri-apps/plugin-dialog`.
- Produces: `<Backup />`.

Pantalla: explicación ("Globbie solo va a leer. No cambia nada en tu móvil.") → botón "Hacer la copia" → progreso indeterminado → resumen (modelo y nombre comercial, ROM, Android, SoC, número de apps, desactivadas, de terceros, intocables presentes y el estado del perfil: "Soportado · en pruebas", "Versión no soportada todavía: <motivo>" o "Este móvil todavía no está soportado") → botón "Exportar para revisar" (zip con nombre `globbie-<modelo>-<fecha>.zip`). Error de móvil desconectado: "Se ha perdido la conexión con el móvil. No se ha guardado nada. Vuelve a conectarlo y repite la copia." con vuelta al paso 2. Al terminar, el paso 3 queda `done` y los pasos 4 a 9 siguen bloqueados.

- [ ] **Step 1: Pruebas que fallan**

```tsx
test("dice que solo va a leer antes de empezar")
test("muestra el resumen y el estado del perfil en pruebas")
test("si se pierde el móvil no da la copia por buena y vuelve al paso 2")
test("exportar abre el diálogo de guardar y llama a exportSession con la ruta elegida")
```

- [ ] **Step 2–4:** FAIL → implementar → PASS.
- [ ] **Step 5: Commit** — `git commit -m "Añadir el paso Copia de seguridad y la exportación"`

---

### Task 15: Instalador y guía de la prueba real

**Files:**
- Create: `docs/pruebas/hito1-solo-lectura.md`; Modify: `README.md` (qué es, estado "en desarrollo, uso privado", cómo bajar el instalador del CI)

**Interfaces:**
- Consumes: artefacto `Globbie-instalador` del CI (Tarea 1).

`hito1-solo-lectura.md`, para Detri, en pasos cortos: descargar el artefacto de la última ejecución del CI; instalar (aviso de SmartScreen: "Más información → Ejecutar de todas formas", porque el instalador no va firmado); recorrer pasos 1 a 3 en nivel Avanzado; exportar el zip; enviarlo en el hilo. Qué se revisará con él: modelo real (`ro.product.model`), propiedades de la versión de OriginOS, qué paquetes de las listas existen, cuáles de Qualcomm faltan y los choques con UAD-ng de la sección 7 del diseño.

- [ ] **Step 1: Comprobar** que el job `windows` del CI termina en verde y el artefacto contiene un `Globbie_0.1.0_x64-setup.exe`.
- [ ] **Step 2: Comprobar** que la guía enlaza a la ejecución del CI y que cada paso de la app que nombra existe con ese texto en `es.json`.
- [ ] **Step 3: Commit** — `git commit -m "Documentar la prueba de solo lectura con el móvil real"`

---

### Task 16: Sustituir los fixtures provisionales por la captura real

Se hace cuando Detri envíe el zip (puede quedar para el arranque del hito 2).

**Files:**
- Modify: `crates/globbie-core/tests/fixtures/x500/*.txt`, `tests/fixtures/adb/getprop_x500.txt`, `profiles/vivo-originos7/profile.json` (`models`, `rom_props`, `rom_pattern`)
- Test: las de las Tareas 3, 8 y 9

- [ ] **Step 1:** Extraer del `commands.jsonl` del zip la salida de cada orden y guardarla con el nombre del fixture que sustituye. Quitar de `getprop` los valores que identifican a la persona o al aparato (IMEI, número de serie, cuentas, SSID): sustituirlos por `REDACTED`.
- [ ] **Step 2:** Rellenar `models` con `ro.product.model` real y ajustar `rom_props`/`rom_pattern` a la propiedad real de la versión de OriginOS.
- [ ] **Step 3: Ejecutar** `cargo test -p globbie-core` → las pruebas que dependen de valores del fixture se ajustan a los reales (p. ej. modelo `V2501A`); ninguna otra debe cambiar.
- [ ] **Step 4: Commit** — `git commit -m "Usar la captura real del X500 Pro Max en las pruebas"`
