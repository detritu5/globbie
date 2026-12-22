# HANDOFF · Globbie

Archivo de traspaso entre **Claude** (sesiones en la nube, ramas `claude/...`) y **Antigravity**
(en el PC de Detri, ramas `antigravity/...`). Solo trabaja uno a la vez. Quien empieza un turno lo
lee entero; quien lo termina lo actualiza (secciones 2, 3 y 6).

- Última actualización: **22 dic 2026**, Claude, rama `claude/project-thread-g0pq75` (PR 21).
- Reglas de seguridad y del repositorio: `AGENTS.md` (Antigravity lo carga solo; Claude, por
  `CLAUDE.md`).

## 1. Qué es Globbie

App de escritorio para Windows (Tauri 2: núcleo Rust + React) que «globaliza» por ADB un móvil
Android con ROM china, sin root, sin cambiar la ROM y con todo reversible. Asistente de 9 pasos
para novatos: preparar el PC, conectar, copia, instalar apps, quitar el bloqueo del instalador,
limpieza, notificaciones, ajustes en el móvil e informe. Tres niveles (Novato, Intermedio,
Avanzado) con las mismas reglas de seguridad. Primero Vivo (OriginOS 7); también Samsung (One UI)
como móvil global; después OPPO/OnePlus, Honor, Xiaomi y realme.

Para entrar: `README.md` → diseño `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md`
→ `profiles/README.md` (qué hace cada acción y cómo se deshace).

## 2. Estado de ramas y PR (22 dic 2026)

| PR | Rama | Base | Estado | Contenido |
| :--- | :--- | :--- | :--- | :--- |
| #1 | `claude/project-thread-iuc0cy` | `main` | Abierta, lista para revisar. **No fusionar a `main`** sin que Detri lo pida | **Rama de integración.** Diseño, hitos 1, 2 y 3 y los cambios del 16 al 18 dic |
| #4 | `claude/project-thread-9bepni` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic); sin probar por Detri | Pantalla Ajustes: nivel, 3 temas del logo (Tinta, Viñeta, Globo), inglés, accesibilidad |
| #5 | `claude/project-thread-rhyhbr` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic) | Perfiles `honor-magicos` y `oppo-coloros`, solo lectura hasta tener la copia de un móvil real |
| #6 | `claude/project-thread-4vslvn` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic) | Este archivo, `AGENTS.md`, `CLAUDE.md` y la CI también para `antigravity/**` |
| #7 | `claude/project-thread-g0pq75` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic) | Versión para testers: el ZIP de exportar (paso 3, registros, consola e informe) sale sin datos personales (`crates/globbie-core/src/redact.rs`, con `ANONIMIZADO.txt` dentro) y guía `docs/pruebas/guia-testers.md` |
| #8 | `antigravity/vivo-report-layer3` | rama de la PR 1 (antes la de la PR 7) | **Fusionada** en la rama de la PR 1 (21 dic); probada en el Vivo el 21 dic, paso 9 en PASS | Vivo: omite en capa 3 los `appops` ignorados por OriginOS 7 (`layer3_appops_refused_by_rom`) y desbloquea el informe final (paso 9) ante ajustes rechazados por la ROM, superados o ya verificados en vivo |
| #10 | `claude/project-thread-cqp9jo` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic) | Tras la prueba del Vivo: la limpieza no reintenta las apps protegidas conocidas y el informe lee cada ajuste una vez |
| #9 | `claude/project-thread-cqp9jo` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic) | `AGENTS.md` alineado con este archivo y una prueba de la capa 3 |
| #11 | `antigravity/bloque4-filtros-instalar-y-capturas` (incluye las ramas de los bloques 1A, 1B, 2 y 3) | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (21 dic); sin probar en un móvil | Bloques 1A–4: filtros en Limpieza, Historial e Instalar apps, aviso al cambiar de móvil, batería y progreso real, modo tester, post-OTA, resumen legible y guía `docs/capturas/README.md` |
| #12 | `claude/project-thread-irhnia` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic) | Capturas nuevas del README y arreglos de la PR 11: aviso de marcadas ocultas en Limpieza, casilla de CallVault visible con el filtro y aviso de actualización solo si cambia la versión del sistema |
| #13 | `claude/project-thread-fbedtk` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic); sin probar por Detri | Deslizador Mantener / Quitar (paso 6) e Instalar / No instalar (paso 4), y etiquetas que dicen lo que va a pasar con cada app |
| #14 | `claude/project-thread-ywqm6c` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic); sin probar por Detri | Cuarto tema «Recreativa» (terminal retro y máquina recreativa de los 80) y `theme.test.ts` |
| #15 | `claude/project-thread-hrjizg` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic); sin probar por Detri | Etiquetas de seguridad de UAD-ng en Limpieza, como las de Canta |
| #16 | `claude/project-thread-7fn8n3` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic); sin probar en el Vivo | Paso 7: además de los 4 ajustes básicos, permiso de avisos, pantalla completa, alarmas exactas, conservar permisos y datos en segundo plano, solo los que la app use |
| #19 | `claude/project-thread-bgo6vj` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic) | Arranque sin esperas, cifras reales del informe y permisos del paso 7 que OriginOS no guarda |
| #21 | `claude/project-thread-g0pq75` | rama de la PR 1 | Borrador; falta la revisión de Detri y probar el instalador de testers | **Globbie Testers**: segundo instalador (artefacto `Globbie-testers-instalador`, feature `testers`) que solo enseña los pasos 1 a 3; el núcleo (`edition.rs`, `Adb::read_only`) no envía ninguna escritura. Se instala aparte y guarda en `%LOCALAPPDATA%\Globbie-testers` |

