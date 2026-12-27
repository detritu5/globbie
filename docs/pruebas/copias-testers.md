# Copias de los testers

Registro de las copias (zip de «Exportar para revisar») que mandan los testers con **Globbie Testers**.
Los zip no van al repositorio: Detri los guarda en la carpeta `Testers` del proyecto en su PC (y hay
copia en los archivos del proyecto de Claude, `globbie/testers/`). Aquí solo se apunta lo que se aprende de
cada una.

| Fecha | Móvil | ROM | Perfil que eligió Globbie | Lo que se aprende |
| :--- | :--- | :--- | :--- | :--- |
| 2026-12-22 | OPPO Find X10 Pro Max, `CPH2913` (`CPH2913EEA`, MediaTek MT6995) | ColorOS 17.0.2 **europea** (`EUEX`, `CPH2913_17.0.2.301(EX01)`), Android 17 | «OPPO / OnePlus · ColorOS 17 (China)», soportado en pruebas. **Era un error**: corregido con la regla de región del perfil (PR 22) | Ver abajo |
| 2026-12-23 | Xiaomi 18 Pro Max, `2611FPNFAG` (`madrid`, Snapdragon `SM8975`) | HyperOS 4 **global europea** (`OS4.0.7.0.XEOEUXM`, región `eea`, España), Android 17 | Sin perfil (no hay perfil de Xiaomi): correcto, solo lectura | Ver abajo |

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

## Xiaomi 18 Pro Max europeo (23 dic 2026)

- Zip limpio: 32 órdenes, todas de lectura; serial, 121 apps de la persona y usuario de Windows ocultos.
  Detalle para mejorar: en el registro de cuelgues (`logcat -d -b crash`) la traza de una app renombrada
  conserva sus clases Java, que dejan adivinar qué app es. Corregido en la PR 35.
- Globbie no tiene perfil de Xiaomi y lo dijo así («sin perfil»), sin confundirlo con otra marca.
- Propiedades para un futuro perfil HyperOS: `ro.mi.os.version.name` = `OS4.0`,
  `ro.mi.os.version.incremental` = `OS4.0.7.0.XEOEUXM`, `ro.miui.build.region` = `eea`,
  `ro.miui.region` = `ES`, `ro.product.mod_device` = `madrid_eea_global`. En `XEOEUXM`, las letras 4.ª y 5.ª
  son la región: `EU` Europa, `MI` global y `CN` China.
- Instalador: `com.google.android.packageinstaller` y `com.miui.global.packageinstaller`; no hay
  `com.android.packageinstaller` ni `com.miui.packageinstaller` (el chino). Ajustes:
  `package_verifier_user_consent=1`, `package_verifier_state=1`, `install_non_market_apps=1`.
- Apps de Xiaomi presentes (121 con `com.miui`, `com.xiaomi` o `com.mi.`), entre ellas
  `com.miui.securitycenter`, `com.miui.guardprovider`, `com.miui.analytics`, `com.miui.msa.global`
  (anuncios), `com.xiaomi.mipicks` (GetApps), `com.xiaomi.discover`, `com.xiaomi.joyose`,
  `com.miui.powerkeeper`, `com.lbe.security.miui` y `com.mi.globalbrowser`. Preinstaladas de socios en
  `/cust/app/customized` (por ejemplo `com.amazon.appmanager`) y `/product/data-app`.
- Teclado Gboard por defecto y Chrome instalado. Solo 3 apps desactivadas, de las que suelen venir así de
  fábrica (ninguna de Xiaomi).
- `cat /sys/class/power_supply/battery/*` da «Permission denied» sin root: la salud de la batería no
  se puede leer en este Xiaomi. `dumpsys media.drm` no existe.
