# Fixtures x500

Salidas **sintéticas** (inventadas pero verosímiles) de un Vivo X500 Pro Max con Android 17,
OriginOS 7 y MediaTek. **No son capturas reales**: la Tarea 16 las sustituye por las de un móvil real.

Un `.txt` por orden de `adb shell`:

- `pm_list_<flag>.txt`: `pm list packages [-s|-d|-3|-u|-f]` (`pm_list_all.txt` sin opción).
- `settings_<ns>_<clave>.txt`: `settings get <ns> <clave>`; `settings_list_<ns>.txt`: `settings list <ns>`.
- `pm_path_<paquete>.txt` y `dumpsys_package_<paquete>.txt`: si faltan, las pruebas generan una
  salida mínima para el paquete.
