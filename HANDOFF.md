# HANDOFF · Globbie

Archivo de traspaso entre los agentes que trabajan en el proyecto: **Claude** (en la nube, ramas
`claude/...`), **Antigravity** (en el PC de Detri, ramas `antigravity/...`), **Cursor** (al que
Detri llama también «Grok Build», ramas `cursor/...`) o cualquier otro. Solo trabaja uno a la vez.
Quien empieza un turno lo lee entero; quien lo termina lo actualiza (secciones 2, 3 y 6).

- Última actualización: **27 dic 2026**, Antigravity (Gemini Neon), rama `antigravity/arreglos-auditoria-alta`
  (auditoría completa de código + 27 arreglos Alta/Media/Baja + 6 arreglos visuales, PR en borrador).
- Reglas de seguridad y del repositorio: `AGENTS.md` (Antigravity lo carga solo; Claude, por
  `CLAUDE.md`). Si tu herramienta no lo carga sola, léelo antes de tocar nada.
- Detri aparece en algún texto antiguo como «DeividT»: es la misma persona.

## 1. Qué es Globbie

App de escritorio para Windows (Tauri 2: núcleo Rust + React) que «globaliza» por ADB un móvil
Android con ROM china, sin root, sin cambiar la ROM y con todo reversible. Asistente de 9 pasos
para novatos: preparar el PC, conectar, copia, instalar apps, quitar el bloqueo del instalador,
limpieza, notificaciones, ajustes en el móvil e informe. Tres niveles (Novato, Intermedio,
Avanzado) con las mismas reglas de seguridad. Primero Vivo (OriginOS 7); también Samsung (One UI)
como móvil global; después OPPO/OnePlus, Honor, Xiaomi y realme.

Qué documento abrir según la tarea: `AGENTS.md`, sección 1.

## 2. Estado de ramas y PR (26 dic 2026)

Solo las PR abiertas. Las fusionadas están en `docs/historial-turnos.md`.

| PR | Rama | Base | Estado | Contenido |
| :--- | :--- | :--- | :--- | :--- |
| #1 | `claude/project-thread-iuc0cy` | `main` | Abierta, lista para revisar. **No fusionar a `main` ni publicar nada** sin que Detri lo pida | **Rama de integración.** Diseño, hitos 1, 2 y 3, y el trabajo fusionado hasta el 26 dic |
| Borrador | `antigravity/arreglos-auditoria-alta` | `claude/project-thread-iuc0cy` | En borrador, pendiente de CI y revisión de Claude | Auditoría completa + 27 arreglos (7 Alta, 14 Media, 6 Baja) y 6 arreglos visuales en interfaz |

- Las PR 2 a 40 están fusionadas en la rama de la PR 1. No queda ninguna rama con trabajo sin
  fusionar.
- Último cambio de código en la rama de integración: `b76d240` (fusión de la PR 40, 26 dic 2026),
  con la CI en verde y los dos instaladores hechos (ejecución `51924267499`). Lo que venga después
  y no esté en la tabla de arriba es solo documentación de este traspaso.
- La CI de la rama de la PR 1 genera **dos instaladores** del mismo código: `Globbie-instalador`
  (Detri) y `Globbie-testers-instalador` (testers, solo lectura).
- `main` sigue solo con el README inicial (`7d8e89e`). No se fusiona a `main` ni se publica nada
  sin Detri.

### Cómo empezar desde otro entorno (otra IDE)

Sigue la sección 4. En resumen:

1. `git fetch --all --prune` y mira las PR abiertas en GitHub.
2. Lee este archivo y `AGENTS.md`.
3. Parte del extremo de `claude/project-thread-iuc0cy`, salvo que haya otra PR abierta además de
   la #1: entonces, parte de su rama (sección 4).
4. Crea tu rama desde esa base (por ejemplo `claude/...`, `cursor/...` o `antigravity/<tema>`).

### Lote fusionado del 24 al 26 dic 2026

Todo esto ya está en la rama de integración:

- **PR 25:** licencia GNU GPL v3.0 y repositorio público (`LICENSE`, README y `AGENTS.md`).
- **PR 26:** integridad de los APK de GitHub: tamaño anunciado y SHA-256 (`digest`). Sin huella
  no se descarga ni se instala.
