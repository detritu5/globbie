# Historial de PR y turnos

Archivo de `HANDOFF.md`: lo ya fusionado y los turnos anteriores, copiado tal cual. No hace falta
leerlo para trabajar.

## PR fusionadas

| PR | Rama | Base | Estado | Contenido |
| :--- | :--- | :--- | :--- | :--- |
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
| #20 | `claude/auditoria-opus-5-6` | rama de la PR 1 (antes la de la PR 19) | **Fusionada** en la rama de la PR 1 (22 dic) | Instrucciones de los agentes al día, permisos de `adb` y `fmt` + `clippy` en la CI |
| #21 | `claude/project-thread-g0pq75` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic); Detri probó el instalador de testers con su Vivo | **Globbie Testers**: segundo instalador (artefacto `Globbie-testers-instalador`, feature `testers`) que solo enseña los pasos 1 a 3; el núcleo (`edition.rs`, `Adb::read_only`) no envía ninguna escritura. Se instala aparte y guarda en `%LOCALAPPDATA%\Globbie-testers` |
| #22 | `claude/project-thread-g0pq75` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (22 dic) | Perfiles: regla de región de la ROM. `oppo-coloros` ya no se aplica a una ROM OPPO europea o global (primera copia de un tester) |
| #23 | `claude/paso7-elegir-apps` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (23 dic); sin probar en el Vivo | Paso 7: elegir de dos listas (apps del usuario y del sistema, con buscador) las apps que se quieren blindar. Refuerzo de los intocables en la PR 24 |
| #24 | `claude/project-thread-g0pq75` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (23 dic) | Copia del Xiaomi 18 Pro Max de un tester en `docs/pruebas/copias-testers.md` y refuerzo del paso 7: los intocables nunca salen en las listas para añadir apps |
| #25 | `cursor/licencia-gpl-3-6a82` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | Licencia GNU GPL v3.0 y repositorio público (`LICENSE`, README y `AGENTS.md`) |
| #26 | `cursor/apk-digest-size-36e1` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | Integridad de los APK de GitHub: tamaño anunciado y SHA-256 (`digest`). Sin huella no se descarga ni se instala |
| #27 | `cursor/backup-intro-texto-4654` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | Texto `backup.intro`: qué guarda la copia y qué no, en español e inglés |
| #28 | `cursor/cache-github-releases-ff2a` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | Caché de `releases/latest` de GitHub (6 horas, luego `If-None-Match`) |
| #29 | `cursor/comprobar-tras-actualizar-1041` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | «Comprobar tras actualizar»: cruza el historial con el móvil y puede volver a aplicar lo seleccionado pasando por el verificador |
| #30 | `cursor/guide-language-support-f08b` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic) | Guías ilustradas en inglés; si falta una traducción, se muestra el español |
| #31 | `cursor/wireless-pairing-code-81d8` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic); sin probar con un móvil real | Paso 2: «Conectar sin cable» con código de emparejamiento (sin QR) |
| #32 | `cursor/grok-theme-7ec1` | rama de la PR 1 | **Fusionada** en la rama de la PR 1 (24 dic, 05:47 hora de Madrid, `eb88753`) | Quinto tema oscuro Grok y `resumeWireless` se borra al volver a Conectar o al Continuar en el paso 2 |

## Notas de las fusiones

- 24 dic: las PR 25 a 32 se fusionaron en la rama de la PR 1. El extremo de esa rama es `eb88753`.
  `main` sigue solo con el README. No fusionar a `main` ni publicar nada sin DeividT.
- 23 dic: la PR 24 (copia del Xiaomi y refuerzo de los intocables del paso 7) se fusionó en la
  rama de la PR 1.
- 22 dic: la PR 19 corrige las cifras del informe y los permisos del paso 7 que OriginOS no guarda.
  Probada en el Vivo y fusionada; después, la 21 y la 20.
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

## Pendientes ya resueltos

- ~~Opcional: marcar en el perfil de Vivo los appops que OriginOS ignora, para que la capa 3 no los
  intente en cada limpieza.~~ **Hecho en la PR 8** (`antigravity/vivo-report-layer3`), junto con el
  desbloqueo del informe final (paso 9) para fallos rechazados por la ROM, superados o ya
  verificados en vivo. Fusionada y probada en el Vivo el 21 dic.
