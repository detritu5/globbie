Perfiles de marca y ROM que la app lleva dentro; ver docs/superpowers/specs.

## Guías en inglés

El JSON de `guides/<id>.json` es el español. El inglés va en `guides/en/<id>.json`
(mismo `id` y el mismo orden de diapositivas; de cada una solo se leen `title` y `body`).
Las ilustraciones en inglés van en `illustrations/en/` con el mismo nombre de archivo
que las españolas. Si falta el JSON, un texto o un SVG en inglés, la app enseña el español.
En inglés se traducen las explicaciones; los menús del móvil se dejan como aparecen,
en español y entre «». En las ilustraciones solo cambian los rótulos de Globbie.

Cada subcarpeta con `profile.json` es un perfil (salvo `_common`, que guarda los
intocables genéricos de Android y Google y se suma a todos, y las guías `connect-usb` y
`connect-wireless` que se enseñan antes de saber qué móvil es: explican la ruta de cada marca). El perfil no lo elige el
usuario: la copia lee marca, modelo y ROM y elige el que encaja. `profile.json` indica
cómo reconocer el móvil (`match`) y qué cuatro JSON de listas cargar (`files`).
Si ninguno encaja, o el que encaja no tiene el modelo confirmado, Globbie usa `generico`
(ver «Móviles sin perfil propio»).

Perfiles actuales:

- `vivo-originos7`: Vivo con OriginOS 7 y Android 17 (ROM china). Modelo confirmado:
  X500 Pro Max (V2602A). Listas revisadas con la copia real del X500 Pro Max del 14 de
  diciembre y cruzadas con UAD-ng; las 44 apps chinas preinstaladas (`/data/preload/`)
  van al Tier 2 y se desinstalan, porque no vienen en las versiones globales. Teóricas hasta probarlas en el móvil.
- `samsung-oneui`: Samsung con One UI 9 y Android 17 (móvil global). Modelo confirmado:
  Galaxy A57 (SM-A576B). Listas escritas con la copia real del A57 y cruzadas con
  UAD-ng; teóricas hasta probarlas en el móvil.
- `honor-magicos`: Honor con MagicOS 11 y Android 17 (ROM china). Sin modelo confirmado:
  la lista se adapta al móvil y solo desactiva hasta tener la copia de un Honor real. Listas del manual de Detri del Magic 9 Pro
  Max (WKL-AN20) cruzadas con UAD-ng, XDA, Honor Club y otros scripts. YOYO se congela; el
  instalador de Honor es intocable y solo se le corta internet en el paso 5.
- `oppo-coloros`: OPPO y OnePlus con ColorOS 17 y Android 17 (ROM china). Sin modelo
  confirmado: la lista se adapta al móvil y solo desactiva hasta tener la copia de un OPPO real. Listas del manual universal de
  Detri cruzadas con UAD-ng, XDA y un script probado en ColorOS 16. Las apps del sistema de
  OPPO solo se desactivan (quitarlas rompió el panel de notificaciones en ColorOS 16); solo
  se desinstalan las apps chinas de usuario.

## Móviles sin perfil propio

El instalador principal sigue siempre después del paso 3, con cualquier móvil. Globbie Testers no:
se queda en los pasos 1 a 3. Si no hay perfil confirmado, `profiles/generic.rs` prepara uno para ese
móvil a partir de su copia:

- **Base:** el perfil de su marca, si encajan región, Android y ROM y solo falta confirmar el modelo;
  si no, `generico`.
- **Lista de limpieza:** los paquetes instalados que conocen UAD-ng (la lista de la comunidad que
  también usa Canta) o nuestras listas de cualquier marca. Todos con `DISABLE`. La lista de UAD-ng
  se descarga en el PC y no va en el repositorio. Sin internet y sin una descarga anterior, solo
  quedan los paquetes de nuestras listas y ninguno sale marcado.
- **Marcadas de entrada:** solo apps del sistema «Recomendadas» por UAD-ng que nuestras listas no
  dejen en un Tier delicado. El resto se ofrece sin marcar.