- **PR 27:** texto `backup.intro`, en español e inglés: qué guarda la copia y qué no.
- **PR 28:** caché de `releases/latest` de GitHub (6 horas, luego `If-None-Match`).
- **PR 29:** «Comprobar tras actualizar» cruza el historial con el móvil y puede volver a
  aplicar lo seleccionado pasando por el verificador.
- **PR 30:** guías ilustradas en inglés (`profiles/*/guides/en/`); si falta una traducción, se
  muestra el español.
- **PR 31:** conexión inalámbrica del paso 2 con código de emparejamiento. El QR quedó fuera.
- **PR 32:** quinto tema oscuro Grok y `resumeWireless` se olvida al volver a Conectar o al
  Continuar en el paso 2. Fusionada a las 05:47 hora de Madrid (`eb88753`).
- **PR 33:** traspaso al día. **PR 34 (`664d949`):** el móvil se guarda con el mismo nombre por
  cable y por Wi-Fi.
- **PR 35 (`44666b9`):** privacidad de trazas al exportar copias (`redact/trace.rs` oculta las
  clases que delatan apps de la persona o de dueño desconocido en `logcat_crash.txt`, también las
  ya desinstaladas).
- **PR 36 (`a481a34`):** guía de prueba por Wi-Fi para el Vivo (`docs/pruebas/wifi-vivo.md`) y
  traspaso tras la revisión de seguridad de las PR 26, 29, 31, 34 y 35.
- **PR 37 (`28bd201`):** los 7 arreglos de la revisión de seguridad: resumen de «Volver a aplicar»
  persistente y sin releer con alerta roja, validación mDNS (`IPv4:puerto`) y reconexión automática
  solo si hay un único móvil en red, descargas solo por HTTPS y cortadas al superar el tamaño
  anunciado, aviso propio si un móvil por Wi-Fi no se puede identificar (`UnknownPhone`), un solo
  chequeo al emparejar, ocultación `IP-OCULTA` al exportar copias y texto de cable conectado
  corregido.
- **PR 38 (`fd65de5`):** cierre de turno en `HANDOFF.md` e historial tras fusionar las PR 35–37 y
  superar la prueba de Wi-Fi.
- **PR 39 (`64c8a64`):** cierre de la prueba real de «Volver a conectar». Solo documentación.
- **PR 40 (`b76d240`):** «Comprobar tras actualizar» avisa si la comprobación falla y deja repetirla;
  las apps que se desinstalan en el móvil tienen su bloque «Empezar» en el paso 3.

La PR 24 (23 dic) también está fusionada: copia del Xiaomi de un tester y refuerzo de los
intocables en el paso 7.

### Hitos

- **Hito 1, solo lectura:** hecho y probado con el Samsung A57 (SM-A576B) y el Vivo X500 Pro Max (V2602A).
- **Hito 2, limpieza con verificador, historial y restaurar:** hecho. Primera limpieza real en el
  Vivo (14 dic): 72 desactivadas, 21 protegidas, sin cuelgues.
- **Hito 3, Vivo pasos 4 a 9:** hecho. Prueba real en el Vivo el 21 dic (antes de las PR 10 y 11):
  informe en PASS, 85 desactivadas, 10 desinstaladas desde el móvil, 25 protegidas, sin cuelgues.
- **16-18 dic (sin probar por Detri):** paso 5 por marca (congelar el verificador de cada marca y
  cortar internet al instalador del sistema por ADB); paso 6 ya no se bloquea por los appops que
  OriginOS 7 acepta pero no guarda; navegación libre a los pasos 4-8 tras la copia con «Continuar
  igualmente»; ficha completa del móvil; copia opcional con lectura rápida si ya hay una; perfil
  elegido solo por marca y modelo.

### Lo que se sabe de los móviles reales

