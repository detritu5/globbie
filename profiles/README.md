Perfiles de marca y ROM que la app lleva dentro; ver docs/superpowers/specs.

Cada subcarpeta con `profile.json` es un perfil (salvo `_common`, que guarda los
intocables genéricos de Android y Google y se suma a todos). `profile.json` indica
cómo reconocer el móvil (`match`) y qué cuatro JSON de listas cargar (`files`).
Un perfil sin `models` confirmados no puede habilitar escrituras.

Perfiles actuales:

- `vivo-originos7`: Vivo con OriginOS 7 y Android 17 (ROM china). Listas teóricas.
- `samsung-oneui`: Samsung con One UI 9 y Android 17 (móvil global). Solo reconoce
  el móvil y guarda la copia: listas de limpieza vacías hasta revisar la copia del
  Galaxy A57.

Las claves de las listas de intocables son las mismas en todos los perfiles aunque
alguna lleve el nombre de Vivo (`critical_ui_hardware_originos` = interfaz y hardware
de la ROM de la marca).