- ~~Repetir las capturas de `docs/capturas/`.~~ **Hecho en la PR 12**, con el logo y el tema Tinta.

## Turnos anteriores (el más reciente arriba)

| Fecha | Agente | Rama | Qué se hizo | Qué queda |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-24 | Cursor | `cursor/wireless-pairing-code-81d8` | Paso 2 según la especificación de Lucía. Tras la revisión: `check_device` agrupa USB+Wi-Fi por `ro.serialno`; si se pierde la Wi-Fi después de Continuar se abre el modo sin cable; la copia conserva transporte y serial de hardware; la sesión guarda `connection.json`. README: `profiles/*/guides/en/` | Fusionada en la PR 31. Falta probarla con un móvil real |
| 2026-12-23 | Claude | `claude/project-thread-g0pq75` | Revisada la segunda copia de un tester (Xiaomi 18 Pro Max `2611FPNFAG`, HyperOS 4 europea): limpia, solo lecturas y «sin perfil», como debe. Apuntado en `docs/pruebas/copias-testers.md` lo útil para un perfil HyperOS; PR 22 pasada al historial. Revisada y fusionada la PR 23 (con el OK de Detri) y, en la PR 24, refuerzo del paso 7: intocables y capas de recursos se quitan antes de repartir las apps en las dos listas (prueba `untouchable_is_never_offered_even_if_not_listed_as_system`) | Revisión de Detri; decidir si se hace perfil de Xiaomi |
| 2026-12-22 | Claude | `claude/paso7-elegir-apps` | PR 23, a petición de Detri: el paso 7 ya no pide escribir el paquete. «Añadir más apps» tiene dos listas desplegables (usuario y sistema) con buscador; las prepara el núcleo (`user_apps` y `system_apps` en `NotifPlan`) con lo que hay ahora en el móvil y solo acepta lo que sale en ellas. Ahora se pueden añadir apps del sistema, menos los intocables. Decisión de Detri: en Novato, solo apps del usuario. Nombres de apps conocidas en `ui/src/state/appNames.ts` | Revisión de Detri y prueba en el Vivo. |
| 2026-12-22 | Claude | `claude/project-thread-iuc0cy` | Fusionada la PR 20 en la rama de la PR 1, a petición de Detri. Solo chocaba este archivo; sin cambios de código propios | Pruebas de Detri con los dos instaladores; `main`, cuando Detri lo pida |
| 2026-12-22 | Claude | `claude/project-thread-g0pq75` | PR 21, a petición de Detri: instalador aparte **Globbie Testers** (feature `testers`). `Adb` no envía ninguna escritura (21 tipos de orden, prueba exhaustiva), la copia no ofrece el paso 4, la interfaz solo tiene los pasos 1 a 3 con aviso fijo, se instala aparte (`app.globbie.testers`) y guarda en `%LOCALAPPDATA%\Globbie-testers`. CI con dos artefactos. Guía de testers, README y AGENTS.md (regla 12) al día | Revisión de Detri, probar el instalador de testers y repartirlo |
| 2026-12-22 | Claude | `claude/auditoria-opus-5-6` | Auditoría de las instrucciones para Opus 5.6 y Claude Code 2.1.354: lectura inicial más corta, historial aparte, planes ejecutados marcados como archivo y permisos de `adb` en `.claude/settings.json`. La CI pasa `fmt` y `clippy` del núcleo y Claude también puede fusionar (decisiones de Detri). Sin cambios de código ni en las secciones 3, 4 y 5 de `AGENTS.md` | Revisión de Detri; decidir si el repositorio vuelve a ser privado |
| 2026-12-22 | Claude | `claude/project-thread-bgo6vj` | Tras la prueba real del Vivo (paso 9 en PASS, sin cuelgues nuevos): el informe cuenta lo que hay ahora en el móvil y no el historial (decía 85 desactivadas y había 45), y avisos a pantalla completa, alarmas exactas y conservar permisos se escriben y leen por identidad (`appops set --uid`), porque OriginOS 7 no guarda los del paquete. No se tocan en apps con identidad compartida | `--uid` probado en el Vivo el 22 dic (14:32): tampoco se guarda, así que su perfil ya no los intenta (`notif_appops_refused_by_rom`). PR 19 fusionada |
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
