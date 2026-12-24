# Prueba real de conexión por Wi-Fi: Vivo X500 Pro Max

Esta prueba comprueba que Globbie conecta el **Vivo X500 Pro Max** sin cable (con código de emparejamiento de 6 dígitos) y que lo reconoce como el **mismo móvil** que por cable: misma copia de seguridad y mismo historial de cambios.

Guía corta para Detri. Dura unos **10–15 minutos** y es **solo lectura**: no instala, no desactiva ni cambia nada en el móvil.

**Tranquilidad:**

- Es seguro hacer esta prueba. No se aplica ningún cambio al móvil ni hace falta reiniciar.
- Si algo falla por Wi-Fi, puedes volver al cable en cualquier momento.

## 1. Antes de empezar

1. **Instalador.** Descarga el artefacto **`Globbie-instalador`** de [esta ejecución en verde de la rama de integración](https://github.com/detritu5/globbie/actions/runs/51572146822) (commit `664d949`, incluye la PR 34). Descomprímelo (clic derecho › Extraer todo) y haz doble clic en el `.exe`. Si SmartScreen avisa, pulsa **Más información** y **Ejecutar de todas formas**.
2. Si ya tienes Globbie instalado, instala encima: tu copia original y tu historial se conservan.
3. Conecta el PC y el **Vivo X500 Pro Max** a la **misma red Wi-Fi** (sin VPN activa en el móvil ni en el PC).
4. Ten a mano el cable USB de datos y mantén la pantalla del móvil desbloqueada.

## 2. Comprobar el punto de partida por cable

1. Abre Globbie, pasa el paso 1 (**Preparar el PC**) y conecta el Vivo con el **cable USB**.
2. En el paso 2 (**Conectar el móvil**) debe salir **«Conectado: V2602A»** (en verde). Pulsa **Continuar**.
3. En el paso 3 (**Copia de seguridad**):
   - Si ya tenías copia de este móvil en este PC, debe salir **«Ya hay una copia de este móvil del …»** con dos botones: **Seguir con lectura rápida** y **Hacer la copia completa otra vez**. Apunta la fecha que aparece y pulsa **Seguir con lectura rápida**.
   - Si no había copia en este PC, saldrá **Hacer la copia**. Púlsalo y espera a que termine.
4. En la barra lateral, abre **Restaurar e historial** solo para mirar (no pulses «Deshacer» ni «Restaurar»). Comprueba que salen tus lotes anteriores (o anota si está vacío) y pulsa **Cerrar el historial**.

## 3. Pasar a conexión por Wi-Fi

1. **Desconecta el cable USB** del móvil.
2. Cierra Globbie y ábrelo de nuevo (así probamos también entrar directo sin cable), y llega al paso 2 (**Conectar el móvil**).
3. Pulsa el botón **Conectar sin cable**.
4. En el Vivo:
   - Ve a **Ajustes › Opciones para desarrolladores › Depuración inalámbrica** y enciéndela (si pregunta si confías en esa red Wi-Fi, acepta).
   - Pulsa **Vincular dispositivo con código de emparejamiento**. Verás una ventana con una **Dirección IP y puerto** (por ejemplo `192.168.1.20:37123`) y un **código de 6 dígitos**.
5. En Globbie:
   - Escribe esa **Dirección IP y puerto** en el primer recuadro.
   - Escribe el **Código de 6 dígitos** en el segundo recuadro.
   - Pulsa **Emparejar y conectar**.
6. **Qué debes ver:**
   - Primero «Emparejando con el móvil…» y después **«Conectado sin cable: V2602A»** (en verde), con el botón **Continuar** activo.
   - **Si sale «El móvil está emparejado, pero no he podido conectarme…»:** no hace falta volver a emparejar. Cierra la ventana del código en el móvil para ver la pantalla principal de **Depuración inalámbrica**, copia la **Dirección IP y puerto** que sale ahí (suele tener otro puerto distinto) en el recuadro **Dirección IP y puerto de conexión** de Globbie y pulsa **Conectar**.

## 4. Comprobar misma copia y mismo historial

1. Con el móvil conectado sin cable, pulsa **Continuar** para pasar al paso 3 (**Copia de seguridad**).
2. **Comprobación clave 1 (misma copia):**
   - Debe volver a salir **«Ya hay una copia de este móvil del …»** con la **misma fecha** que viste por cable, y ofrecer **Seguir con lectura rápida**.
   - Pulsa **Seguir con lectura rápida** y comprueba que el resumen del Vivo (modelo, Android, apps, perfil `Vivo · OriginOS 7`) coincide con lo que viste por cable.
3. **Comprobación clave 2 (mismo historial):**
   - Abre **Restaurar e historial** en la barra lateral (solo mirar, sin restaurar).
   - Deben aparecer **exactamente los mismos lotes y cambios** que viste en el apartado 2 por cable.
4. *(Opcional)* **Probar «Volver a conectar»:** si apagas y vuelves a encender la Depuración inalámbrica en el móvil, Globbie avisará de que se perdió la conexión sin cable. Pulsa **Volver a conectar** para comprobar si reconecta sin pedirte el código de 6 dígitos otra vez.

## 5. Qué hacer si falla

- **«El código no es correcto o ha caducado»:** cierra y vuelve a abrir «Vincular dispositivo con código de emparejamiento» en el móvil; el código y el puerto cambian cada vez.
- **«No llego al móvil…»:** comprueba que PC y móvil están en la misma Wi-Fi (sin red de invitados ni VPN) y que la Depuración inalámbrica sigue encendida. Si el router aísla dispositivos entre sí, prueba otra red o sigue con cable.
- **Por Wi-Fi te ofrece solo «Hacer la copia» (como si el móvil fuera nuevo) o el historial sale vacío:** ese es justo el fallo que queremos detectar. **No cambies nada en el móvil**, anótalo y exporta los registros.
- **Cualquier otro aviso o corte:** no reinicies ni hace falta tocar nada; exporta los registros y, si lo necesitas, vuelve al cable.

## 6. Qué enviar al terminar

1. En el paso 3 pulsa **Exportar para revisar** (o **Exportar registros** en la consola) y guarda el `.zip` sin datos personales.
2. Envíalo en el hilo del proyecto y cuéntanos en dos líneas:
   - Si emparejó a la primera o hizo falta escribir la dirección de la pantalla principal.
   - Si por Wi-Fi salieron la **misma copia** y el **mismo historial** que por cable.
   - Si probaste **Volver a conectar** y qué ocurrió.
