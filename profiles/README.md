Perfiles de marca y ROM que la app lleva dentro; ver docs/superpowers/specs.

Cada subcarpeta con `profile.json` es un perfil (salvo `_common`, que guarda los
intocables genéricos de Android y Google y se suma a todos). `profile.json` indica
cómo reconocer el móvil (`match`) y qué cuatro JSON de listas cargar (`files`).
Un perfil sin `models` confirmados no puede habilitar escrituras.

Perfiles actuales:

- `vivo-originos7`: Vivo con OriginOS 7 y Android 17 (ROM china). Modelo confirmado:
  X500 Pro Max (V2602A). Listas revisadas con la copia real del X500 Pro Max del 14 de
  diciembre y cruzadas con UAD-ng; las 44 apps chinas preinstaladas (`/data/preload/`)
  van al Tier 2 y se desinstalan, porque no vienen en las versiones globales. Teóricas hasta probarlas en el móvil.
- `samsung-oneui`: Samsung con One UI 9 y Android 17 (móvil global). Modelo confirmado:
  Galaxy A57 (SM-A576B). Listas escritas con la copia real del A57 y cruzadas con
  UAD-ng; teóricas hasta probarlas en el móvil.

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

Qué hace cada acción y cómo se deshace (solo se usan estas cuatro escrituras, siempre
con `--user 0`, sin root):

| Acción | Orden | Se deshace con |
| :--- | :--- | :--- |
| Desinstalar | `pm uninstall -k --user 0` (quita la app del usuario y conserva el APK del sistema) | `cmd package install-existing --user 0` |
| Desactivar | `pm disable-user --user 0` | `pm enable --user 0` |
| Desinstalar en el móvil | `am start -a android.intent.action.DELETE -d package:<paquete>` y el usuario pulsa «Aceptar» | `cmd package install-existing --user 0` (si falla, hay que instalarla desde una tienda) |
| Protegido | One UI rechaza desinstalar y desactivar: no se cambia nada | Nada que deshacer: se queda como estaba |

Restaurar solo devuelve lo que Globbie cambió desde la copia original; lo que ya
estaba quitado antes no se reinstala.