- **Nunca se ofrecen:** los intocables de todas las marcas, lo que alguna marca nuestra mantiene
  (Tier 4), lo que UAD-ng marca como Experta o No segura, lo que nadie conoce, los navegadores, las
  capas de aspecto, las apps en uso (teclado, launcher…) y las piezas de telefonía o del sistema que
  recoge `generic` en `generico/profile.json`.
- **Paso 5:** solo hace falta en ROM china. En una global sale «No hace falta».

El verificador, la copia previa, la comprobación tras cada lote y restaurar funcionan igual que con
un perfil propio.

Las claves de las listas de intocables son las mismas en todos los perfiles aunque
alguna lleve el nombre de Vivo (`critical_ui_hardware_originos` = interfaz y hardware
de la ROM de la marca).

Acción de cada paquete de limpieza (`policy`):

- Sin `policy`: `pm uninstall -k --user 0` (se deshace con `cmd package install-existing`).
- `DISABLE`: `pm disable-user --user 0` (se deshace con `pm enable`). Para apps que
  conviene dejar instaladas pero apagadas.
- `UNINSTALL_ON_PHONE`: apps preinstaladas de fábrica que no son del sistema (en Vivo, las de
  `/data/preload/`). OriginOS 7 rechaza `pm uninstall` desde ADB para ellas
  (`DELETE_FAILED_INTERNAL_ERROR`, con o sin `--user 0`), pero sí abre la ventana de Android
  para desinstalar con `am start -a android.intent.action.DELETE -d package:<paquete>`. La
  limpieza no las toca: al terminar los lotes, Globbie las abre una a una en el móvil y el usuario
  pulsa «Aceptar» (si la app está desactivada, se activa antes). Si no la acepta (o pasan 60 s),
  la app se vuelve a desactivar. El verificador aplica las mismas reglas que a `Uninstall`
  (intocables, único navegador, teclado). Se deshace con `cmd package install-existing`; si
  Android ya no tiene su APK, se dice que hay que volver a instalarla desde una tienda.
- `KEEP` / `KEEP_AND_RESTRICT`: no se quita (como mucho se limita en segundo plano).

Si One UI 9 rechaza una desinstalación ("only root can delete system app"), la app
desactiva el paquete en su lugar.

Qué hace cada acción y cómo se deshace (todo en `user 0` y sin root; nada toca `/system`).
Las tres primeras filas son las de la limpieza; las demás las usan los pasos 4, 5, 7 y 8 del hito 3:

