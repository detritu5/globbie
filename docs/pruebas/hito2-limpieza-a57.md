# Prueba real del hito 2: limpieza del Samsung Galaxy A57

Esta vez Globbie **sí cambia cosas en el móvil**: quita o desactiva apps que sobran. Por eso la prueba va despacio: primero un lote pequeño de tres apps, luego se deshace, y solo después se limpia todo lo seguro.

Guía para Detri. Dura entre 45 y 60 minutos. Necesitas el PC con Windows 10 u 11, el **Samsung Galaxy A57**, un cable USB de datos y el móvil con la batería cargada.

**Tranquilidad:**

- Globbie solo usa cuatro órdenes de escritura, siempre las mismas y sin tocar nada más: desinstalar para tu usuario sin borrar la app del sistema (`pm uninstall -k --user 0`), desactivar (`pm disable-user --user 0`), volver a activar (`pm enable --user 0`) y reinstalar lo que quitó (`cmd package install-existing --user 0`). No hace falta root y no se desbloquea nada.
- Todo se puede deshacer mientras el móvil siga conectado, porque Globbie guarda un historial de lo que cambia.
- Los cambios se aplican en **lotes de 8**. Después de cada lote, Globbie comprueba que el móvil sigue bien. Si algo falla, se para solo.
- Las piezas vitales del sistema están protegidas: Globbie no las toca nunca, tampoco en Avanzado.

**Regla de oro:** no reinicies el móvil hasta que el informe final diga «Todo en orden. Ya puedes reiniciar el móvil.». Si algo va mal, restaura antes de reiniciar.

## 1. Instalar Globbie desde el CI

Es igual que en el hito 1. Hay que iniciar sesión en GitHub, porque el repositorio es privado.

