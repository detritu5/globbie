# Prueba real del hito 1: solo lectura con el Samsung Galaxy A57 (y después el Vivo X500 Pro Max)

La primera prueba se hace con el **Samsung Galaxy A57** de Detri, que es un móvil global: sirve para probar la parte común (preparar el PC, conectar el móvil y hacer la copia). Cuando llegue el Vivo X500 Pro Max se repite igual eligiendo **Vivo** en el paso 2.

Guía para Detri. Dura unos 20 minutos. Necesitas el PC con Windows 10 u 11, el móvil y un cable USB de datos.

**Tranquilidad:** en este hito Globbie **no cambia nada en el móvil**. Solo ejecuta órdenes de lectura de una lista fija y cerrada. No instala, no desactiva y no borra nada. Las opciones de depuración del móvil las activas tú mismo siguiendo la guía de la app (Globbie no las toca). Su único objetivo es leer el móvil y guardar una copia para revisar las listas con datos reales.

## 1. Descargar el instalador del CI

El instalador lo construye GitHub automáticamente. Hay que iniciar sesión en GitHub con tu cuenta, porque el repositorio es privado y sin sesión no deja bajar artefactos.

1. Abre las ejecuciones del CI de la rama:
   [Actions de la rama](https://github.com/detritu5/globbie/actions?query=branch%3Aclaude%2Fproject-thread-iuc0cy)
   (también las ves en la pestaña [Checks de la PR #1](https://github.com/detritu5/globbie/pull/1/checks)).
2. Entra en la ejecución **más reciente que esté en verde** (con el check verde, no la amarilla ni la roja).
3. Baja hasta el apartado **Artifacts** y pulsa **Globbie-instalador**. Se descarga un archivo `.zip`.
4. Descomprímelo (clic derecho › Extraer todo). Dentro está `Globbie_0.1.0_x64-setup.exe`.

## 2. Instalar

1. Haz doble clic en `Globbie_0.1.0_x64-setup.exe`.
2. Windows SmartScreen avisará de que no reconoce la aplicación, porque el instalador no está firmado. Es lo esperado. Pulsa **Más información** y después **Ejecutar de todas formas**.
3. Sigue el instalador. Se instala solo para tu usuario y **no pide permisos de administrador**.
4. Abre Globbie desde el menú Inicio.

## 3. Recorrer los pasos 1 a 3 en nivel Avanzado

1. En el selector **Nivel** elige **Avanzado**. Así ves la consola con todo lo que hace la app.
2. Paso **Preparar el PC**:
   - Globbie comprueba las herramientas de Android ("Comprobando las herramientas de Android…").
   - **Si ya las tienes al día**, verás «Ya tienes la última versión (…)» y la app pasa sola al paso **Conectar el móvil**. No tienes que pulsar nada. Si no ha podido saber cuál es la última, verás «No he podido saber cuál es la última; usaré la que tienes» y también sigue sola.
   - **Si no las tienes o hay una versión más nueva** («No tienes las herramientas de Android» o «Tienes la … y hay una nueva (…)»), aparece la **Licencia de las herramientas de Android**. Léela, marca **Acepto** y pulsa **Descargar**. Al terminar la descarga, la app pasa sola al paso **Conectar el móvil**.
3. Paso **Conectar el móvil**:
   - Arriba de la guía, en **¿Qué móvil tienes?**, elige **Samsung** (o **Vivo** con el Vivo).
   - **Con el Samsung A57:** en el móvil abre Ajustes, baja hasta el final y entra en Acerca del teléfono › Información de software. Toca 7 veces **Número de compilación** hasta ver «Modo de desarrollador activado». Vuelve a Ajustes: al final de la lista aparece **Opciones de desarrollador**; entra y activa **Depuración USB**. Si sale en gris o no te deja, desactiva el **Bloqueador automático** en Ajustes › Seguridad y privacidad › Bloqueador automático (puedes volver a activarlo al terminar la prueba).
   - **Con el Vivo:** en el móvil: Ajustes › Gestión del sistema › Acerca del teléfono › Información de software, toca 7 veces **Número de compilación**, y en Opciones de desarrollador activa **Depuración USB**. Para esta prueba es lo único que hace falta: **Depuración inalámbrica**, **Instalación mediante USB** y **Verificar aplicaciones por USB** las usaremos más adelante; si te pide iniciar sesión en la cuenta vivo, sáltalo por ahora.
   - Conecta el cable de datos. En el móvil aparece el aviso de depuración USB («¿Permitir depuración USB?»): marca **Permitir siempre desde este ordenador** y pulsa **Permitir**.
   - Usa **Siguiente** y **Hecho** en la guía. No tienes que escribir nada en el PC: Globbie detecta el móvil sola.
   - Cuando salga "Conectado: …", pulsa **Continuar**.
4. Paso **Copia de seguridad**:
   - Pulsa **Hacer la copia**. Puede tardar unos minutos ("Leyendo el móvil…"); no la cierres aunque parezca parada.
   - Al terminar verás un resumen con el móvil, ROM, Android, SoC, apps y perfil. Con el A57 en Android 17 el perfil sale como **Soportado · en pruebas** (en Avanzado, «Perfil: samsung-oneui»); si el A57 sigue en Android 16, saldrá «Versión no soportada todavía: Android 16 no está soportado todavía…». Las dos cosas son normales en esta prueba: la copia se hace igual.
   - Pulsa **Exportar para revisar** y guarda el archivo `.zip` donde quieras.
   - **Exporta la copia antes de cerrar la app.**

## 4. Enviar el resultado

Envía el `.zip` exportado **en el hilo del proyecto**. Con él se revisará:

- El **modelo real** del móvil (`ro.product.model`).
- Las **propiedades de la versión de la ROM** (One UI u OriginOS), para ajustar cómo se reconoce.
- **Con el Samsung:** qué apps de Samsung, Microsoft o del operador trae, para escribir su lista de limpieza.
- **Qué paquetes de las listas existen** de verdad en el móvil y cuáles no.
- **Con el Vivo:** cuáles de Qualcomm faltan (`com.qti.*` y `com.qualcomm.*`).
- Los **choques con UAD-ng** (sección 7 del diseño): paquetes que nuestras listas dejan intocables y UAD-ng marca como quitables. Cada uno se revisa con tu móvil antes de mover nada de lista.

## Si algo falla

- **El móvil no aparece:** usa un cable de datos (algunos solo cargan), prueba otro puerto USB, desbloquea el móvil y acepta el diálogo de depuración USB.
- **Depuración USB sale en gris en el Samsung:** desactiva el Bloqueador automático (Ajustes › Seguridad y privacidad › Bloqueador automático) y vuelve a Opciones de desarrollador.
- **Windows no reconoce el Samsung:** lo normal es que Windows instale el driver solo. Si no, el driver oficial de Samsung está en [developer.samsung.com/android-usb-driver](https://developer.samsung.com/android-usb-driver). Nunca lo bajes de otras webs.
- **Sale «Mira el móvil y pulsa Permitir (marca Permitir siempre)» y el móvil no lo recuerda o no deja de pedirlo:** en Opciones de desarrollador pulsa "Revocar autorizaciones de depuración USB", desconecta el cable, vuelve a conectarlo y acepta el diálogo con **Permitir siempre**.
- **Hay dos dispositivos conectados:** Globbie no te deja seguir («Hay 2 dispositivos conectados. Deja solo el móvil que quieres globalizar»). Desconecta el otro móvil o el emulador, y si el mismo móvil está por USB y por Wi-Fi, deja solo uno.
- **No sale la licencia:** verás «No he podido cargar la licencia de Google. Inténtalo más tarde.». La app necesita llegar a los servidores de Google para mostrar la licencia. Comprueba la conexión a internet (sin portal de Wi-Fi ni proxy) y vuelve a abrir el paso.
- **La descarga falla:** verás «No se ha podido descargar. Tu versión anterior sigue funcionando.» y el botón **Reintentar**. Comprueba la conexión a internet y púlsalo. Si ya tenías herramientas, siguen funcionando.
- **La copia falla:** verás «No se ha podido hacer la copia.» y el botón **Reintentar**. Si vuelve a fallar, pulsa **Exportar registros para pedir ayuda** y envía ese zip en el hilo.
- **Cualquier otra cosa:** cuando algo falla, debajo del aviso sale **Exportar registros para pedir ayuda** (en cualquier nivel); en la consola también está **Exportar registros**. Envía ese zip en el hilo.
