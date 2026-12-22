# Prueba real del hito 3: Vivo X500 Pro Max, pasos 4 a 9

Esta vez Globbie recorre con el **Vivo X500 Pro Max** los pasos que faltan: instalar apps, quitar el bloqueo del instalador, limpiar (ahora también desinstalando de verdad las apps chinas de fábrica), notificaciones y ajustes a mano. **Cambia cosas en el móvil**, así que la prueba va despacio y se puede deshacer.

Guía para Detri. Dura entre 1 hora y media y 2 horas, y necesitas tener el móvil en la mano casi todo el rato. Necesitas el PC con Windows 10 u 11, el **Vivo X500 Pro Max**, un cable USB de datos y el móvil con la batería cargada.

**Cómo está tu móvil ahora (14 de diciembre), para que sepas qué es normal ver:**

- La primera limpieza ya está hecha: 72 apps desactivadas, 21 protegidas por el sistema y el informe salió en verde. De las 44 apps chinas de `/data/preload`, 43 siguen desactivadas y iQiyi ya está desinstalada.
- Los servicios de Google (Google Play Services y GSF) vienen **apagados de fábrica**.
- El teclado activo es el de Vivo. Hay un **Gboard modificado** instalado pero sin activar. Para Globbie cualquier Gboard vale.
- No tienes Chrome; sí tienes Iceraven.
- Ya están instaladas: InstallerX Revived, Shevery, Canta, Hail, Aurora y ShizuCallRecorder.

**Tranquilidad:**

- Todo es de tu usuario y se puede deshacer: nada toca `/system`, no hace falta root.
- Todo cambio pasa por un verificador y queda anotado en el historial **antes** de hacerse. Sin copia de seguridad inicial, Globbie no escribe nada.
- Los cambios se aplican en **lotes de 8** y después de cada lote Globbie comprueba que el móvil sigue bien. Si algo falla, se para solo.
- Globbie **nunca** quita el filtro de instalación de Vivo (`com.vivo.appfilter`). En OriginOS 7 ni siquiera lo intenta congelar, porque el móvil no deja sin root. Y no toca nunca el instalador de paquetes de Android.
- Las piezas vitales del sistema están protegidas en todos los niveles.

**Ojo con los números:** los apartados de esta guía (1, 2, 3…) no coinciden con los pasos de Globbie. Cada apartado dice en su título qué paso de la app prueba; por ejemplo, el apartado 5 es el paso 6, «Limpieza». Cuando la guía dice «paso N», habla siempre del paso de la barra lateral.

**Regla de oro:** no reinicies el móvil hasta que el informe final diga «Todo en orden. Ya puedes reiniciar el móvil.». Si algo va mal, restaura antes de reiniciar.

## 1. Antes de empezar

