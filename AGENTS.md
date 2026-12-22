# AGENTS.md · Globbie

Instrucciones para cualquier agente que trabaje en este repositorio (Antigravity, Claude Code u
otro). Se cargan solas en cada conversación. Detri es el dueño del proyecto: háblale en
**español**, con frases sencillas y sin jerga.

## 1. Antes de hacer nada

1. Lee **`HANDOFF.md`** entero: estado de cada rama y PR, tareas pendientes, protocolo de turnos y
   qué hizo el último agente.
2. Para entender la app: `README.md`, el diseño en
   `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` y `profiles/README.md`.
3. Si la tarea no está clara, pregunta a Detri antes de tocar código.

## 2. Turnos entre agentes (resumen; el detalle está en `HANDOFF.md`)

- **Solo trabaja un agente a la vez.** Claude (en la nube) y Antigravity (en el PC de Detri) se
  turnan; nunca a la vez sobre la misma rama.
- **Cada herramienta en su rama:** Antigravity usa `antigravity/<tema>`; Claude usa `claude/...`.
- **Rama de integración:** `claude/project-thread-iuc0cy` (la de la PR 1). Nadie hace commit
  directo en ella ni en `main`: todo entra por PR y **solo Detri fusiona**.
- Nunca `git push --force` a una rama que no sea tuya, nunca reescribir historia ajena, nunca
  borrar ramas de otros.
- **Al empezar:** `git fetch --all --prune`, mira las PR abiertas y parte de la rama de
  integración; si la PR del turno anterior aún no está fusionada, parte de **esa** rama para no
  perder su trabajo.
- **Al terminar:** pruebas en verde, commits pequeños con mensaje en español, `git push`,
  actualiza `HANDOFF.md` (estado, pendientes y una fila en el registro de turnos) y abre una PR en
  borrador contra la base de la que partiste (la rama de integración o la de la PR anterior sin
  fusionar). Si no puedes abrir la PR, deja la rama subida y dile a
  Detri su nombre.

## 3. Reglas inquebrantables de seguridad

Globbie cambia móviles ajenos por ADB. Un error puede dejar un móvil sin arrancar. Estas reglas
están convertidas en código (`crates/globbie-core/src/safety.rs`, `adb/guard.rs`, `adb/write.rs`) y
**no se pueden saltar, aflojar ni desactivar**, ni siquiera "para probar".

1. **Verificador obligatorio (gatekeeper).** Toda orden que cambie el móvil pasa por la lista
   blanca de `adb/guard.rs` y `adb/write.rs` y por el pre-check de `safety.rs`. Ninguna escritura
   nueva puede saltárselos. Cada escritura nueva necesita: prueba unitaria, su forma de deshacer en
   el historial (`journal.rs`, `restore.rs`) y una fila en la tabla de `profiles/README.md`.
2. **Comprobación después de cada lote:** `pm path` de los paquetes vitales y
   `logcat -d -b crash`. Un crash repetido de `system_server`, `com.android.systemui`,
   `packageinstaller` o `permissioncontroller` = **alerta roja**: se para todo, **nunca se
   propone reiniciar** y solo se ofrece «Restaurar el último lote» o «Restaurar todo».
3. **Paquetes prohibidos** (bucle de arranque o sistema roto). Nunca van a una lista de limpieza:
   - `com.android.packageinstaller` (en OriginOS va unido al gestor de permisos: bucle de arranque
     seguro) y `com.google.android.packageinstaller`.
   - `com.vivo.abe`, `com.iqoo.secure`, `com.vivo.safecenter`.
   - `com.vivo.upslide`, `com.bbk.theme`, `com.vivo.sps`, `com.vivo.musicwidgetmix`,
     `com.vivo.daemonService`, `com.vivo.motionrecognition`, `com.vivo.globalanimation`,
     `com.vivo.audiofx`, `com.vivo.vibrator4d`, `android.overlay.vivoresrro`, `com.bbk.launcher2`.
   - Lista completa y vinculante: `profiles/_common/untouchable.json` más el
     `packages_blacklist_untouchable.json` de cada perfil. La validación de perfiles falla si un
     intocable aparece en una lista de limpieza; no quites esa comprobación.
4. **Copia antes de tocar nada:** sin `original_snapshot.json` del móvil no hay ninguna escritura.
5. **Descargas solo de fuentes verificadas:** releases oficiales de GitHub de los repos de
   `apps_catalog.json` y servidores de Google. Cada archivo se comprueba como APK/APKM real (ZIP),
   nunca una página HTML de error o de Cloudflare. APKMirror no se automatiza.
