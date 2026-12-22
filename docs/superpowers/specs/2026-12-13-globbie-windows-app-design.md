# Globbie: diseño de la app de Windows

Fecha: 13 de diciembre de 2026 · Estado: borrador para aprobación de Detri

**Estado de los hitos:** hito 1 (solo lectura: preparar el PC, conectar y copia) hecho y probado con el A57. Hito 2 (limpieza del A57 en lotes de 8, con comprobaciones, historial, restauración e informe final): **hecho, pendiente de la prueba real con el A57** (guía en `docs/pruebas/hito2-limpieza-a57.md`).

## 1. Qué es y por qué

Globbie es una app de escritorio para Windows que "globaliza" un móvil Android con ROM china: lo conecta por ADB y lo deja lo más parecido posible a su versión global **sin cambiar la ROM, sin root y sin desbloquear el bootloader**. Instala las apps de Google y las herramientas libres necesarias, quita el bloqueo del instalador chino, limpia la telemetría y los servicios chinos, arregla las notificaciones y guía al usuario en los ajustes que solo se pueden hacer a mano en la pantalla del móvil.

El primer móvil soportado es el **Vivo X500 Pro Max (OriginOS 7, Android 17, MediaTek Dimensity 9600 Pro)**. Después vendrán OPPO, OnePlus, Xiaomi y realme.

**Móviles globales** (decisión de Detri, 13 de diciembre): la app también sirve para móviles que ya son globales, empezando por **Samsung con One UI**. En ellos no hay nada chino que quitar ni instalador que desbloquear: Globbie ofrece la parte que tiene sentido (copia de seguridad, limpieza de apps de la marca o del operador, notificaciones y guías). El **Samsung Galaxy A57 de Detri** es el móvil de pruebas del hito 1 (solo lectura) mientras llega el Vivo.

Hoy todo esto existe como un paquete de instrucciones para que Claude Code dirija siete subagentes (carpeta local del proyecto, fuera de git: `plan.md`, `CLAUDE.md`, `.claude/agents/01-07`, `data/*.json`, `docs/01-04`, `scripts/*.ps1|sh`). **Por qué una app:** para no depender de Claude Code con cada móvil y tener un proceso repetible y seguro que cualquiera pueda lanzar, incluida gente que no sabe qué es ADB.

## 2. Para quién

Para **principiantes** (decisión de Detri). La app tiene tres niveles de usuario que se pueden cambiar en cualquier momento desde **Ajustes › Perfil de usuario**:

| Nivel | Qué ve y qué puede hacer |
| :--- | :--- |
| **Novato** (por defecto) | Solo el camino recomendado. Una decisión cada vez, en lenguaje sencillo. Guías detalladas con ilustraciones. **Sin consola.** El Tier 3 de limpieza no se toca. |
| **Intermedio** | Consola disponible pero plegada. Puede elegir qué apps instalar y qué extras opcionales (Tier 3) quitar, con una explicación corta de cada uno. Guías algo más breves. |
| **Avanzado** | Consola abierta. Ve el comando exacto antes de ejecutarlo. Puede lanzar fases sueltas, exportar los cambios como script y exportar los registros. |

**En los tres niveles rigen las mismas reglas de seguridad** (sección 7). Ningún nivel, tampoco el Avanzado, puede tocar un paquete intocable, saltarse la copia de seguridad inicial ni desactivar el verificador.

## 3. Objetivos, no objetivos y anti-objetivos

**Objetivos (v1)**
1. Llevar a un novato desde "acabo de abrir la app" hasta "móvil globalizado y verificado" con el Vivo X500 Pro Max, siguiendo las fases 0 a 6 de `plan.md`.
2. Preparar el PC sin intervención técnica: detectar, instalar o actualizar las platform-tools oficiales de Google y resolver la conexión (USB o inalámbrica), incluido el caso de "Windows no reconoce el móvil".
3. Guiar todos los pasos manuales con diapositivas ilustradas de la interfaz del móvil y, cuando se pueda, comprobar por ADB que el paso se hizo.
4. Que todo cambio sea reversible desde la app: un cambio, un lote o todo.
5. Arquitectura por **perfiles de marca/ROM** para añadir OPPO, OnePlus, Xiaomi y realme (ColorOS, HyperOS) cargando un perfil nuevo más poca lógica propia.

**No objetivos (v1)**
- Otras marcas o modelos (la arquitectura los prevé, pero no se implementan).
- macOS o Linux (Tauri lo permitiría más adelante).
- Root, desbloqueo del bootloader o flashear ROMs.
- Descargar automáticamente desde APKMirror (ver sección 4).
- Actualizar los perfiles por internet sin reinstalar la app (queda para después; en v1 los perfiles van dentro de la app).
- Un asistente de IA dentro de la app.
- Instalador firmado digitalmente (Windows mostrará el aviso de SmartScreen; se documenta para el usuario).