1. **Instalador.** Sale del CI del último commit de la rama `claude/project-thread-iuc0cy`. En el hilo del proyecto te pongo el enlace exacto. Si lo prefieres, entra en el [Actions de la rama](https://github.com/detritu5/globbie/actions?query=branch%3Aclaude%2Fproject-thread-iuc0cy), abre la ejecución **más reciente en verde**, baja hasta **Artifacts** y descarga **Globbie-instalador**. Descomprímelo (clic derecho › Extraer todo) y haz doble clic en el `.exe`. Si SmartScreen avisa, **Más información** y **Ejecutar de todas formas** (no está firmado).
2. Si ya tenías la versión anterior de Globbie, instala encima: tu copia original y el historial se conservan.
3. Carga el móvil, ten a mano el cable de datos y desbloquea la pantalla.
4. En la barra lateral, en **Nivel**, elige **Intermedio**. Es lo recomendado para esta prueba: en Intermedio puedes elegir qué apps se instalan y ves el nombre técnico de cada una. (Novato también funciona, pero no te deja elegir y no enseña los comandos.)
5. Ten a mano un archivo `.apk` o `.apkm` de cualquier app que no tengas (para la prueba de arrastrar del paso 4).

## 2. Pasos 1 a 3: preparar, conectar y copia

1. **Preparar el PC** y **Conectar el móvil**, como en las pruebas anteriores. En el móvil acepta «¿Permitir depuración USB?» si lo pide.
2. Debe salir «Soportado · en pruebas». Con el Vivo, el perfil es `vivo-originos7`.
3. **Copia de seguridad:** la copia original que ya tienes **no se sobrescribe**. Es el punto de partida al que Globbie vuelve al restaurar. Si la app te deja repetir la copia, no pasa nada: la primera se conserva.
4. Pulsa **Continuar**. Si sale «Este móvil todavía no está confirmado: de momento Globbie solo mira, no cambia nada.», no se puede seguir: anótalo y exporta los registros.

## 3. Paso 4: Instalar apps

**Volver a instalar apps en cualquier momento:** después de la copia, «Instalar apps» de la barra lateral es un enlace en todos los pasos. Púlsalo para instalar más apps sin deshacer nada. Para volver, pulsa en la barra el paso en el que ibas (también es un enlace), o termina el paso 4 con «Continuar» y Globbie sigue por el primer paso sin hacer. Mientras se aplican cambios los enlaces no se pueden pulsar.

1. Globbie lee el móvil («Leyendo el móvil para ver qué apps faltan…») y enseña el bloque **Herramientas** («Estas apps vienen de sus páginas oficiales de GitHub.»).
2. Las que ya tienes (InstallerX Revived, Shevery, Canta, Hail, Aurora) salen con la etiqueta «Ya instalada». Comprueba que ese es el caso. Si alguna sale «Instalada pero desactivada», anótalo.
3. Las que faltan (por ejemplo SolCube, MiCTS, Bada, ShizuWall, Obtainium, aShell You, LocalSend) vienen en **Instalar** («Se instalará»). Pasa a **No instalar** las que no quieras. La fila «MiCTS + VISTrigger» son **dos apps**: Globbie las instala una detrás de otra, así que el móvil te puede pedir confirmar **dos veces** para esa fila. Si una llega y la otra no, la fila sale como fallida; la que sí llegó queda en el historial y se puede deshacer.
4. Pulsa **Instalar N apps**. Verás «Descargando: N %» y luego «Instalando…». **Mira el móvil**: el Vivo te puede pedir que confirmes cada instalación en pantalla. Confirma cada una. Si no tocas nada, esa app sale con el aviso «Sin confirmar en el móvil: hay que pulsar «Instalar» en la ventana que aparece en el teléfono. Puedes volver a intentarlo.», Globbie sigue con la siguiente y no se congela: anótalo y repite después.
5. Si una app falla («Ha fallado» o un aviso en rojo), anota el nombre y el motivo y sigue: las demás no se paran.
6. **Apps opcionales.** Solo se instalan las que elijas. En **Grabación de llamadas** hay «Ninguna», ShizuCallRecorder y, en Avanzado, CallVault; son excluyentes. Antes de instalar una grabadora hay que marcar «Entiendo y acepto» (grabar llamadas sin avisar puede ser ilegal). Como ShizuCallRecorder ya la tienes, no hace falta que instales nada aquí; solo comprueba que sale como ya instalada. **Si ShizuCallRecorder no sale como instalada** (por ejemplo, si la quitaste), anótalo; puedes elegirla, marcar «Entiendo y acepto» e instalarla aquí, o dejar «Ninguna» y seguir.
7. **Apps de Google.** Aquí hay un aviso: «Para instalar las apps de Google primero hay que activar los servicios de Google en el móvil.». Pulsa la guía y, en el móvil, ve a Ajustes › Cuentas y sincronización y activa Gestión de servicios básicos de Google (Basic Google Services). Globbie lo detecta solo; cuando termine, pulsa «Ya lo he activado».
8. Con los servicios activados aparece «Se instalan desde Play Store en el móvil.». Pulsa «Abrir en Play Store» en la app que quieras: se abre la ficha en el móvil y Globbie espera («Esperando a que se instale…»). Pulsa **Instalar** en el móvil. Si Globbie no la ve a tiempo, sale «No la veo instalada todavía» y puedes pulsar «Volver a comprobar». Anota si alguna de Google no se deja instalar.
9. **Arrastrar un archivo.** En el bloque «Instalar un archivo» («Suelta aquí un archivo .apk, .apkm o .apks para instalarlo»), arrastra el `.apk` o `.apkm` real que preparaste. **Esto solo se ha probado con una simulación**, así que dime si funcionó o no, y qué pantalla de confirmación salió en el móvil.
10. **Teclado.** El bloque «Teclado» dice «Si quieres usar Gboard, elige cuál. Solo se puede cambiar a un teclado que ya esté instalado.». Verás el Gboard oficial (si lo instalaste) y «Gboard (otra versión)» (el tuyo modificado). Pulsa «Usar este teclado» en el que quieras. Debe salir «Teclado cambiado.» y ese teclado pasa a mostrar «Es el teclado actual». **Comprueba en el móvil** que escribes con él. Si no cambia, anota «No se ha podido cambiar el teclado.» con el detalle.
11. Al final, «Continuar» se activa cuando InstallerX Revived y Shevery están instalados, el Gboard elegido es el predeterminado (si lo cambiaste aquí) y no queda ningún fallo de instalación importante sin explicar. Si no, verás «Todavía no se puede continuar:» con los motivos.
12. **Marcar a mano.** Si una app está bien instalada pero Globbie no la ve o dice que falló, pulsa «¿Ya la tienes? Márcala como instalada» bajo su nombre: sale «Marcada por ti como instalada», no se vuelve a instalar y deja de frenar el paso. «Quitar la marca» lo deshace.
13. **Continuar igualmente.** Con «Continuar» apagado aparece «Continuar igualmente». Primero avisa de que faltan cosas; con «Sí, continuar igualmente» pasas al paso 5. Los pasos siguientes siguen comprobando lo que necesitan antes de tocar el móvil. Con una alerta roja sin resolver no aparece.

## 4. Paso 5: Quitar bloqueo del instalador

Vivo bloquea instalar apps de fuera de su tienda. En tu X500 (16 dic) OriginOS 7 **no deja** quitar, desactivar ni congelar su instalador ni su filtro sin root, y acepta los ajustes del verificador pero no los guarda. Lo que sí funciona es dejar al instalador **sin internet**: desde ahora Globbie lo hace él mismo por cable con el cortafuegos de Android (el mismo que usa ShizuWall), sin tocar el paquete. Android lo deshace al reiniciar.

1. Globbie lee el móvil y enseña dos bloques:
   - «Cambios que se van a hacer»: «Encender el cortafuegos de Android», «Dejar sin internet a el instalador de paquetes del sistema» y los tres «Blindar InstallerX» (ahorro de batería y segundo plano). Si falta InstallerX Revived, verás «Falta InstallerX Revived» y el botón «Volver al paso 4».
   - «Lo que tu móvil no deja cambiar»: los tres ajustes del verificador y «Congelar el filtro de instalación de Vivo», cada uno con «No se puede sin root». Globbie ya no los intenta. Debajo, el aviso de que el instalador del sistema e i Manager no se desactivan ni se quitan nunca.
2. Pulsa **Aplicar los cambios**. Verás «Aplicando los cambios» y luego «Resultado». Las cinco filas deben decir «Hecho» o «Ya estaba hecho» (si ShizuWall ya tenía cortado el instalador, saldrá «Ya estaba hecho»).
3. Si alguna sale «No se ha tocado» o «Ha fallado», anótala con su motivo. Si falla «Encender el cortafuegos de Android», Globbie no manda el corte de internet (no serviría) y sigue con InstallerX: en ese caso usa la guía de ShizuWall.
4. Más abajo verás «Guías para hacer en el móvil», con tres guías. Ábrelas en orden con **Abrir la guía** y termina cada una con «Hecho»:
   - **Quitar la contraseña al instalar apps:** Ajustes › Seguridad › Más ajustes de seguridad › Instalación de aplicaciones; apaga Verificar identidad / Contraseña al instalar aplicaciones desconocidas y Comprobación de seguridad de paquetes.
   - **Preparar InstallerX y Shevery:** vincular Shevery con la Depuración inalámbrica, Shizuku como Authorizer en InstallerX Revived y abrir los `.apk` con InstallerX («Usar siempre»).
   - **Cortar internet al instalador con ShizuWall:** sirve para volver a cortarlo desde el móvil después de cada reinicio, sin el PC. Con Shevery en marcha, abre ShizuWall en modo Shizuku, activa Show system apps, marca «Instalador de paquetes» (si salen dos, los dos; nunca i Manager ni Google Play) y enciende el cortafuegos.
   Estas dos guías de InstallerX y de la contraseña estaban antes en el paso 8; si ya las habías hecho allí, salen como «Hecha».
5. **Prueba que funciona:** abre un `.apk` desde el gestor de archivos con InstallerX Revived. No debería salir el escaneo de i Manager ni pedirte la huella. Si sale, anota qué pantalla ves. Prueba también a **desinstalar** una app de usuario desde los Ajustes y anota si sale alguna pantalla de i Manager.
6. **Comprueba en el móvil** que no se ha roto nada (que el móvil responde, que la pantalla de inicio es la de siempre). **No lo reinicies.**
7. Si el móvil se desconecta a mitad, la app vuelve al paso «Conectar el móvil». Los ajustes sin terminar quedan como «Sin confirmar» en el historial y **Restaurar** los termina al volver a conectar.

### Prueba de restaurar y volver a aplicar

Antes de seguir, haz esta prueba corta. Sirve para comprobar que el segundo intento **no pisa el valor original**.

1. En la barra lateral pulsa **Restaurar e historial**.
2. Busca el último lote (el del paso 5, «Lote N · fecha») y pulsa **Deshacer este lote**.
3. Debe salir «Restaurados N cambios.» y «El móvil ha pasado la comprobación después de restaurar.». Cada cambio pasa a «Restaurado».
4. Pulsa **Cerrar el historial**. Globbie vuelve solo a la pantalla del paso 5 y lee otra vez el móvil (no hace falta tocar la barra lateral, que no se puede pulsar). Verás otra vez «Cambios que se van a hacer»: pulsa **Aplicar los cambios**. Debe volver a salir «Hecho».
5. Abre otra vez **Restaurar e historial** y pulsa **Deshacer este lote** de nuevo. Debe restaurar al mismo valor de la copia original, no a un valor intermedio. Si algo no cuadra, anótalo y exporta los registros.
6. Vuelve a **Aplicar los cambios** para dejarlo aplicado y sigue.

Cuando las tres guías estén «Hecha», pulsa **Continuar con la limpieza**. Si sale «Todavía no se puede continuar:», lee los motivos (por ejemplo «Falta confirmar la guía…»).

## 5. Paso 6: Limpieza

La limpieza de tu Vivo ya se hizo (72 desactivadas, 21 protegidas). Aquí se prueban dos cosas nuevas: la capa 3 y la desinstalación en el móvil.

### 5.1 Lista de cambios

1. Globbie lee el móvil («Leyendo el móvil para preparar la lista…») y construye la lista **de cómo está el móvil ahora**, no de lo que había antes. Verás los grupos «1 · Telemetría y publicidad», «2 · Extras de fábrica» y «3 · Opcionales: tú eliges», y secciones como «Ya quitados o desactivados en tu móvil (N)». Lo que ya desactivaste o quitaste (con Globbie, a mano, con Canta o con Hail) va ahí y no se vuelve a proponer. Las apps chinas de /data/preload que estén desactivadas siguen en la lista para desinstalarlas del todo, pero en «Mantener».
2. En el grupo 1 y 2 puede que casi todo salga ya quitado. Si queda algo, déjalo como viene. El grupo 3 sigue en **Mantener**.
3. Pulsa **Quitar N apps** (si N es 0 y no hay nada que aplicar, salta al apartado 5.2) y confirma con **Sí, quitar**.

### 5.2 Capa 3: segundo plano limitado

Tienes 21 apps que Android no deja ni desactivar (el móvil responde "Cannot disable … no root permission"), como magazine, globalsearch y pushservice. Con esta versión, a esas apps Globbie les quita el permiso de trabajar en segundo plano.

1. Al terminar los lotes, mira el mensaje «Segundo plano limitado en N apps protegidas por el sistema.» y su explicación («Estas apps no se dejan quitar: Globbie solo les impide trabajar en segundo plano. Se puede deshacer desde el historial.»).
2. **Anota cuántas apps salen limitadas (N).** Debería rondar las 21. Si sale «N apps protegidas no se pudieron limitar», anota ese número también.
3. En el resultado verás esas apps como «Protegida por el sistema». Es normal: siguen como estaban, solo se limita el segundo plano.

### 5.3 Desinstalar en el móvil (las apps chinas de /data/preload)

Las 43 apps chinas que siguen **desactivadas** no se pueden quitar desde el PC (OriginOS 7 lo rechaza). Globbie abre en el móvil la ventana de Android para desinstalarlas y **tú pulsas «Aceptar»** en cada una. Una app desactivada no es el final: este bloque debe ofrecer las 43.

1. Debajo de los resultados aparece el bloque **Desinstalar en el móvil (N apps)**. **Comprueba que N es 43** (o muy cerca; iQiyi ya está desinstalada). Anota el número real.
2. Lee el aviso: «Estas apps chinas de fábrica no se dejan quitar desde el PC. Globbie abre en el móvil la ventana de Android para desinstalarlas y tú solo pulsas «Aceptar» en cada una. Si no la aceptas, la app se queda desactivada.».

**Antes del lote completo, prueba con UNA sola app y comprueba que vuelve:**

3. Pulsa **Empezar**. Globbie abre la primera app en el móvil y muestra «Pulsa «Aceptar» en el móvil para desinstalar {nombre}». Acepta **solo la primera**. Si el móvil tarda en reflejarlo, pulsa «Ya lo he aceptado». Globbie pasa a la segunda app.
4. En la segunda, **no** pulses nada en el móvil: pulsa **Parar aquí** en Globbie. Esa app se queda desactivada, Globbie comprueba que el móvil sigue bien y termina. Las demás ni se abren. Verás el resumen («1 desinstalada en el móvil», «1 desactivada») y debajo «Siguen instaladas N apps. Puedes volver a intentarlo:» con la lista y el botón **Empezar**. (Otras formas de no aceptar una app: **Saltar esta app**, que sigue con la siguiente, o esperar 60 segundos: «Si no la aceptas en 60 segundos, Globbie sigue con la siguiente y deja esta desactivada.».)
5. Ve a **Restaurar e historial** y deshaz **solo esa app** con el botón **Deshacer** de su fila. Después **comprueba en el móvil** (Ajustes › Aplicaciones, o la V-Appstore) si la app ha vuelto.
6. **Si NO vuelve:** es posible, porque Android a veces ya no conserva su instalador. Entonces Globbie lo dice y hay que **instalarla desde la V-Appstore** del propio móvil. Anota qué app era y si la V-Appstore la tenía. Con esto sabrás qué esperar del lote completo.
7. Si la prueba de una sola app ha ido bien (o has entendido qué pasa si no vuelve), pulsa **Cerrar el historial**. Globbie vuelve solo al paso 6 y lee el móvil otra vez. Pulsa **Empezar**, esta vez pulsando **«Aceptar» en todas** las ventanas del móvil. Son muchas: ve despacio. Globbie comprueba el móvil cada 8 apps («Comprobando que el móvil sigue bien…»); si quieres descansar, pulsa **Parar aquí** y, cuando quieras, **Empezar** en la lista de las que siguen instaladas.
8. Al final verás el resumen con las desinstaladas, desactivadas y con error. Después «Comprobando que el móvil sigue bien…». Debe pasar sin alerta. Si alguna sigue instalada, sale en «Siguen instaladas…» con el botón **Empezar** para volver a intentarlo solo con esas.
9. **Comprueba en el móvil** que sigue funcionando normal: llamadas, cámara, teclado, notificaciones de WhatsApp. **No reinicies.**

Cuando todo esté bien, pulsa **Continuar con las notificaciones**.

## 6. Paso 7: Notificaciones

Para que las apps te avisen aunque el móvil esté parado, Globbie las saca del ahorro de batería y les da permiso para trabajar en segundo plano.

1. Globbie lee el móvil («Leyendo el móvil para ver qué apps hay…») y enseña «Apps que puedes blindar», con las apps que Globbie propone (solo las que están instaladas y activas), ya marcadas. Las que ya estaban fuera del ahorro de batería salen como «Ya sin ahorro de batería»; déjalas marcadas para que Globbie revise también sus permisos.
2. En Intermedio y Avanzado sale debajo «Añadir más apps», con dos listas que se despliegan: **«Tus apps»** y **«Apps del sistema»**, y un buscador para las dos. Marca las que quieras: aparecen en «Apps que has añadido» y se quitan con la × o desmarcándolas. Salen también las apps que instalaste después de la copia; no salen las desactivadas ni las piezas vitales del sistema. ADB no da el nombre visible de las apps, así que las que Globbie no conoce salen con su nombre de paquete (`com.ejemplo.app`).
3. Pulsa **Blindar N apps**. Verás «Aplicando los cambios» y «Resultado»: «Blindada», «Blindada a medias: N de M ajustes», «No se ha podido blindar» o «No se ha tocado».
   Además de los 4 ajustes básicos, Globbie pone los extra que cada app use: permiso de avisos, avisos a pantalla completa, alarmas exactas, conservar los permisos y datos en segundo plano. Si OriginOS no admite alguno, sale «tu móvil no ha admitido: …»: apúntalo y exporta los registros. No impide continuar ni el PASS del informe.
   **Si ya habías blindado las apps con una versión anterior,** vuelve a pulsar «Blindar»: solo se añade lo que falta. Prueba después a restaurar una app desde el Historial.
4. **Comprueba que ninguna fila falla por no poder leer el estado del móvil.** Este paso lee el estado real con `cmd appops get`; si alguna fila de este paso (o de la capa 3 del paso 6) sale «Ha fallado» y el motivo habla de que no se pudo comprobar o leer, el formato de esa respuesta en el Vivo no es el esperado. En ese caso **exporta los registros** y envíalos.
5. Si el móvil se desconecta a mitad, verás «Se ha perdido la conexión con el móvil a mitad de los cambios.» y la explicación de qué queda sin confirmar. Vuelve a conectar y restaura para terminar lo que quedó «Sin confirmar».
6. Si ves el aviso de lista parcial («Esta es una lista parcial (solo las apps que ya estaban fuera del ahorro de batería). Reintenta para ver la lista completa antes de seguir.»), pulsa «Reintentar». Si sigue fallando, puedes usar «Continuar con la lista parcial» y apuntar las apps que blindaste.
7. Si hay apps con reglas manuales aparece «Reglas manuales para el paso «Ajustes en el móvil»»: son las apps a las que habrá que poner las 4 reglas a mano en el paso 8.
   Al lado de cada app sale lo que la app lee del móvil (sin cambiar nada): «Inicio automático: activado / falta» e «Inicio asociado: activado / falta». Debajo dice a cuántas apps les falta algo. Compara con lo que ves en el móvil (i Manager › Gestión de apps › Inicio automático) y apúntalo si no coincide. «Volver a mirar» lee otra vez.
8. Pulsa **Continuar**.

## 7. Paso 8: Ajustes en el móvil

Quedan ajustes que **solo se pueden cambiar a mano**. Globbie te los enseña paso a paso y te abre cada pantalla del móvil con «Abrir en el móvil». Tú solo tocas.

1. Verás «Guías para hacer en el móvil» con cada guía marcada «Pendiente» o «Hecha». Pulsa **Abrir la guía** en cada una y ve con «Siguiente».
2. En cada diapositiva con pantalla, el botón **Abrir en el móvil** abre esa pantalla de Ajustes. En las que Globbie puede comprobarlo solo, aparece **Comprobar** («Hecho» si está bien, «Todavía no: revisa el paso» si no).
3. Las guías, en este orden, y la ruta que debes ver en el móvil:
   - **Poner la voz de Google en el móvil:** Ajustes › Gestión del sistema › Idioma e introducción de texto › Salida de texto a voz; cambia el motor chino (Baidu o iFlyTek) por Servicios de voz de Google. Globbie lo comprueba solo.
   - **Elegir las apps predeterminadas:** Ajustes › Aplicaciones y permisos › Aplicaciones predeterminadas. Navegador (Chrome o, como tú, Iceraven) y asistente (Google o Gemini). Cuidado con la doble SIM.
   - **Quitar los gestos chinos del escritorio:** en el escritorio, mantén pulsado un hueco vacío › Ajustes de pantalla de inicio › Deslizar hacia abajo: Centro de notificaciones; desactiva Jovi y el Super Pocket.
   - **Apagar el teclado seguro de Vivo:** Ajustes › Gestión del sistema › Idioma e introducción de texto, al final de la lista, Entrada segura.
   - **Las 4 reglas para recibir avisos al instante:** se repite para cada app blindada en el paso 7 («App N de M: nombre»): Inicio automático, Inicio asociado, Batería con alto consumo permitido, y fijar la app en Recientes con el candado. Si no hay apps, sale «Ninguna app necesita reglas manuales. Puedes dar esta guía por hecha.».
     Encima de las diapositivas de cada app sale su estado actual de inicio automático y asociado. Después de activarlos en el móvil, pulsa «Volver a mirar»: debe pasar de «falta» a «activado».
   - **Gestos globales: Circle to Search y Gemini:** SolCube, o la alternativa Vivid Gestures.
   - **Cambiar de launcher sin que se deshaga:** incluye una espera de 30 minutos con el móvil bloqueado y quieto («Espera {tiempo} antes de seguir»). Es opcional si no vas a cambiar de launcher: puedes dejarla pendiente.
4. Cuando termines cada guía, pulsa «Hecho» en la última diapositiva y verás la guía como «Hecha». Si una guía no la quieres hacer ahora, déjala en «Pendiente».
5. Cuando todas las que quieras estén hechas, pulsa **Continuar al informe**. Si sale «Todavía no se puede continuar:», lee los motivos.

**Qué anotar en este paso:** qué rutas de menú no coinciden con lo que ves en tu móvil (nombre distinto, otra posición), y si «Abrir en el móvil» no abre la pantalla correcta en alguna diapositiva.

## 8. Paso 9: Informe final

1. **Con el cable conectado**, pulsa **Continuar al informe** en el paso 8. El informe vuelve a mirar el móvil (solo mira) y el veredicto sale de ahí. Sin conexión verás «Se ha perdido la conexión con el móvil. Vuelve a conectarlo para preparar el informe.».
2. Mira el informe:
   - «Todo en orden. Ya puedes reiniciar el móvil.»: es la **única** señal de que reiniciar es seguro. Verás cuántas apps se desinstalaron, desinstalaron en el móvil y desactivaron, y «Pasos de esta sesión» con cada paso: hecho, no hacía falta o sin hacer.
   - «Todavía no está todo en orden»: **no reinicies**. Mira los motivos y usa **Abrir Restaurar e historial**.
3. Pulsa **Exportar los registros** y guarda el `.zip`.
4. Reinicia el móvil solo si el informe dijo «Todo en orden».

## 9. Después de reiniciar

1. Comprueba pantalla, teclado, llamadas y notificaciones. Acepta la depuración USB si la pide.
2. Si reabres Globbie con el móvil conectado, debe **reanudar donde lo dejaste**: el progreso se guarda por el número de serie del móvil. Anota si te lleva al paso correcto.
3. Haz de nuevo la **Copia de seguridad** (la original no se sobrescribe) y pulsa **Exportar para revisar**.
4. Envía los dos `.zip` (registros y copia) en el hilo del proyecto.

## Restaurar todo

Si quieres dejar el móvil como estaba (no es obligatorio hacerlo en esta prueba):

1. **Restaurar e historial** › **Restaurar todo** › «Sí, restaurar todo». Se hace en lotes de 8 con una comprobación después de cada uno.
2. La casilla «Desinstalar también las apps que instaló Globbie» **aparece siempre**. Por defecto, las apps que instaló Globbie **se quedan**. Márcala solo si quieres quitarlas también.
3. Si Globbie puso Gboard, al restaurar **primero se reactiva y se pone como predeterminado el teclado original, y solo después se quita Gboard**. Comprueba que nunca te quedas sin teclado.

## Si algo va mal

- **Sale la alerta roja («Algo no va bien. No reinicies el móvil.»):** Globbie ha parado y no ofrece reiniciar. **No reinicies.** Pulsa **Restaurar todo** (o **Restaurar el último lote** si solo quieres quitar lo último) y espera «El móvil ha pasado la comprobación después de restaurar.». Después **Exportar los registros** y envía el `.zip`.
- **«No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros.»:** haz justo eso.
- **Una app no se instala o sale «Sin confirmar en el móvil»:** repite la instalación después y confirma en la pantalla. Ojo: Globbie solo recuerda que una instalación falló **mientras la app sigue abierta**; si la cierras y la abres, ya no lo sabrá.
- **«Protegida por el sistema»:** no es un error. Se queda como estaba.
- **Una app china desinstalada no vuelve al restaurar:** instálala desde la V-Appstore del móvil.
- **Se pierde la conexión a mitad:** vuelve a conectar el cable, acepta la depuración USB y mira el historial antes de seguir. Lo que quedó «Sin confirmar» lo termina Restaurar.
- **«El móvil conectado no es el de la copia de seguridad»:** Globbie se paró sin tocar nada. Conecta el móvil de la copia.
- **Cualquier otra cosa:** pulsa **Exportar registros** en la consola (o «Exportar los registros» en el informe) y envía el `.zip` en el hilo.

## Límites conocidos (no son fallos)

- Si una instalación de app falla, Globbie solo lo recuerda mientras está abierto.
- En el paso 7, las apps que Globbie no conoce salen en las listas con su nombre de paquete.
- La casilla «Desinstalar también las apps que instaló Globbie» de «Restaurar todo» aparece siempre, aunque Globbie no haya instalado nada.
- Arrastrar un `.apk` o `.apkm` real al paso 4 solo se ha probado con una simulación.
- La prueba de «Comprobar tras actualizar» (OTA) y marcar el perfil de Vivo como «probado» llegan después de esta pasada real.

## Qué se revisará con tus resultados

- Cuántas apps salen «limitadas en segundo plano» en la capa 3 (deberían ser unas 21) y si alguna fila falló por no poder leer el estado del móvil.
- Si el bloque «Desinstalar en el móvil» ofreció las 43 apps y qué pasó al restaurar la primera.
- Qué apps de GitHub y de Google se instalaron o fallaron, y qué confirmaciones pidió el móvil.
- Si arrastrar un `.apk`/`.apkm` real funcionó.
- Si el cambio de teclado (Gboard modificado) funcionó y nunca te dejó sin teclado.
- Si Restaurar el último lote del paso 5 y volver a aplicar devolvió el valor original.
- Si con ShizuWall encendido y el `.apk` abierto con InstallerX desapareció el escaneo de i Manager y la huella, y si ShizuWall enseñaba el «Instalador de paquetes».
- Qué rutas de menú de los ajustes del paso 8 no coinciden con tu móvil.
- Con todo ello se podrá pasar el perfil de Vivo a «probado».