- **Vivo X500 Pro Max** (V2602A, OriginOS 7, Android 17, MT6995): `pm uninstall` de apps del
  sistema falla sin root (se desactivan en su lugar); 21 apps ni se dejan desactivar (capa 3 con
  appops). Las 44 apps chinas de `/data/preload` y 13 de `/system/custom` se quitan abriendo la
  ventana de desinstalar de Android (`UNINSTALL_ON_PHONE`). OriginOS ignora los ajustes del
  verificador y no deja congelar `com.vivo.appfilter`: el paso 5 corta internet al instalador y
  guía con ShizuWall + InstallerX. El inicio automático se lee sin root. **Pruebas reales por Wi-Fi
  y «Volver a conectar» (24 dic): superadas al 100 %**; comparativa cable vs Wi-Fi idéntica (534
  apps, 47 intocables, mismos datos del móvil, misma carpeta, misma copia original y mismo
  historial), reconexión inalámbrica verificada con el instalador de `28bd201` (`PASS_READY_TO_REBOOT`,
  252 lecturas, 0 escrituras) y ZIP exportado verificado sin fugas de IP, mDNS ni datos personales.
- **Samsung A57** (One UI 9, Android 17): el instalador real es `com.google.android.packageinstaller`.
- **Honor y OPPO:** Detri no tiene ninguno. Los perfiles se quedan en solo lectura hasta que un
  tester envíe una copia. Primera copia (22 dic): un OPPO Find X10 Pro Max **europeo** (`CPH2913`,
  región `EUEX`), que no es el móvil del perfil chino; detalle en `docs/pruebas/copias-testers.md`.
- **Xiaomi:** sin perfil. Segunda copia de tester (23 dic): Xiaomi 18 Pro Max **europeo**
  (`2611FPNFAG`, HyperOS 4 `OS4.0.7.0.XEOEUXM`, Snapdragon); datos para un perfil HyperOS en
  `docs/pruebas/copias-testers.md`.

## 3. Pendientes, por prioridad

1. **Versión para testers** (PR 7 y PR 21). Decisión de Detri (19 dic): los testers **solo hacen la
   copia de solo lectura y la envían**. El exportar anonimizado está fusionado (PR 7). La PR 21, también
   fusionada, añade
   el instalador **Globbie Testers**, que no puede pasar del paso 3 ni escribir en el móvil. Detri
   lo manda a mano (artefacto `Globbie-testers-instalador`, caduca a los 90 días) con
   `docs/pruebas/guia-testers.md`; nada de Drive ni repos públicos. Detri lo probó con su Vivo y ya
   llegan copias de testers: se apuntan en `docs/pruebas/copias-testers.md`.
2. **Pruebas de Detri con móviles reales:** PR 10 a 15 en el Vivo (hito 3 ya probado el 21 dic);
   PR 4 (Ajustes); cambios del 16-18 dic. Sin verificar en el móvil: el formato de `cmd connectivity get-package-networking-enabled`,
   el de `cmd appops get` en OriginOS 7 y si `am start` devuelve código distinto de 0.
   **Wi-Fi (PR 31, 34 y 37):** pruebas reales en el Vivo V2602A **superadas al 100 %** el 24 dic
   (cable vs Wi-Fi idénticos: 534 apps, 47 intocables, mismos datos, misma carpeta/copia/historial;
   «Volver a conectar» probado con el instalador de `28bd201` con informe `PASS_READY_TO_REBOOT`,
   252 lecturas, 0 escrituras y ZIP anonimizado verificado sin fugas de IP, mDNS ni datos
   personales). Esas pruebas fueron solo de lectura: limpiar y restaurar por Wi-Fi sigue sin
   probarse en un móvil real.
   **«Comprobar tras actualizar»:** sin probar en un móvil el botón de desinstalar en el móvil del
   paso 3 (usa el mismo circuito que la limpieza, que sí está probado).
   Detri dio por resueltos la pérdida de conexión de la PR 19 y las pruebas reales del paso 7:
   no vuelven a esta lista.
3. **Con copias de testers de Honor u OPPO chinos:** confirmar `models` y `rom_pattern`, si guardan los 3
   ajustes del verificador y si ColorOS deja congelar `com.oplus.appdetail`. Solo entonces pueden
   permitir escrituras. Las ROM OPPO globales o europeas (sin `com.oplus.appdetail`) necesitarían un
   perfil propio si Detri lo quiere.
4. Pendientes menores: cuerpo de la PR 1,
   `docs/superpowers/plans/2026-12-14-globbie-hito3-notas-ejecucion.md` y `tools/redact_capture.py`,
   que no oculta las clases de las trazas de cierres (el exportar de la app sí, PR 35): antes de subir
   una captura al repositorio, revisar a mano `logcat_crash.txt`.
5. Sin decidir: la siguiente marca (Xiaomi/HyperOS o realme). La licencia ya es GNU GPL v3.0 y el
   repositorio es público (PR 25).
