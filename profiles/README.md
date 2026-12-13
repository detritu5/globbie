Perfiles de marca y ROM que la app lleva dentro; ver docs/superpowers/specs.

Cada subcarpeta con `profile.json` es un perfil (salvo `_common`, que guarda los
intocables genéricos de Android y Google y se suma a todos). `profile.json` indica
cómo reconocer el móvil (`match`) y qué cuatro JSON de listas cargar (`files`).
Un perfil sin `models` confirmados no puede habilitar escrituras.