**Anti-objetivos (aunque "funcione", sería un fracaso)**
- Que un novato acabe con el móvil en bucle de arranque o sin teclado, gestos, launcher o gestor de permisos.
- Que la app toque algo antes de tener la copia de seguridad inicial.
- Que se descargue algo de una fuente no oficial (webs de drivers de terceros, espejos de APK).
- Que un paquete que no está en ninguna lista se marque como "seguro" por defecto.
- Que un novato tenga que leer o escribir comandos.

## 4. Restricciones

- **Solo `user 0` y reversible:** `pm uninstall -k --user 0`, `pm disable-user --user 0`, `appops`, `settings`, `dumpsys deviceidle`. Nada que modifique `/system`.
- **Reglas inquebrantables de `CLAUDE.md`** (sección 7), convertidas en código.
- **Fuentes verificadas:** GitHub Releases oficiales de los repos de `data/apps_catalog.json` y servidores de Google. APKMirror bloquea las descargas automáticas con Cloudflare (el propio `plan.md` lo prevé), así que las apps de Google se instalan con el enlace de Play Store abierto en el móvil (un toque por app) o arrastrando el usuario un `.apk`/`.apkm`/`.apks` a la app.
- **Windows 10 (22H2) y Windows 11.** Tauri usa WebView2, que viene en Windows 11 y que el instalador de Tauri puede añadir en Windows 10.
- **Idioma:** español en la v1 (los textos se guardan aparte para poder traducir más adelante). El móvil debe estar en español, como exige `plan.md`.
- **Repositorio privado** hasta que la app esté terminada; licencia sin decidir (sección 12).
- **Hardware:** paquetes `com.qti.*` / `com.qualcomm.*` se verifican y se omiten en MediaTek.

## 5. Enfoques considerados

Por dentro los tres son iguales (motor que habla con adb, reglas de seguridad en código, perfiles de marca); cambia la tecnología de la app y de la interfaz.