1. Abre las ejecuciones del CI de la rama:
   [Actions de la rama](https://github.com/detritu5/globbie/actions?query=branch%3Aclaude%2Fproject-thread-iuc0cy)
   (también las ves en la pestaña [Checks de la PR #1](https://github.com/detritu5/globbie/pull/1/checks)).
2. Entra en la ejecución **más reciente que esté en verde**.
3. Baja hasta **Artifacts** y pulsa **Globbie-instalador**. Se descarga un `.zip`; descomprímelo (clic derecho › Extraer todo).
4. Haz doble clic en el `.exe` de dentro. Si Windows SmartScreen avisa, pulsa **Más información** y después **Ejecutar de todas formas** (el instalador no está firmado). No pide permisos de administrador.
5. Abre Globbie desde el menú Inicio.

## 2. Pasos 1 a 3: preparar, conectar y copiar

Haz los pasos **Preparar el PC**, **Conectar el móvil** y **Copia de seguridad** como en el [hito 1](hito1-solo-lectura.md), con el mismo A57.

- La **copia original ya existe** del hito 1 y **no se sobrescribe**: es el punto de partida al que Globbie vuelve cuando restauras. Aunque la app te deje repetir la copia, esa primera copia se conserva.
- Si el móvil sale como «Soportado · en pruebas», es lo esperado. Con el A57 el perfil es `samsung-oneui`.
- Cuando termine la copia, **antes de seguir**, en el selector **Nivel** (barra lateral) elige **Intermedio**. En Intermedio ves el nombre técnico de cada app (el «paquete»), que necesitas para encontrarlas en el paso siguiente.
- Después pulsa **Continuar con la limpieza**. Si en su lugar sale «Este móvil todavía no está confirmado: de momento Globbie solo mira, no cambia nada.», no se puede seguir: anótalo y envía los registros (ver «Si algo va mal»).

## 3. Primera pasada pequeña, en Intermedio

Aquí se cambian solo **tres apps**, para comprobar que todo funciona.

1. Comprueba que en el selector **Nivel** está marcado **Intermedio**. Si no, márcalo ahora: Globbie vuelve a preparar la lista con ese nivel.
2. Estás en el paso **Limpieza**. Globbie lee el móvil («Leyendo el móvil para preparar la lista…») y muestra los cambios en grupos: «1 · Telemetría y publicidad», «2 · Extras de fábrica» y «3 · Opcionales: tú eliges».
3. Cada fila tiene un deslizador: a la izquierda **Mantener**, a la derecha **Quitar**, y un texto que dice lo que va a pasar. Los grupos 1 y 2 vienen en **Quitar**. El grupo 3 viene en **Mantener** («Se mantiene»), así que no se toca. Deja el grupo 3 como está.
4. **Pon el deslizador en Mantener** en **todas las filas de los grupos 1 y 2 menos estas tres** (están en «1 · Telemetría y publicidad»):
   - **Customization Service** (`com.samsung.android.rubin.app`): se desactiva.
   - **Autoinstalación de apps** (`android.autoinstalls.config.samsung`): se desinstala.
   - **Facebook Services** (`com.facebook.services`): se desactiva.
5. Comprueba que el botón de abajo dice **Quitar 3 apps**. Si pone otro número, usa el filtro «Para quitar» para ver qué filas siguen en **Quitar**.
6. Pulsa **Quitar 3 apps**. Globbie pregunta: «Se quitarán 3 apps en lotes de 8. Después de cada lote Globbie comprueba que el móvil sigue bien.». Pulsa **Sí, quitar**.
7. Verás el avance («Lote 1 de 1 · …») y después la lista **Resultado**. Para cada app saldrá:
   - «Desinstalada», o
   - «Desactivada», o
   - «Desactivada (no se dejó desinstalar)»: One UI no dejó desinstalarla y Globbie la desactivó en su lugar. Es normal.
   - Si sale «Protegida por el sistema», One UI no deja ni desinstalarla ni desactivarla: se queda como estaba. Anótala.
8. **Comprueba en el móvil:** en Ajustes › Aplicaciones, busca cada app. Las desinstaladas no aparecen; las desactivadas salen como «Desactivada» o no salen en la lista normal. El móvil debe seguir funcionando con normalidad. **No lo reinicies.**

## 4. Deshacer ese lote

1. En la barra lateral de la izquierda pulsa **Restaurar e historial**. (Mientras hay cambios en marcha el enlace está desactivado: «Espera a que terminen los cambios en marcha.»).
2. Aparece el lote con su fecha («Lote 1 · …»). Pulsa **Deshacer este lote**.
3. Al terminar verás «Restaurados 3 cambios.» y «El móvil ha pasado la comprobación después de restaurar.». Cada app pasa a «Restaurado».
4. **Comprueba en el móvil:** las tres apps han vuelto (Ajustes › Aplicaciones). Las que estaban desactivadas vuelven activadas.
5. Cierra el historial con **Cerrar el historial**.

Si esto funciona, ya sabes que cualquier cambio de Globbie se puede revertir.

## 5. Limpieza de los grupos 1 y 2

1. Vuelve al paso **Limpieza**. Globbie reconstruye la lista a partir de **cómo está el móvil ahora**, no de lo que había antes.
2. Esta vez **no pongas ninguna en Mantener** (la lista se prepara de nuevo, así que lo del paso 3 no se guarda): deja las filas de los grupos 1 y 2 como vienen por defecto. Sigue sin tocar el grupo 3.
3. Pulsa **Quitar N apps** (N será el total de apps de los grupos 1 y 2) y confirma con **Sí, quitar**.
4. Se aplicará en lotes de 8, con una comprobación después de cada uno. Espera a que termine; puede tardar unos minutos. No desconectes el cable.
5. Revisa la lista **Resultado**. **Anota todas las que salgan «Protegida por el sistema»**: One UI no las deja quitar sin root y se quedan como estaban. Son datos útiles para ajustar las listas.
6. Anota también cualquier «Ha fallado» o «No se ha tocado» con su motivo.

## 6. Usar el móvil y abrir el informe antes de reiniciar

1. **Sin reiniciar**, usa el móvil unos minutos:
   - Haz y recibe una **llamada**.
   - Abre la **cámara** y haz una foto.
   - Escribe con el **teclado**.
   - Comprueba que llegan **notificaciones de WhatsApp**.
   - Mira que el volumen, el Wi-Fi y los datos móviles funcionan.
2. Vuelve a Globbie y pulsa **Ver el informe final**. **Deja el cable conectado**: al abrirse, el informe vuelve a comprobar el móvil (solo mira, no cambia nada) y el veredicto sale de esa comprobación. Si el móvil no está conectado, verás «Se ha perdido la conexión con el móvil. Vuelve a conectarlo para preparar el informe.».
3. Mira lo que dice el informe:
   - **«Todo en orden. Ya puedes reiniciar el móvil.»**: ya puedes reiniciar. Es la **única** señal de que reiniciar es seguro. En el informe verás cuántas apps se desinstalaron y desactivaron, y la lista «Protegidos por el sistema».
   - **«Todavía no está todo en orden»**: no reinicies. El informe da los motivos y el botón **Abrir Restaurar e historial**. Ve al apartado «Si algo va mal».
4. Pulsa **Exportar los registros** y guarda el `.zip`.
5. Reinicia el móvil solo si el informe dijo «Todo en orden».

## 7. Después de reiniciar

1. Cuando el móvil arranque, comprueba que todo va bien (pantalla, teclado, llamadas, notificaciones).
2. Reconecta el cable y acepta el aviso de depuración USB si lo pide.
3. Los pasos de la barra lateral no se pueden pulsar y desde el informe no se vuelve atrás, así que **cierra Globbie y ábrelo otra vez**. Haz de nuevo **Preparar el PC** y **Conectar el móvil** (van rápido) y, en **Copia de seguridad**, pulsa **Hacer la copia**. Con ella se ve cómo ha quedado el móvil (la copia original del principio no se sobrescribe).
4. Pulsa **Exportar para revisar** y guarda el `.zip`.
5. Deja ese `.zip`, junto al de los registros, en la **carpeta del proyecto**, y envíalos en el hilo del proyecto.

## Si algo va mal

- **Sale una alerta roja («Algo no va bien. No reinicies el móvil.»):** Globbie ha parado los cambios y **no ofrece reiniciar**. La alerta se queda en pantalla hasta que se restaura bien, aunque abras el historial. Pulsa **Restaurar todo** (o **Restaurar el último lote** si solo quieres quitar lo último) y espera al aviso «El móvil ha pasado la comprobación después de restaurar.». **No reinicies el móvil.** Después pulsa **Exportar los registros** y envía el `.zip` en el hilo. La restauración también deshace los cambios que quedaron marcados como fallidos. Globbie recuerda la alerta: aunque restaures solo el último lote, el informe dirá «Hubo una alerta roja: restaura todos los cambios hasta el lote N antes de reiniciar.» hasta que esté restaurado todo lo de esos lotes.
- **Sale «No se pudo guardar el historial de cambios. No reinicies el móvil: restaura todo y exporta los registros.»:** haz justo eso.
- **Restaurar todo desde el historial:** en **Restaurar e historial** pulsa **Restaurar todo**, confirma con **Sí, restaurar todo** y espera. Devuelve todo lo que se puede deshacer al estado de la copia, en lotes de 8 con una comprobación después de cada uno.
- **Algunas apps no se restauran** («No se pudieron restaurar: …»): anota cuáles y envía los registros.
- **Una app aparece como «Protegida por el sistema»:** no es un error. Se queda como estaba y no hay nada que restaurar.
- **Las apps que quitaste antes de usar Globbie no vuelven:** Restaurar solo devuelve lo que Globbie cambió desde la copia original. Si una app ya no estaba entonces, no se reinstala.
- **Se pierde la conexión a mitad:** verás «Se ha perdido la conexión con el móvil a mitad de los cambios. Lo que ya se hizo está en el historial. Vuelve a conectarlo para seguir.». Vuelve a conectar el cable, acepta la depuración USB y mira el historial antes de seguir.
- **«El móvil conectado no es el de la copia de seguridad»:** Globbie se paró sin tocar nada. Conecta el móvil de la copia (el A57).
- **El móvil no aparece o cualquier otro fallo de conexión:** mira la sección «Si algo falla» de la [guía del hito 1](hito1-solo-lectura.md).
- **Cualquier otra cosa:** pulsa **Exportar los registros** (en el informe, en la consola o debajo del aviso) y envía el `.zip` en el hilo.

## Qué se revisará con tus resultados

- Qué apps salen «Protegida por el sistema» en One UI y cuáles se desactivan en vez de desinstalarse.
- Si algún cambio ha roto algo que usas (llamadas, cámara, teclado, WhatsApp).
- Si Restaurar devuelve las apps tal como estaban.
- El Tier 3 y los choques con UAD-ng seguirán pendientes hasta una prueba aparte.