- 22 dic: la rama `claude/project-thread-bgo6vj` corrige las cifras del informe y los permisos del paso 7
  que OriginOS no guarda. Probada en el Vivo y fusionada como PR 19.
- 22 dic: con la PR 21 hay **dos instaladores** del mismo código: `Globbie-instalador` (Detri) y
  `Globbie-testers-instalador` (testers, solo lectura). Hasta fusionarla, el de testers sale de la CI
  de la rama de la PR 21.
- 21 dic: las PR 4, 5, 6, 7 y 8 se fusionaron en la rama de la PR 1, como pidió Detri. Hay **un solo
  instalador** (el de la CI de la rama de la PR 1) para Detri y para los testers.
- 22 dic: las PR 12, 13, 14, 15 y 16 se fusionaron en ese orden en la rama de la PR 1, como pidió
  Detri. La 15 y la 16 entraron por la PR 17, que resuelve el choque de este archivo. Juntas pasan
  las pruebas (450 del núcleo y 291 de la interfaz).
- Las PR 4, 5 y 6 se fusionaron primero. Juntas pasan las
  pruebas (412 del núcleo y 237 de la interfaz). Sus ramas ya no se usan.
- Ramas viejas ya fusionadas en la de la PR 1, no usar: `claude/project-thread-qjl7hg` (PR 2,
  README) y `claude/project-thread-wmfcc4` (PR 3, logo).
- `main` solo tiene el README inicial.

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
  guía con ShizuWall + InstallerX. El inicio automático se lee sin root.
- **Samsung A57** (One UI 9, Android 17): el instalador real es `com.google.android.packageinstaller`.
- **Honor y OPPO:** Detri no tiene ninguno. Los perfiles se quedan en solo lectura hasta que un
  tester envíe una copia.

## 3. Pendientes, por prioridad

1. **Versión para testers** (PR 7 y PR 21). Decisión de Detri (19 dic): los testers **solo hacen la
   copia de solo lectura y la envían**. El exportar anonimizado está fusionado (PR 7). La PR 21 añade
   el instalador **Globbie Testers**, que no puede pasar del paso 3 ni escribir en el móvil. Detri
   lo manda a mano (artefacto `Globbie-testers-instalador`, caduca a los 90 días) con
   `docs/pruebas/guia-testers.md`; nada de Drive ni repos públicos. Falta: revisión de la PR 21,
   probar ese instalador una vez y repartirlo.
2. **Pruebas de Detri con móviles reales:** PR 10 a 16 en el Vivo (hito 3 ya probado el 21 dic);
   PR 4 (Ajustes); cambios del 16-18 dic. Sin verificar en el móvil: el formato de `cmd connectivity get-package-networking-enabled`,
   el de `cmd appops get` en OriginOS 7 y si `am start` devuelve código distinto de 0.