| Enfoque | A favor | En contra |
| :--- | :--- | :--- |
| **A. Tauri 2: núcleo en Rust + interfaz web** (elegido) | Instalador pequeño (unos 10 MB). La interfaz web es la mejor para lo que más pesa en una app para novatos: ilustraciones de pantallas del móvil, asistente paso a paso y consola. Rust da un núcleo robusto y fácil de probar. | Rust cuesta más de leer si Detri quiere tocar el código. |
| B. .NET (C#) con WPF o WinUI | Lo más propio de Windows y cercano al PowerShell de los scripts actuales. Elevación y procesos muy directos. | Dibujar pantallas de móvil convincentes y una interfaz moderna cuesta más; instalador bastante más pesado. |
| C. Electron | Lo más fácil de programar. | Más de 100 MB y más memoria, sin ventajas sobre Tauri. |

Descartados: **Python** (sus ejecutables empaquetados dan falsos positivos en antivirus, lo que asusta a un novato) y **seguir con agentes de Claude** (es lo que se quiere dejar atrás).

**Decisión de Detri:** Tauri 2.

## 6. Cómo funciona (lo que verá el usuario)

Maquetas de referencia: [Globbie: maquetas de la app](https://claude.ai/artifact/KAep3ctyqGu8U2zM9hq1iW). Referencia de estilo dada por Detri: [Prune](https://github.com/cyb3rl00m/prune-debloater) (app Android, GPL-3: se toman ideas, **no código**).

### 6.1 Disposición general

- **Cuatro temas** a elegir en Ajustes, con los colores del logo (rojo, cian, rosa y amarillo): **Tinta** (oscuro, el de por defecto), **Viñeta** (cómic claro con contornos gruesos y trama de puntos) **Globo** (claro y redondeado) y **Recreativa** (terminal retro en un mueble de máquina recreativa de los 80: pantalla de fósforo verde, consola ámbar y botones de pulsador; dibujo propio, sin nada de juegos reales). En los cuatro el rojo es solo para peligro y el botón principal nunca es rojo. Etiquetas de riesgo: Recomendado, Opcional, Intocable con candado, Desconocido.
- **Barra lateral** con: logo, ficha del móvil (modelo, ROM, Android, SoC y si está "Soportado y probado"), los 9 pasos con su estado, el enlace a **Restaurar e historial** y el botón **Ajustes**.
- **Ajustes** (pantalla propia): **Perfil de usuario** (Novato, Intermedio, Avanzado), **Tema**, **Idioma** (igual que Windows, español o inglés) y **Accesibilidad** (tipo de letra: la del tema, lectura fácil con Atkinson Hyperlegible o la de Windows; tamaño del texto en cuatro pasos). Se guarda en `settings.json` junto al nivel y se aplica al momento. En inglés se traduce toda la interfaz; las guías del móvil, las notas de cada paquete y algunos mensajes del núcleo siguen en español por ahora.
- **Zona central** con el paso actual.
- **Consola desplegable** abajo según el nivel (sección 6.9).

### 6.2 Los 9 pasos del asistente

| Paso | Corresponde a | Puerta para avanzar |
| :--- | :--- | :--- |
| 1. Preparar el PC | nuevo | adb oficial y actualizado disponible |
| 2. Conectar el móvil | nuevo | exactamente 1 dispositivo en estado `device` |
| 3. Copia de seguridad | Fase 0 | snapshot completo y no vacío guardado |
| 4. Instalar apps | Fase 1 | InstallerX Revived y Shevery presentes, Gboard activo si se instaló, 0 fallos críticos |
| 5. Quitar bloqueo del instalador | Fase 2 | `com.vivo.appfilter` congelado, `com.android.packageinstaller` intacto, 0 crashes |
| 6. Limpieza | Fase 3 | Tier 1 y 2 aplicados, 0 intocables tocados, 0 crashes |
| 7. Notificaciones | Fase 4 | lista blanca de Doze y AppOps aplicada |
| 8. Ajustes en el móvil | Fase 5 | el usuario confirma cada guía (o la app lo comprueba) |
| 9. Informe final | Fase 6 | `PASS_READY_TO_REBOOT`; solo entonces se pide reiniciar |

El usuario puede cerrar la app y **reanudar** donde lo dejó (estado por número de serie del móvil, como `logs/state.json`).

### 6.3 Paso 1: Preparar el PC

1. **Buscar adb existente:** en el `PATH`, en `C:\platform-tools`, en el SDK de Android Studio (`%LOCALAPPDATA%\Android\Sdk\platform-tools`) y en la carpeta propia de Globbie. Leer la versión con `adb version` (línea `Version 37.0.3-…`).
2. **Saber cuál es la última:** consultando el índice oficial del repositorio del SDK de Google (el XML que usa el SDK Manager, que lista `platform-tools` con su revisión, la URL del ZIP y su suma de control). Respaldo: el enlace fijo `https://dl.google.com/android/repository/platform-tools-latest-windows.zip` y leer la versión del `source.properties` del ZIP descargado.
3. **Licencia:** Google exige aceptar el *Android Software Development Kit License Agreement* antes de descargar. La app muestra el texto y pide aceptarlo; guarda que se aceptó.
4. **Descargar, verificar e instalar:** comprobar la suma de control publicada; si no coincide, no se instala. Instalar en `%LOCALAPPDATA%\Globbie\platform-tools` (sin permisos de administrador).
5. **Actualizar una copia antigua:** si es una copia suelta (p. ej. `C:\platform-tools`), se actualiza en su sitio guardando la anterior; si es la de Android Studio, **no se toca** (la gestiona Studio) y Globbie usa la suya.
6. **Evitar choques:** antes de arrancar, detener cualquier servidor adb de otra versión (`adb kill-server` con el adb que esté en marcha), porque dos versiones distintas se pisan.

### 6.4 Paso 2: Conectar el móvil

Siempre es el primer paso guiado, con dos caminos (recomendado USB cuando haya cable, porque instalar muchas apps es más estable):

- **USB:** diapositivas para activar Opciones de desarrollador (7 toques en "Número de compilación"), activar Depuración USB, Depuración inalámbrica e Instalación mediante USB, desactivar Verificar aplicaciones por USB, conectar un cable de datos y aceptar el aviso RSA marcando "Permitir siempre". La app espera y detecta sola el móvil (`adb devices -l`), incluido el estado `unauthorized`.
- **Inalámbrica:** la app muestra un **código QR** que el móvil escanea desde *Depuración inalámbrica › Vincular dispositivo con código QR* (como Android Studio), localiza el servicio por mDNS y ejecuta `adb pair` + `adb connect`. Respaldo: el usuario escribe IP:puerto y el código de 6 dígitos. PC y móvil en la misma Wi-Fi. Con Android 17 y platform-tools 37 llega la nueva depuración inalámbrica de Google ("ADB Wifi 2"), que el móvil desactiva sola en redes que no considera de confianza: la guía lo explica.
- **Si Windows no reconoce el móvil:** desde Android 10 los móviles se anuncian a Windows 10/11 de forma que Windows instala solo el driver ADB (WinUSB), y adb lo admite desde la 29.0.6, así que con Android 17 lo normal es no necesitar nada. La app detecta el caso "Windows ve un dispositivo Android pero adb no" (enumerando los dispositivos USB conectados) y guía la solución: cable de datos, modo USB, volver a autorizar, revocar autorizaciones. **Último recurso:** el Google USB Driver oficial (del repositorio del SDK de Google), instalado con elevación y con guía paso a paso. **Nunca** drivers de webs de terceros: Vivo no publica un driver ADB oficial. **Samsung sí lo publica** (Samsung Android USB Driver, en `developer.samsung.com/android-usb-driver`): para un Samsung, ese es el último recurso en lugar del de Google (decisión de Claude, porque es la web oficial del fabricante).
- **Elegir la guía:** antes de conectar no se sabe qué móvil es, así que el paso muestra un selector "¿Qué móvil tienes?" (Vivo, Samsung…) y carga la guía de ese perfil. En Samsung la guía avisa de que, si Depuración USB sale en gris, hay que desactivar el **Bloqueador automático** (Ajustes › Seguridad y privacidad), que bloquea las órdenes por USB.

### 6.5 Paso 3: Copia de seguridad (Fase 0)

Equivalente a `scripts/preflight_snapshot.ps1`, ampliado: modelo, marca, dispositivo, Android/SDK, compilación, SoC (MediaTek vs Qualcomm), ABI, listas de paquetes (todos, deshabilitados, de terceros), IMEs, teclado predeterminado, **todos los ajustes que la app vaya a cambiar con su valor actual** (incluido "sin valor") y estado de GMS, Play Store, Gboard y `com.vivo.appfilter`. Con esto la app decide qué perfil aplica (sección 8) y si el móvil está soportado. Sin copia guardada, ningún paso posterior se habilita.

### 6.6 Paso 4: Instalar apps (Fase 1)

- **Herramientas de GitHub** (13 repos de `apps_catalog.json`, incluido MiCTS + VISTrigger con sus dos APK): API de GitHub Releases (`releases/latest`), elección del asset con `asset_prefer_regex` / `asset_exclude_regex` del catálogo (arm64-v8a o universal, sin debug, x86 ni armeabi-v7a). Verificar que cada archivo es un ZIP real (`PK\x03\x04`) y pesa más de 100 KB. Si un repo falla, se informa y se sigue con los demás.
- **Apps de Google:** comprobar cuáles faltan con `pm list packages`. Tras activar *Gestión de servicios básicos de Google*, abrir en el móvil `market://details?id=<paquete>` por ADB para que el usuario solo pulse "Instalar"; la app detecta cuándo queda instalada. Alternativa: el usuario arrastra el `.apk`/`.apkm`/`.apks` a la app. Si falta Play Store, guiar para instalarla desde la V-Appstore.
- **Instalar:** `adb install -r` (reintento con `-t` si `INSTALL_FAILED_TEST_ONLY`; si `INSTALL_FAILED_USER_RESTRICTED`, guía para "Instalación mediante USB"); paquetes divididos con `adb install-multiple -r`.
- **Gboard:** `ime enable` + `ime set` y verificar `default_input_method`.
- Intermedio y Avanzado pueden desmarcar apps; Novato instala las de prioridad 1 y 2.
- **Apps opcionales** (no se instalan si el usuario no las marca, en ningún nivel). La primera es la **grabación de llamadas** (petición de Detri): el marcador chino de Vivo graba llamadas y el global no, así que quien quiera esa función tiene una alternativa libre.
  - **ShizuCallRecorder** (`kitsumed/ShizuCallRecorder`, paquete `com.kitsumed.shizucallrecorder`, GPL-3, Android 11+, probado por su autor en Android 17; también en F-Droid). Necesita Shizuku, y Shevery ya está en el catálogo; que funcione con Shevery se confirma en el móvil real.
  - **CallVault** (`madkongo/CallVault`, `com.baba.callvault`, asset `CallVault.apk`, solo arm64) como alternativa sin Shizuku: empareja consigo misma por depuración inalámbrica y necesita las Opciones de desarrollador encendidas y conectarse a una Wi-Fi tras cada reinicio. **Solo se ofrece en Avanzado y con un aviso** (decisión de Detri): el autor original lo señala como fork hecho casi todo con IA, sin revisar y con problemas de licencia, y corre con permisos de `shell`, casi como root. Las dos opciones son excluyentes: se instala una u otra.
  - Antes de instalarla, la app muestra un aviso: grabar llamadas puede exigir el consentimiento de la otra persona según el país.

### 6.7 Pasos 5 a 7: instalador, limpieza y notificaciones

Mismos comandos que `plan.md` y los agentes 05, 04 y 06, con estos añadidos:

- **Pantalla "Revisar cambios"** antes de aplicar nada: lista de cambios, cada uno con "Qué hace" y, desde Intermedio, "el comando exacto" y cómo deshacerlo. Botón "Mantener" para excluir un paquete. Los intocables aparecen bloqueados.
- **Limpieza por niveles** en tarjetas numeradas: Tier 1 y 2 incluidos (13 + 19 paquetes en MediaTek si están instalados), Tier 3 opcional (solo Intermedio/Avanzado, con elección por paquete), Tier 4 se conserva.
- **Estrategia de 4 capas** por paquete (uninstall → disable-user → appops ignore → registro para mitigación manual con ShizuWall y Bienestar Digital), en lotes de máximo 8, con comprobación tras cada lote.
- **Leer el estado real después de cada cambio** (el paquete desaparece de `pm list packages`, el ajuste tiene el valor esperado) antes de darlo por hecho.
- **Notificaciones:** detectar las apps instaladas de `default_pem_whitelist_candidates` y permitir añadir otras (bancos, mensajería); aplicar Doze + AppOps; generar la lista de "4 reglas manuales" de OriginOS para cada app y llevarla al paso 8.

### 6.8 Paso 8: Ajustes en el móvil (Fase 5)

Cada guía de `docs/01-manual-ui-steps.md` y `docs/02-china-rom-alternatives.md` se convierte en una **secuencia de diapositivas**: ilustración de la pantalla del móvil con la zona a tocar marcada, 2 o 3 frases y, cuando el sistema lo permite:

- **Abrir la pantalla exacta por ADB** (p. ej. `am start -a android.settings.APPLICATION_DEVELOPMENT_SETTINGS`).
- **Comprobar sola que el paso se hizo** con una orden ADB y su valor esperado (teclado predeterminado, motor TTS, launcher predeterminado, etc.).
- Lo que no se puede comprobar (Autostart, Inicio asociado, candado en Recientes) lo marca el usuario como hecho.
- Pasos de espera (consolidar el launcher 10 a 30 minutos en reposo) con cuenta atrás.

Las ilustraciones **las dibuja Claude** como SVG/HTML imitando OriginOS en español; no hace falta que sean capturas reales, basta con que guíen bien por los menús (decisión de Detri). Cada perfil de marca tiene su propio juego.

### 6.8 bis Comprobar tras una actualización (OTA)

Decisión de Claude, porque `docs/04-ota-maintenance-checklist.md` es parte del plan: en un móvil ya globalizado la app ofrece "Comprobar tras actualizar". Repite la copia de seguridad, compara con el historial, muestra qué paquetes o ajustes ha devuelto la OTA (por ejemplo `com.vivo.appfilter` reactivado) y vuelve a aplicarlos pasando por el mismo verificador.

### 6.9 Consola y registros

- Cada comando, con hora, salida, código de salida y paso al que pertenece, se guarda en `%LOCALAPPDATA%\Globbie\sessions\<serial>\<fecha>\` (equivalente a `logs/`).
- Novato: consola oculta. Intermedio: plegada ("Consola · N registros"). Avanzado: abierta. Todos pueden exportar los registros para pedir ayuda.

### 6.10 Restaurar e historial

- Historial de todas las acciones por sesión y lote, con "Deshacer" por cambio, por lote y "Restaurar todo".
- **Al deshacer se usan los valores guardados en la copia inicial** (p. ej. un ajuste que no existía se borra), no valores fijos como hacen hoy `emergency_rollback.ps1` y el agente 07.
- Aviso destacado: restaurar **antes de reiniciar** si algo va mal.
- Funciona mientras el móvil responda por ADB. El historial se guarda en el PC y sirve entre sesiones y tras reinicios.
- **Qué devuelve "Restaurar todo"** (decisión de Claude): todo lo que Globbie cambió en el sistema: limpieza, bloqueo del instalador, Doze y AppOps, y el teclado predeterminado original. Las apps que instaló Globbie se quedan, salvo que el usuario marque "Desinstalar también las apps que instaló Globbie". El orden importa: primero se reactiva y se pone como predeterminado el teclado original, y solo después se quita Gboard, para no dejar el móvil sin teclado.
- La **copia original** (la de la primera sesión con ese móvil) nunca se sobrescribe; cada sesión posterior guarda además su propia copia.

## 7. Seguridad: las reglas de `CLAUDE.md` como código

Un módulo **verificador** independiente que todo cambio debe atravesar (equivalente al agente 02). Sus reglas no dependen del nivel ni se pueden desactivar desde la interfaz.

**Antes de aplicar (pre-check):**
1. Rechazar cualquier paquete de `critical_bootloop_and_permissions`, `critical_ui_hardware_originos`, `critical_google_gms` y, en Snapdragon, `conditional_hardware_keep` (lista del perfil + lista común).
2. `com.vivo.appfilter`: solo `pm disable-user --user 0`; nunca `uninstall`.
3. `com.vivo.browser`: solo si hay otro navegador instalado.
4. Cualquier teclado (`inputmethod`, `ime`, `sogou`, `baidu.input`): solo si Gboard u otro teclado válido es ya el predeterminado.
5. Paquetes `com.qti.*`/`com.qualcomm.*`: omitir si no existen o si el SoC es MediaTek.
6. **Desconocido nunca es seguro:** un paquete que no está en el perfil no se puede preseleccionar.
7. Sin copia inicial, ninguna escritura.
8. **Solo se actúa sobre paquetes de las listas del perfil** (decisión de Claude para la v1): no hay un explorador para quitar a mano paquetes desconocidos, en ningún nivel.

**Después de cada lote (post-check):** `pm path` de los paquetes vitales, ninguno en `pm list packages -d`, `pidof com.android.systemui`, `default_input_method` válido, y `logcat -d -b crash` sin crashes repetidos de `system_server`, `com.android.systemui`, `com.android.packageinstaller`, `permissioncontroller` o `com.vivo.upslide`.

**Alerta roja:** detener todo, **no reiniciar**, mostrar "Algo no va bien" y ofrecer "Restaurar el último lote" o "Restaurar todo" de inmediato.

**Bases externas:** si en el futuro se usa la base comunitaria UAD-ng (GPL-3, la que usan Canta y Prune) para descripciones, **las reglas del perfil siempre ganan**.

Cruce hecho el 13 de diciembre entre las listas de Vivo y UAD-ng:
- **Limpieza (Tier 1 a 4):** todos los paquetes están en UAD-ng como "Recommended". Coinciden.
- **Intocables:** nuestra lista es bastante más prudente. UAD-ng marca como "Recommended" quitar `com.vivo.abe`, `com.vivo.upslide`, `com.vivo.sps`, `com.vivo.safecenter`, `com.bbk.theme`, `com.vivo.daemonService`, `com.vivo.globalanimation`, `com.vivo.audiofx`, `com.vivo.vibrator4d`, `com.vivo.motionrecognition`, `com.vivo.musicwidgetmix` y otros; como "Expert", `com.iqoo.secure` y `com.bbk.launcher2`. Esas descripciones son de versiones anteriores de OriginOS/Funtouch y no de OriginOS 7 en Android 17, así que se mantienen intocables.
- **Avisos útiles de UAD-ng** que el perfil recoge como notas: quitar `com.bbk.iqoo.logsystem` rompe el sistema de versiones de prueba; `com.vivo.pushservice` necesita Google Play Services.
- Cada choque se revisa en la primera sesión con el móvil real (sección 10) antes de mover un paquete de lista.

## 8. Perfiles de marca y ROM

```
profiles/
  _common/          intocables genéricos de Android y Google, apps de Google
  vivo-originos7/
    profile.json    reglas de coincidencia (marca, ro.product.*, Android, ROM) y estado "probado"
    packages_blacklist_untouchable.json
    packages_debloat.json
    system_settings_flags.json
    apps_catalog.json
    guides/*.json   pasos de cada guía: texto, ilustración, intent opcional, comprobación opcional
    illustrations/*.svg
```

- Los JSON parten de los de `data/` de la carpeta local, con el mismo formato salvo lo imprescindible.
- **Las listas actuales son teóricas** (Detri, 13 de diciembre): no se han probado en un X500 Pro Max. El perfil nace con `"probado": false` y la app lo muestra como "en pruebas" hasta que pase la validación con el móvil real (sección 10). Mientras tanto, solo Detri lo usa.
- **Coincidencia del perfil** (decisión de Claude): mismo modelo, OriginOS 7 (cualquier compilación) y Android 17 = soportado. Otra versión mayor de Android u OriginOS = modo solo lectura hasta revisar el perfil, porque una actualización grande puede cambiar qué paquetes son vitales.
- Un móvil que no coincide con ningún perfil entra en **modo solo lectura**: copia de seguridad e informe, sin cambios, y el aviso "Este móvil todavía no está soportado".
- **Perfil `samsung-oneui`** ("Samsung · One UI 9", Android 17, se reconoce por `ro.product.brand=samsung` y `ro.build.version.oneui` 9xxxx). Sin ajustes de instalador. **Revisado con la copia real del A57** (13 de diciembre: 47 órdenes de lectura, todas bien, perfil reconocido): modelo SM-A576B confirmado; intocables propios ampliados con los que UAD-ng marca como "Unsafe" en Samsung (p. ej. `com.samsung.android.kgclient`, que bloquea el móvil si se quita) y listas de limpieza escritas con los paquetes que existen en ese móvil: Tier 1 telemetría y autoinstaladores, Tier 2 apps ocultas de fábrica, Tier 3 apps opcionales (Bixby, Samsung Pass, apps de Google…) y Tier 4 lo que se mantiene aunque UAD-ng lo permita (Bloqueador automático, Dolby Atmos, Knox). Siguen siendo teóricas hasta probarlas.
- **Lección del móvil real:** en el A57 el instalador de paquetes es `com.google.android.packageinstaller` (no existe `com.android.packageinstaller`). Se añadió a `_common` junto con otros paquetes básicos de Android que UAD-ng marca como "Unsafe" (`com.android.shell`, telefonía, red…), así que también protegen al Vivo. Con Android 16 (One UI 8.5) el móvil queda en solo lectura, como cualquier versión no revisada.
- Lógica propia de cada marca (p. ej. OPPO sí permite quitar `com.oplus.appdetail`, según `docs/03`) vive en un módulo de marca pequeño; todo lo demás es datos.

## 9. Arquitectura técnica

- **Tauri 2.** Núcleo en Rust; interfaz en TypeScript con React (decisión de Claude) servida en WebView2.
- **Módulos del núcleo:** `toolchain` (platform-tools), `usb` (detección de dispositivos y drivers), `adb` (ejecución de procesos, parseo de salidas, emparejamiento), `profiles` (carga y validación de perfiles), `safety` (pre-check y post-check), `engine` (pasos, puertas, lotes, reanudación), `journal` (acciones, estado previo y forma de deshacer), `downloads` (GitHub, Google, verificación), `report` (informe final).
- **Elevación solo cuando haga falta** (instalar el driver de Google), con un proceso auxiliar y el aviso de Windows.
- **Adb siempre a través de una interfaz** que se pueda sustituir por un móvil simulado en las pruebas.
- **Instalador NSIS por usuario** generado por Tauri.

## 10. Pruebas

- **Reglas de seguridad:** pruebas unitarias en Rust por cada regla (intocables, appfilter, navegador, teclado, Qualcomm, desconocidos, sin copia), sin móvil.
- **Móvil simulado:** un adb falso con salidas grabadas del X500 Pro Max para recorrer los 9 pasos de punta a punta, incluidos fallos (paquete protegido, `unauthorized`, crash en logcat que dispara la alerta roja).
- **Interfaz:** pruebas de la capa web con Playwright (flujo Novato completo, niveles, revisar cambios, restaurar).
- **Prueba real:** solo Detri tiene el móvil. Nada se da por terminado sin una pasada real guiada con él.
- **Primer hito con el móvil real: sesión de solo lectura**, primero en el Samsung A57 de Detri (prueba la parte común: PC, conexión y copia) y después en el Vivo. La app (o un script previo) captura `getprop`, `pm list packages -f -s -d -3`, `dumpsys package` de los paquetes de las listas, `ime list -s`, ajustes de `settings list global|secure|system` y `logcat -d -b crash`. Con eso se confirman qué paquetes existen de verdad, cuáles son de Qualcomm y no están, y los choques con UAD-ng. Esas salidas se guardan como datos del móvil simulado de las pruebas.
- **Validación del perfil:** se pasa a `"probado": true` solo después de una pasada completa en el móvil real con post-check limpio y un "Restaurar todo" que deje el móvil como estaba.

## 11. Lo que queda al constructor

- Librerías concretas (crates de Rust, gestor de estado de la interfaz, estilos) y estructura de carpetas del código.
- URL exacta del índice del SDK de Google y formato de su XML; cómo detectar dispositivos USB sin driver (API de Windows o `pnputil`).
- Implementación del emparejamiento por QR (mDNS de adb o propio).
- Qué intents de Ajustes existen en OriginOS 7 para abrir cada pantalla y qué pasos se pueden comprobar por ADB; donde no, confirmación manual.
- Texto final de cada diapositiva a partir de `docs/01` y `docs/02`.
- Comprobar que cada repo de `apps_catalog.json` existe y publica APK; si alguno no, que la app lo omita y lo diga.
- Para las marcas siguientes, puntos de partida a contrastar (no para copiar código): UAD-ng, listas de HyperOS en GitHub (p. ej. BloodBlinker/hyperos-debloat), hilos de XDA sobre Vivo y AppOps, y guías de ColorOS. Todo pasa por la misma sesión de solo lectura en un móvil real antes de entrar en un perfil.

## 12. Decidido y pendiente

**Decidido por Detri:** app para principiantes; tres niveles (Novato sin consola); descargar/actualizar platform-tools oficiales; conexión USB o inalámbrica como primer paso; buscar drivers compatibles si no se reconoce; consola desplegable con todos los registros; guías paso a paso con diapositivas ilustradas por Claude; Tauri; Prune como referencia visual; repositorio privado hasta terminar; las listas son teóricas y se validarán pronto con un móvil real; marcas siguientes: OPPO, Xiaomi, OnePlus y realme; perfil para móviles globales empezando por Samsung (One UI), con el Galaxy A57 como móvil de pruebas del hito 1. Grabación de llamadas opcional: ShizuCallRecorder para todos los niveles que eligen apps y CallVault solo en Avanzado con aviso.

**Decisiones de Claude (corregibles):** USB recomendado sobre inalámbrica; driver de Google solo como último recurso y nunca webs de terceros; no tocar el adb de Android Studio; perfiles dentro de la app en v1; deshacer con valores de la copia inicial; React para la interfaz; modo solo lectura para móviles no soportados.

**Pendiente:** confirmar en el móvil real los choques entre los intocables y UAD-ng (sección 7). Licencia (al publicar: GPL-3 si se quiere libre y sin copias cerradas, MIT si da igual, propia si se quiere vender; si se incluye la base UAD-ng dentro de la app, lo más probable es que obligue a GPL-3).

### Decisiones de Claude del hito 2 (corregibles)

- La capa 3 (`appops ignore`) llega en el hito 3 con AppOps; de momento un paquete que no se deja desinstalar ni desactivar queda como «Protegido por el sistema» y se deja como estaba.
- Cualquier crash nuevo de un proceso vigilado dispara la alerta roja, aunque no se repita.
- El estado de cada paquete se lee después de cada cambio con `pm list packages <paquete>` (filtro añadido al guardián de lectura).
- Los 47 paquetes de UAD-ng: lo que rompe una función que el usuario espera va a intocables (desbloqueo facial, ubicación, pagos seguros); lo dudoso, al Tier 4; el resto, al Tier 3 para que lo elija el usuario.
- «Mantener» está en todos los niveles; el Tier 3 solo en Intermedio y Avanzado.
- Restaurar también deshace los cambios marcados como fallidos.
- El nivel lo hace cumplir el backend: el Tier 3 no se puede aplicar en Novato aunque se saltase la interfaz.
- El plan se reconstruye a partir del estado real del móvil justo antes de aplicar.
- La alerta roja se queda en pantalla hasta una restauración limpia, aunque se abra el historial.
- Solo el informe que dice «Todo en orden» autoriza a reiniciar; tras reiniciar la app, el informe dice que aún no ha comprobado nada hasta que se vuelva a aplicar o restaurar.
- Lo que se quitó antes de usar Globbie no se reinstala al restaurar.

### Decisiones de Claude del hito 3 (corregibles)

- **D1 Teclado (regla 5):** el paso 4 ofrece poner como predeterminado el Gboard oficial o cualquier Gboard ya instalado cuyo paquete termine en `com.google.android.inputmethod.latin` (el modificado de Detri). En Novato, si hay Gboard oficial, se pone ese; si no, se pregunta. El verificador de la limpieza sigue aceptando cualquier teclado predeterminado utilizable (como en el hito 2). Al restaurar, primero se reactiva y se pone como predeterminado el teclado original y solo después se quita Gboard.
- **D2 AppOps:** la copia de seguridad no guarda AppOps, así que el valor original se lee del móvil justo antes del primer cambio de ese par (paquete, operación) y se anota en el historial; una segunda pasada reutiliza el de la primera.
- **D3 Doze:** solo se añade (`+pkg`); al restaurar se quita (`-pkg`) solo si no estaba en la lista de la copia original.
- **D4 Abrir Play Store o una pantalla de Ajustes** no cambia nada en el móvil: se registra en la consola pero no en el historial.
- **D5 Capa 3 de la limpieza:** un paquete de los Tier 1 a 3 que acabó «Protegido por el sistema» recibe `RUN_IN_BACKGROUND ignore` y `RUN_ANY_IN_BACKGROUND ignore` como ajustes restaurables. Nunca a un intocable.
- **D6 Samsung:** el paso 5 sigue «No hace falta»; los pasos 4 y 7 funcionan con su catálogo; el paso 8 queda «No hace falta» si el perfil no lista guías.
- **D7 Descargas:** se guardan en `work/apks/<id>/<tag>/` y se reutilizan si la versión publicada no cambió. Sin token de GitHub (60 consultas por hora bastan para 15 repos).
- **D8 Puerta del paso 4:** InstallerX Revived y Shevery instalados, Gboard predeterminado si se eligió en este paso y ningún fallo de instalación de prioridad 1 sin explicar.
- **D9 Apps de `/data/preload`:** prueba real del 14 de diciembre: OriginOS 7 rechaza `pm uninstall` desde ADB (`DELETE_FAILED_INTERNAL_ERROR`, con o sin `--user 0`), pero `am start -a android.intent.action.DELETE -d package:<pkg>` abre la ventana de desinstalar y, al aceptarla, la app se va. Si el usuario no acepta (salta o pasan 60 s), la app se vuelve a desactivar. Vale para todos los niveles, también Novato, porque solo pide pulsar «Aceptar». Excepción pedida por Detri a la regla de «solo `user 0` y reversible»; al restaurar, si `install-existing` falla, se dice que hay que instalarla desde una tienda.
- **Reclasificación del perfil de Vivo (14 de diciembre):** las 44 apps chinas preinstaladas de `/data/preload` pasan al Tier 2 con `policy` `UNINSTALL_ON_PHONE` (no vienen en las versiones globales). El perfil sigue con `tested: false` hasta la pasada real de la guía de prueba del hito 3.
- **Ilustraciones:** los SVG de las guías usan `viewBox` 360x780.
- **Apps `UNINSTALL_ON_PHONE`:** se ofrecen mientras sigan instaladas, aunque la copia original las tenga desactivadas.
- **`keyboard_chosen`:** cuenta en cuanto se elige un teclado en el paso 4, para la puerta de ese paso.
- **Lista parcial del paso 7:** si no se puede cargar la lista completa de apps para las reglas manuales, hay una forma de continuar («Continuar con la lista parcial»), avisando de que pueden faltar apps.
- **`phone_settings_guides`** es una orden de solo lectura (no cambia nada en el móvil).
- **Base de crashes del paso 5:** se toma al inicio de la ronda, no antes de cada lote.

**Límites conocidos del hito 3:** si falla la instalación de una app, Globbie solo lo recuerda mientras está abierto; en el paso 7, las apps que Globbie no conoce salen en las listas con su nombre de paquete (ADB no da el visible); la casilla «Desinstalar también las apps que instaló Globbie» de «Restaurar todo» aparece siempre; arrastrar un `.apk`/`.apkm` real al paso 4 solo se ha probado con una simulación. «Comprobar tras actualizar» (OTA, 6.8 bis) queda fuera de este hito.
