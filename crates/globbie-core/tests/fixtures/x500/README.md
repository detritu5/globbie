# Fixtures x500

Salidas **reales** de un Vivo X500 Pro Max (V2602A / PD2602, OriginOS 7, Android 17,
MediaTek Dimensity 9600 Pro), capturadas por Globbie en modo solo lectura el 14 de
diciembre de 2026 y limpiadas con `tools/redact_capture.py`:

- `getprop.txt`: solo propiedades de producto, compilación, SoC y `ro.vivo.*`, sin
  identificadores del aparato (serial, eSIM, IMEI, Wi-Fi, Bluetooth).
- `settings_list_*.txt`: solo claves de teclado, instalación y depuración.
- Las apps personales se llaman `com.example.userappNNN`. Conservan su nombre las de
  Google, Vivo y Android, las 44 apps chinas preinstaladas de fábrica (`/data/preload/`),
  las del catálogo de apps de los perfiles e Iceraven (cuenta como navegador alternativo).
- No hay `dumpsys package`: las pruebas generan una salida mínima.

Detalles que las pruebas usan: Google Play Services y Google Services Framework vienen
desactivados de fábrica, el teclado activo es el de Vivo (`com.vivo.ai.ime.nex`) y no hay
Chrome.

Un `.txt` por orden de `adb shell`:

- `pm_list_<flag>.txt`: `pm list packages [-s|-d|-3|-u|-f]` (`pm_list_all.txt` sin opción).
- `settings_<ns>_<clave>.txt`: `settings get <ns> <clave>`; `settings_list_<ns>.txt`: `settings list <ns>`.
- `pm_path_<paquete>.txt`: `pm path <paquete>`; si falta, las pruebas generan una salida mínima.