3. **Con copias de testers de Honor u OPPO:** confirmar `models` y `rom_pattern`, si guardan los 3
   ajustes del verificador y si ColorOS deja congelar `com.oplus.appdetail`. Solo entonces pueden
   permitir escrituras.
4. ~~Opcional: marcar en el perfil de Vivo los appops que OriginOS ignora, para que la capa 3 no los
   intente en cada limpieza.~~ **Hecho en la PR 8** (`antigravity/vivo-report-layer3`), junto con el
   desbloqueo del informe final (paso 9) para fallos rechazados por la ROM, superados o ya
   verificados en vivo. Fusionada y probada en el Vivo el 21 dic.
5. ~~Repetir las capturas de `docs/capturas/`.~~ **Hecho en la PR 12**, con el logo y el tema Tinta.
6. Pendientes menores: cuerpo de la PR 1 y
   `docs/superpowers/plans/2026-12-14-globbie-hito3-notas-ejecucion.md`.
7. Sin decidir: licencia (hoy todos los derechos reservados) y la siguiente marca (Xiaomi/HyperOS
   o realme).

## 4. Protocolo de turnos

**Empezar un turno**

1. `git fetch --all --prune` y mira las PR abiertas en GitHub.
2. Lee este archivo y `AGENTS.md`.
3. Elige la base:
   - Por defecto, la rama de integración `claude/project-thread-iuc0cy`.
   - Si la PR del turno anterior aún no está fusionada, parte de **su rama** para no perder trabajo.
   - Si la tarea depende de la PR 4 o la 5 sin fusionar, parte de esa rama o pide a Detri que la
     fusione antes.
4. Crea tu rama: `git switch -c antigravity/<tema> origin/<base>` (Claude usa la rama que le
   asigna su sesión).

**Durante el turno**

- Commits pequeños, en español, con las pruebas en verde.
- No toques las ramas de otros ni la de integración.
- Si algo choca con una regla de `AGENTS.md`, para y pregunta a Detri.

**Terminar el turno** (también si se acaba la cuota a medias)

1. Commit y `git push -u origin <tu-rama>`. Nada se queda solo en local: el siguiente agente solo
   ve lo que está en GitHub.
2. Actualiza este archivo: tabla de la sección 2, pendientes de la 3 y una fila nueva **arriba** en
   la sección 6. Si lo dejas a medias, di exactamente dónde y qué falta.
3. Abre una PR en borrador contra la base que usaste (o deja la rama subida y dile su nombre a
   Detri).

**Cambio de herramienta**

- De Claude a Antigravity: Detri abre el repo en Antigravity y le pide seguir según `HANDOFF.md`.
- De Antigravity a Claude: Detri dice en el chat del proyecto «vuelvo de Antigravity, su rama es
  `antigravity/<tema>`». Claude hace `fetch`, lee este archivo y continúa desde esa rama.
- Solo Detri fusiona PR. Antes de cambiar de herramienta conviene fusionar lo que esté bueno, así
  el siguiente parte de una sola rama.

## 5. Dónde está cada cosa

| Qué | Dónde |
| :--- | :--- |
| Diseño y decisiones | `docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md` |
| Planes de cada hito y notas de ejecución | `docs/superpowers/plans/` |
| Guías de prueba para Detri | `docs/pruebas/` |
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

## 6. Registro de turnos (el más reciente arriba)

