# Copias de los testers

Registro de las copias (zip de «Exportar para revisar») que mandan los testers con **Globbie Testers**.
Los zip no van al repositorio: Detri los guarda en la carpeta `Testers` del proyecto en su PC (y hay
copia en los archivos del proyecto de Claude, `globbie/testers/`). Aquí solo se apunta lo que se aprende de
cada una.

| Fecha | Móvil | ROM | Perfil que eligió Globbie | Lo que se aprende |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-22 | OPPO Find X10 Pro Max, `CPH2913` (`CPH2913EEA`, MediaTek MT6995) | ColorOS 17.0.2 **europea** (`EUEX`, `CPH2913_17.0.2.301(EX01)`), Android 17 | «OPPO / OnePlus · ColorOS 17 (China)», soportado en pruebas. **Era un error**: corregido con la regla de región del perfil (PR 22) | Ver abajo |

## OPPO Find X10 Pro Max europeo (22 dic 2026)

- Zip limpio: 312 órdenes, todas de lectura; serial, 75 apps de la persona, correos y usuario de Windows ocultos.
- La ROM europea **no** es la china: región en `ro.oplus.pipeline.region` = `EUEX` y
  `ro.oplus.image.my_region.type` = `EUEX_all`; `ro.build.product` acaba en `EEA`. Desde la PR 22 el perfil
  `oppo-coloros` exige región china (`CN`) cuando el móvil la dice.
- Instalador: `com.google.android.packageinstaller` (como Samsung). **No tiene** `com.oplus.appdetail`, el
  verificador chino: el paso 5 de la ROM china no le hace falta.
- Ajustes del verificador: `package_verifier_enable` no existe, `verifier_verify_adb_installs=1`,
  `package_verifier_user_consent=1`.
- De las listas de la ROM china existen en este móvil: 10/32 del tier 1, 15/79 del tier 2, 27/68 del tier 3,
  24/35 del tier 4 y 27/46 intocables de OPPO (`com.oplus.appplatform`, `com.oplus.smartengine` y
  `com.oplus.metis` sí están).
- La persona ya tenía desactivadas, entre otras, `com.coloros.phonemanager`, `com.heytap.browser`,
  `com.heytap.market`, `com.oplus.games`, `com.oplus.themestore` y Gboard.