6. **No bloquean** (siguientes mejoras previstas de interfaz y producto):
   - Fondo de los campos del tema Grok: la especificación pide `#0f0f0f`. En el código, los campos de la
     conexión inalámbrica usan `--bg` (`#0a0a0a`) y el buscador usa `--surface` (`#141414`).
     `#0f0f0f` es hoy `--surface-2` y el fondo de la barra lateral.
   - Fuera de alcance salvo que Detri lo pida: emparejamiento por QR y variante clara del tema Grok.
7. **No fusionar a `main` ni publicar nada** sin que Detri lo pida.

## 4. Protocolo de turnos

**Empezar un turno**

1. `git fetch --all --prune` y mira las PR abiertas en GitHub.
2. Lee este archivo y `AGENTS.md`.
3. Elige la base:
   - Por defecto, la rama de integración `claude/project-thread-iuc0cy`.
   - Si la PR del turno anterior aún no está fusionada, parte de **su rama** para no perder trabajo.
4. Crea tu rama: `git switch -c <herramienta>/<tema> origin/<base>` (Antigravity,
   `antigravity/...`; Cursor, `cursor/...`; Claude usa la rama que le asigna su sesión).

**Durante el turno**

- Commits pequeños, en español, con las pruebas en verde.
- No toques las ramas de otros ni la de integración.
- Si algo choca con una regla de `AGENTS.md`, para y pregunta a Detri.

**Terminar el turno** (también si se acaba la cuota a medias)

1. Commit y `git push -u origin <tu-rama>`. Nada se queda solo en local: el siguiente agente solo
   ve lo que está en GitHub.
2. Actualiza este archivo: PR abiertas en la sección 2 (las fusionadas pasan al historial),
   pendientes de la 3 y una fila nueva **arriba** en la sección 6. Si lo dejas a medias, di
   exactamente dónde y qué falta.
3. Abre una PR en borrador contra la base que usaste (o deja la rama subida y dile su nombre a
   Detri).

**Comprobar el traspaso** (al terminar y al empezar; se hace a mano, no hay un programa que lo haga)

- [ ] Las PR abiertas en GitHub son las de la tabla de la sección 2.
- [ ] `git branch -r --no-merged origin/claude/project-thread-iuc0cy` no enseña ramas con trabajo
      que este archivo no nombre.
- [ ] La CI del extremo de la rama de integración está en verde.
- [ ] Los pendientes de la sección 3 ya hechos se han quitado, y la sección 6 tiene la fila del
      turno.

**Cambio de herramienta**

- De Claude a Antigravity: Detri abre el repo en Antigravity y le pide seguir según `HANDOFF.md`.
- A otra herramienta (Cursor u otro modelo): Detri abre el repo y le pide «lee `AGENTS.md` y
  `HANDOFF.md` y sigue desde ahí». La CI se lanza al subir ramas `claude/**` y `antigravity/**`;
  con otro prefijo, solo al abrir la PR.
- De Antigravity a Claude: Detri dice en el chat del proyecto «vuelvo de Antigravity, su rama es
  `antigravity/<tema>`». Claude hace `fetch`, lee este archivo y continúa desde esa rama.
- Pueden fusionar PR Detri y Claude (a `main`, solo si Detri lo pide). Antes de cambiar de
  herramienta conviene fusionar lo que esté bueno, así el siguiente parte de una sola rama.

## 5. Dónde está cada cosa

| Qué | Dónde |
| :--- | :--- |
| Diseño y decisiones | `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` |
| Planes ya ejecutados y notas de ejecución (archivo) | `docs/superpowers/plans/` |
| PR fusionadas y turnos anteriores (archivo) | `docs/historial-turnos.md` |
| Guías de prueba para Detri | `docs/pruebas/` |
| Lo aprendido de cada copia de un tester | `docs/pruebas/copias-testers.md` |
| Perfiles, listas de paquetes, guías e ilustraciones | `profiles/` (`_common` se suma a todos) |
| Lista blanca de órdenes, escrituras y verificador | `crates/globbie-core/src/adb/guard.rs`, `adb/write.rs`, `safety.rs` |
| Historial y restaurar | `crates/globbie-core/src/journal.rs`, `restore.rs` |
| Datos reales anonimizados (A57, X500) | `crates/globbie-core/tests/fixtures/` |
| Anonimizar copias / recortar el logo | `tools/redact_capture.py`, `tools/logo_cutout.py` |
| CI e instaladores | `.github/workflows/ci.yml` → artefactos `Globbie-instalador` y `Globbie-testers-instalador` |
| Versión para testers (solo lectura) | `crates/globbie-core/src/edition.rs`, `src-tauri/tauri.testers.conf.json` |