| Fecha | Agente | Rama | Qué se hizo | Qué queda |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-22 | Claude | `claude/project-thread-g0pq75` | PR 21, a petición de Detri: instalador aparte **Globbie Testers** (feature `testers`). `Adb` no envía ninguna escritura (21 tipos de orden, prueba exhaustiva), la copia no ofrece el paso 4, la interfaz solo tiene los pasos 1 a 3 con aviso fijo, se instala aparte (`app.globbie.testers`) y guarda en `%LOCALAPPDATA%\Globbie-testers`. CI con dos artefactos. Guía de testers, README y AGENTS.md (regla 12) al día | Revisión de Detri, probar el instalador de testers y repartirlo |
| 2026-12-22 | Claude | `claude/project-thread-bgo6vj` | Tras la prueba real del Vivo (paso 9 en PASS, sin cuelgues nuevos): el informe cuenta lo que hay ahora en el móvil y no el historial (decía 85 desactivadas y había 45), y avisos a pantalla completa, alarmas exactas y conservar permisos se escriben y leen por identidad (`appops set --uid`), porque OriginOS 7 no guarda los del paquete. No se tocan en apps con identidad compartida | `--uid` probado en el Vivo el 22 dic (14:32): tampoco se guarda, así que su perfil ya no los intenta (`notif_appops_refused_by_rom`). Falta fusionar la PR 19 |
| 2026-12-22 | Claude | `claude/project-thread-x0ui6z` | Fusionadas las PR 12 a 16 en la rama de la PR 1 (decisión de Detri). Solo chocaba este archivo; sin cambios de código propios | Prueba de Detri con el instalador de la rama de la PR 1 |
| 2026-12-22 | Claude | `claude/project-thread-ywqm6c` | Tema «Recreativa» en Ajustes: variables y piezas propias en `theme.css`, letras Jersey 10 y VT323, valor `recreativa` en `settings.rs`. `theme.test.ts` exige que todos los temas definan las mismas variables y mide el contraste del nuevo | Prueba de Detri en Windows. `docs/capturas/ajustes.png` sigue siendo la anterior, sin el cuarto tema |
| 2026-12-22 | Claude | `claude/project-thread-hrjizg` | Limpieza: etiquetas Recomendada / Avanzada / Experta / No segura / App normal (no es del sistema y UAD-ng no la conoce) / Sin clasificar / Sistema y leyenda. Salen de la lista de UAD-ng (GPL-3): **no se copia al repo ni al instalador**, `crates/globbie-core/src/safety_labels.rs` la descarga al PC del usuario y la guarda 24 h en `uad_labels.json`. Solo informan: ni el plan ni el verificador las miran | Prueba y revisión de Detri |
| 2026-12-22 | Claude | `claude/project-thread-7fn8n3` | Paso 7 ampliado con cinco ajustes extra por app (idea de gemini-origin-os, código propio). Los extra no cierran la puerta ni bloquean el informe si la ROM los rechaza; todos con historial y restaurar | Probar en el Vivo cuáles guarda OriginOS 7 |
| 2026-12-22 | Claude | `claude/project-thread-fbedtk` | Pasos 4 y 6: componente `ChoiceSwitch` (izquierda no se toca, derecha actúa Globbie) en lugar de las casillas, etiquetas según lo elegido, textos, guías y 2 capturas. Solo interfaz. Plan en `docs/superpowers/plans/2026-12-21-textos-y-deslizador-mantener-quitar.md` | Prueba y revisión de Detri |
| 2026-12-21 | Claude | `claude/project-thread-irhnia` | Revisada la PR 11 ya fusionada y corregidos tres fallos de interfaz: Limpieza avisa de las marcadas que oculta el filtro (también al confirmar), el aviso y la casilla de CallVault siguen a la vista aunque el filtro la esconda, y la tarjeta post-OTA solo habla de actualización si cambió la versión y el informe ya no dice «One UI» en móviles que no son Samsung. Rehechas las 6 capturas del README con la copia anonimizada del Vivo (252 pruebas de interfaz + `build` en verde; Rust sin cambios) | Revisión de Detri |
| 2026-12-21 | Antigravity | `antigravity/bloque4-filtros-instalar-y-capturas` | Correcciones en Instalar apps: el botón muestra «Instalar N apps», avisa con «N marcadas ocultas por el filtro» + botón para limpiar filtro, oculta tarjetas vacías («Herramientas» y «Apps opcionales») y refuerza las pruebas (248 pruebas de interfaz + `build` en verde) | Revisión y fusión de Detri de las ramas de los bloques 1A, 1B, 2, 3 y 4 |
| 2026-12-21 | Antigravity | `antigravity/bloque4-filtros-instalar-y-capturas` | Bloque 4: buscador y chips de filtro en Instalar apps (`InstallApps.tsx`) y guía `docs/capturas/README.md` para regenerar las 6 capturas con el logo y temas actuales (247 pruebas de interfaz + `build` en verde) | Revisión y fusión de Detri de las ramas de los bloques 1A, 1B, 2, 3 y 4 |
| 2026-12-21 | Antigravity | `antigravity/bloque3-post-ota-y-resumen` | Bloque 3 (Enfoque A): aviso post-OTA en lectura rápida con acceso directo a Limpieza y botones de copiar/descargar resumen legible (`.txt`) sin datos personales en el Informe (246 pruebas de interfaz + `build` en verde) | Revisión de Detri y seguir con el Bloque 4 (catálogo ampliado de utilidades y capturas de `docs/capturas/`) |
| 2026-12-21 | Antigravity | `antigravity/bloque2-modo-tester` | Bloque 2 (Enfoque A): tarjeta «Modo tester · Solo lectura» con botón de copiar ficha técnica sin número de serie ni datos personales y versión visible en la barra lateral (244 pruebas de interfaz + `build` en verde) | Revisión de Detri y seguir con el Bloque 3 (post-OTA y resumen legible) |
| 2026-12-21 | Antigravity | `antigravity/bloque1b-bateria-y-progreso` | Bloque 1B: lectura de batería (`dumpsys battery`) en tarjeta lateral con aviso <30% y progreso real `X de N` en Copia (`backup-progress`) e Informe (`report-progress`), con pruebas de interfaz + `build` en verde | Revisión de Detri y CI de Rust en GitHub Actions; seguir con el Bloque 2 (modo tester y aviso de versión) |
| 2026-12-21 | Antigravity | `antigravity/bloque1a-filtros-y-cambio-movil` | Diseño del Bloque 1 y entrega de la PR 1A (solo interfaz): buscador y chips de filtro en Limpieza e Historial y detección en caliente de cambio de móvil conectado (240 pruebas de interfaz + `build` en verde) | Revisión de Detri de la PR 1A y continuar con la PR 1B (batería en tarjeta lateral + progreso real `X de N` en Copia e Informe) |
| 2026-12-21 | Claude | `claude/project-thread-cqp9jo` | Analizada la prueba real del Vivo (paso 9 en PASS, sin cuelgues). La limpieza ya no reintenta las apps que el historial da por protegidas y siguen igual; el informe lee cada ajuste una sola vez | Revisión de Detri de esta PR |
| 2026-12-21 | Claude | `claude/project-thread-cqp9jo` | Revisado el turno de Antigravity; fusionadas las PR 7 y 8 (decisión de Detri); AGENTS.md alineado con este archivo (la PR va contra la base usada) y arreglada la prueba `no_layer3_without_protected` | Prueba real de Detri en el Vivo (pasos 4-9 e informe) |
| 2026-12-21 | Antigravity | `antigravity/vivo-report-layer3` | Marcados en `vivo-originos7` los `appops` de capa 3 que OriginOS 7 ignora (`layer3_appops_refused_by_rom`) para omitirlos en limpieza; arreglado el paso 9 (`report.rs`) para no bloquear por ajustes rechazados por la ROM, superados o ya verificados en vivo (PR 8, basada en PR 7) | Revisión de Detri de la PR 7 y la PR 8 y pasada real en el Vivo |
| 2026-12-21 | Claude | `claude/project-thread-g0pq75` | Fusionada la rama de la PR 1 en la PR 7 y traducidos al inglés los 5 textos de exportar | Revisión de Detri de la PR 7 |
| 2026-12-21 | Claude | `claude/project-thread-4vslvn` | Fusionadas las PR 4, 5 y 6 en la rama de la PR 1 (decisión de Detri) | PR 7 pendiente (5 textos de `en.json`); Antigravity ya puede abrir la rama de la PR 1 |
| 2026-12-19 | Claude | `claude/project-thread-g0pq75` | Exportar sin datos personales y guía para testers (PR 7) | Cómo repartir el instalador; traducir 5 textos en `en.json` si se fusiona la PR 4 |
| 2026-12-19 | Claude | `claude/project-thread-4vslvn` | Creados `HANDOFF.md`, `AGENTS.md` y `CLAUDE.md`; la CI se lanza también al subir ramas `antigravity/**` | Hecho el 21 dic |