6. **Reemplazar antes de quitar:** ningún teclado del sistema se toca si Gboard (u otro teclado
   válido) no está instalado, activado y por defecto. `com.vivo.browser` (y el navegador de cada
   marca) solo si hay otro navegador instalado.
7. **Hardware:** el Vivo X500 Pro Max lleva MediaTek Dimensity 9600 Pro. Los paquetes
   `com.qti.*` y `com.qualcomm.*` se omiten si no existen en el móvil o si el SoC es MediaTek.
8. **Pasos en la pantalla del móvil** (servicios básicos de Google, inicio automático, dejar el
   móvil en reposo para el launcher…): se hacen con las guías de `profiles/*/guides` y la
   confirmación del usuario. No se fingen ni se dan por hechos.
9. **Desconocido nunca es seguro:** solo se actúa sobre paquetes de las listas del perfil. Un
   perfil sin `models` confirmados con la copia de un móvil real es **solo lectura**.
10. **Solo `--user 0`, sin root y sin tocar `/system`.** Única excepción: las apps con
    `policy` `UNINSTALL_ON_PHONE`, que desinstala el usuario pulsando «Aceptar» en el móvil.
11. **Las reglas de nuestros perfiles ganan** a UAD-ng, Canta y a cualquier guía de internet. No se
    copia código ni listas GPL (UAD-ng, Canta, Prune): solo sirven de referencia.
12. **Globbie Testers** (feature `testers`, `edition.rs`): `Adb` no envía ninguna escritura y la
    interfaz solo enseña los pasos 1 a 3. Ese bloqueo no se abre ni se salta; cada `WriteCommand`
    nuevo se suma a la prueba `read_only_blocks_every_write_command`.

## 4. El móvil real

- **El agente no ejecuta `adb` contra un móvil por su cuenta.** Las pruebas reales las hace Detri
  con el instalador de Globbie siguiendo `docs/pruebas/*.md`.
- Si hace falta mirar algo en un móvil conectado, solo órdenes de **lectura** (`getprop`,
  `pm list packages`, `pm path`, `dumpsys`, `settings get|list`, `ime list`, `logcat -d`, `cmd appops get`)
  y con permiso explícito de Detri en esa conversación. Nunca `pm uninstall`, `pm disable-user`,
  `pm clear`, `settings put`, `cmd appops set`, `reboot` ni nada que cambie el móvil.

## 5. Privacidad

- Nunca subas al repositorio copias, ZIP ni registros de un móvil sin anonimizar antes con
  `tools/redact_capture.py` (seriales, `android_id`, IMEI, cuentas, apps personales). Los datos
  reales anonimizados viven en `crates/globbie-core/tests/fixtures/`.
- El repositorio es **privado** y sin licencia (todos los derechos reservados): no lo hagas
  público ni publiques nada fuera de él.

## 6. Compilar y probar

```sh
cargo test -p globbie-core          # núcleo y reglas de seguridad
cargo test -p globbie-app           # capa Tauri (en Linux necesita webkit2gtk; en Windows va sola)
cargo clippy --all-targets && cargo fmt --check
npm --prefix ui ci
npm --prefix ui test                # interfaz (vitest)
npm --prefix ui run build           # tsc + vite
```

- En Windows hacen falta Rust (rustup, toolchain MSVC), las Build Tools de Visual Studio
  («Desarrollo para el escritorio con C++»), Node 22 y WebView2 (ya viene en Windows 11).
- La CI (`.github/workflows/ci.yml`) pasa las pruebas en Linux y Windows y genera el instalador
  como artefacto `Globbie-instalador`, y el de testers («Globbie Testers», solo lectura, feature
  `testers`) como `Globbie-testers-instalador`. Se lanza en cada PR y al subir ramas `claude/**` y
  `antigravity/**`.
- El repositorio usa **objetos SHA-256**: hace falta un Git reciente (Git for Windows al día). Si
  el panel de Git del editor da errores raros, usa Git desde la terminal.
- Escribe o ajusta las pruebas **antes** de cambiar el comportamiento, y no hagas commit con
  pruebas en rojo. Nunca desactives ni borres una prueba para que pase.

## 7. Estilo del proyecto

- Todo lo que ve el usuario, en español llano. Los textos de la interfaz van en
  `ui/src/i18n/es.json` (y en `en.json` con la misma clave, si existe; una prueba lo exige).
- Mensajes de commit y descripciones de PR en español, explicando el porqué.
- Núcleo en Rust sin depender de Tauri (`crates/globbie-core`); `src-tauri` es una capa fina;
  la interfaz es React + TypeScript en `ui/`.
- Lo específico de cada marca son datos en `profiles/<marca>/`, no código, salvo que no haya otra
  forma.