**Fuera del repositorio** (no hace falta para programar):

- Paquete de origen en la carpeta del proyecto del PC de Detri: `plan.md`, el `CLAUDE.md` antiguo
  para dirigir el móvil con subagentes, `.claude/agents/01-07`, `data/*.json`, `docs/01-04` y
  scripts. Su contenido ya está en `profiles/` (las listas de `data/` son la base de
  `profiles/vivo-originos7/`), en el diseño y en las reglas de `AGENTS.md`. **No abras esa carpeta
  como espacio de trabajo**: su `CLAUDE.md` es para otra cosa.
- Copias y registros de los móviles (ZIP) en esa misma carpeta y en `%LOCALAPPDATA%\Globbie`.
  Nunca al repo sin anonimizar.
- Maquetas y lienzos de diseño: artefactos de Claude enlazados en el diseño y en las PR (necesitan
  la cuenta de Detri).

## 6. Últimos turnos (el más reciente arriba)

Se quedan aquí los tres últimos; al añadir una fila, pasa la más antigua a
`docs/historial-turnos.md`.

| Fecha | Agente | Rama | Qué se hizo | Qué queda |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-27 | Antigravity (Gemini Neon) | `antigravity/arreglos-auditoria-alta` | Auditoría en profundidad (`@Revisor de Calidad` + `@Segunda Opinión`) y 4 commits con 27 arreglos verificados (7 Alta: deadlock AB-BA `phone_baseline`/`session`, `change_is_superseded`, UID actual en `BackgroundData`, seriales mDNS/`pair` en `redact.rs`, `refreshKeyboards` en paso 4, `writing` en `applySelected` y `onFileDrop`; 14 Media: OTA `fallback`/restaurar, `BackgroundData`→`Denied`, IPv6/IPv4 privada, `start_phone_uninstall`, `reconnect` Wi-Fi, `phone_baseline` en error, `settings_lock`+guardado atómico, `toolchain_lock`, `Debloat`/`Backup`/`History`/`PreparePc`/`PhoneUninstall`; 6 Baja: `df` partido, `pm path` `best_effort`, `DEVICE_LOST_PREFIX`, `last_wireless`, `state::lock`, tope de 500 líneas en consola) + 6 arreglos visuales (`progress determinate` en `Backup`/`Report`, `.install-apps`, aviso «Instalando…» al soltar APK, «Volver a aplicar» con 0 marcados, `.blocked-msg` vertical en `Debloat` y estilo de error en `ConnectPhone`). 548 pruebas `globbie-core`, 52 `globbie-app`, `clippy -D warnings`, `fmt`, 356 Vitest y `vite build` en verde | Revisión por otra familia (Claude) y CI de la PR en borrador; `TAURI-4` dejado fuera a propósito para no crear alerta roja sin salida |
| 2026-12-26 | Claude | `claude/project-thread-qac89l` | A petición de Detri, repaso del traspaso: comparado con GitHub (PR, ramas y CI) y corregido lo anticuado en este archivo, `AGENTS.md`, `README.md` y el historial. El protocolo vale para cualquier herramienta y tiene una lista para comprobar el traspaso. Sin cambios de código | Nada a medias. Siguiente paso, lo que elija Detri de la sección 3 |
| 2026-12-24 | Claude | `claude/project-thread-qac89l` | «Comprobar tras actualizar» (paso 3): si la comprobación falla se avisa y se puede repetir o volver a conectar, también al releer tras «Volver a aplicar»; las apps que se desinstalan en el móvil tienen su bloque con «Empezar», el mismo de la limpieza (`PhoneUninstall`: verificador, historial y comprobación final). Fusionada la PR 39. Solo interfaz | Fusionada en `b76d240` (PR 40). Probar el botón en el Vivo cuando vuelva alguna app. Queda el color `#0f0f0f` de los campos en Grok |