| Acción | Orden | Se deshace con |
| :--- | :--- | :--- |
| Desinstalar | `pm uninstall -k --user 0` (quita la app del usuario y conserva el APK del sistema) | `cmd package install-existing --user 0` |
| Desactivar | `pm disable-user --user 0` | `pm enable --user 0` |
| Desinstalar en el móvil | `am start -a android.intent.action.DELETE -d package:<paquete>` y el usuario pulsa «Aceptar» | `cmd package install-existing --user 0` (si falla, hay que instalarla desde una tienda) |
| Protegido | One UI rechaza desinstalar y desactivar: no se cambia nada | Nada que deshacer: se queda como estaba |
| Ajuste (`Tweak`) | `settings put <espacio> <clave> <valor>`; solo los de `system_settings_flags.json` | Se restablece al valor de la copia inicial; si no existía, se borra con `settings delete` |
| Doze | `dumpsys deviceidle whitelist +<paquete>` | `dumpsys deviceidle whitelist -<paquete>`, solo si no estaba en la lista de la copia original |
| AppOps | `cmd appops set <paquete> <operación> allow` (paso 7: las apps propuestas y las que añada el usuario de sus listas, que nunca incluyen intocables del sistema) o `ignore` (capa 3 de la limpieza) | Se vuelve al valor que el móvil tenía justo antes del primer cambio (la copia no guarda AppOps); la segunda pasada no lo pisa |
| Permiso de avisos (paso 7, si la app lo pide) | `pm grant --user 0 <paquete> android.permission.POST_NOTIFICATIONS` | `pm revoke --user 0 …`, solo si no lo tenía |
| Avisos a pantalla completa y alarmas exactas (paso 7, si la app los pide) | `cmd appops set --uid <paquete> USE_FULL_SCREEN_INTENT allow` y `SCHEDULE_EXACT_ALARM allow`; no se toca si ya se eligió algo en Ajustes ni si la app comparte identidad con otras | Como los demás AppOps, también con `--uid` |
| No perder permisos por falta de uso (paso 7, apps de usuario) | `cmd appops set --uid <paquete> AUTO_REVOKE_PERMISSIONS_IF_UNUSED ignore`; no se toca si la app comparte identidad con otras | Como los demás AppOps, también con `--uid` |
| Datos en segundo plano con el ahorro de datos (paso 7) | `cmd netpolicy add restrict-background-whitelist <uid>`, solo UID de apps (10000-19999) | Se quita de la lista, o vuelve a la de denegadas si estaba ahí. Si la app se reinstaló con otro UID, no se toca nada |
| Congelar el verificador de la marca | `pm disable-user --user 0 <paquete>` de `installer_verifier_freeze` (Vivo: `com.vivo.appfilter`; OPPO: `com.oplus.appdetail`), nunca `uninstall` | `pm enable --user 0` |
| Cortar internet a una app | `cmd connectivity set-chain3-enabled true` + `set-package-networking-enabled false <paquete>` de `installer_network_block`; no toca el paquete (vale aunque sea intocable) | `set-package-networking-enabled true <paquete>`, y el cortafuegos vuelve a como estaba la primera vez. Android lo quita solo al reiniciar |
| Teclado | `ime enable <id>` + `ime set <id>` y se verifica `default_input_method`; solo si ya hay un teclado válido por defecto | Primero se reactiva y se pone el teclado original por defecto, y solo después se quita Gboard |
| Instalar | `adb install -r` (con `-t` si `INSTALL_FAILED_TEST_ONLY`) o `adb install-multiple -r` para `.apkm/.apks` | `pm uninstall --user 0 <paquete>`, solo si el usuario marca «Desinstalar también las apps que instaló Globbie» al restaurar todo |
| Abrir una pantalla o Play Store | `am start` con un intent o `market://details?id=<paquete>` | Nada: no cambia nada en el móvil y no entra en el historial |

### Paso 5 en una marca nueva (verificador de instalaciones)

En `system_settings_flags.json` del perfil:

- `installer_verifier_freeze`: lista de verificadores que congelar, cada uno con `package`,
  `name` (cómo se llama en pantalla, en minúscula: «la instalación segura de OPPO») y
  `refused_by_rom: true` si en un móvil real la ROM no deja desactivarlo sin root. Ejemplo
  OPPO/ColorOS: `{"package": "com.oplus.appdetail", "name": "la instalación segura de OPPO"}`.
  `com.oplus.stdsp` no es el instalador (es un servicio de seguridad que detecta Xposed): va
  en el Tier 3.
- `installer_network_block`: apps a las que cortar internet cuando la marca no deja congelar
  su verificador (Vivo: `com.android.packageinstaller`, cuyo escaneo va dentro de i Manager;
  Honor: `com.hihonor.packageinstaller`, que no se puede quitar).
- `layer3_appops_refused_by_rom`: operaciones de AppOps (`RUN_IN_BACKGROUND`,
  `RUN_ANY_IN_BACKGROUND`) que la capa del fabricante acepta sin guardar en la capa 3 de la
  limpieza (`ignore` sobre apps protegidas, visto en el Vivo X500 Pro Max con OriginOS 7).
  Si una operación aparece aquí, la capa 3 la omite sin mandarla por ADB y el informe final
  no se bloquea por sus fallos anteriores en el historial.
- `notif_appops_refused_by_rom`: permisos especiales del paso 7 (`USE_FULL_SCREEN_INTENT`,
  `SCHEDULE_EXACT_ALARM`, `AUTO_REVOKE_PERMISSIONS_IF_UNUSED`) que la ROM acepta sin guardar, ni
  por paquete ni con `--uid` (Vivo X500 Pro Max, OriginOS 7). El paso 7 no los intenta.
- El instalador del sistema (`com.android.packageinstaller`) nunca va en
  `installer_verifier_freeze`: en Vivo congelarlo deja el móvil sin arrancar y además es el que
  abre la ventana de desinstalar del paso 6.

Restaurar solo devuelve lo que Globbie cambió desde la copia original; lo que ya
estaba quitado antes no se reinstala.
