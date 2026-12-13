# Fixtures a57

Salidas **reales** de un Samsung Galaxy A57 (SM-A576B, One UI 9, Android 17, CSC EUX),
capturadas por Globbie en modo solo lectura el 13 de diciembre de 2026 y limpiadas con
`tools/redact_capture.py`:

- `getprop.txt`: solo propiedades de producto, compilación, SoC y CSC (sin serial,
  IMEI, Wi-Fi ni Bluetooth).
- `settings_list_*.txt`: solo claves de teclado, instalación y depuración.
- Las apps de terceros que no son de Google, Samsung, Microsoft o Facebook se llaman
  `com.example.userappNNN` en todas las salidas.
- No hay `dumpsys package`: las pruebas generan una salida mínima.

Mismo formato que `../x500/README.md`.
