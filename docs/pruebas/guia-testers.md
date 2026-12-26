# Guía para testers: leer tu móvil con Globbie y enviar la copia

Gracias por ayudar. Globbie es una app de Windows que prepara móviles Android chinos (Vivo, OPPO, OnePlus, Honor, Xiaomi, realme...) para usarlos fuera de China. Para que funcione bien con tu marca necesitamos ver cómo viene tu móvil por dentro. Tu ayuda consiste en **leer el móvil y enviar el archivo que genera la app**.

Dura unos 15 minutos. Necesitas un PC con Windows 10 u 11, tu móvil y un cable USB **de datos** (algunos cables solo cargan).

**Tranquilidad:** te llega **Globbie Testers**, una versión hecha solo para esta prueba que **no puede cambiar nada en tu móvil**. Solo lee: no instala, no desactiva y no borra nada, y tampoco tiene los pasos que lo harían. Lo único que haces tú en el móvil es activar la depuración USB, y la puedes apagar al terminar.

## 1. Instalar Globbie

1. Guarda el instalador `Globbie Testers_<versión>_x64-setup.exe` que te ha mandado Detri. Si te llega dentro de un `.zip`, descomprímelo (clic derecho › Extraer todo). Si el archivo se llama solo `Globbie_…` (sin «Testers»), no es el tuyo: pídele a Detri el de testers.
2. Haz doble clic en el `.exe`. Windows avisará de que no reconoce la aplicación, porque el instalador todavía no está firmado. Es lo esperado: pulsa **Más información** y después **Ejecutar de todas formas**.
3. Sigue el instalador. Se instala solo para tu usuario y **no pide permisos de administrador**.
4. Abre **Globbie Testers** desde el menú Inicio. Arriba verás siempre el aviso «Versión para testers: solo lee el móvil, no cambia nada».

## 2. Pasos 1 a 3 de la app

1. **Preparar el PC.** Globbie comprueba las herramientas de Android de Google. Si no las tienes, te enseña su licencia: márcala, pulsa **Descargar** y espera. Después pasa sola al paso siguiente.
2. **Conectar el móvil.** Sigue la guía de la app. En resumen:
   - En el móvil, entra en Ajustes › Acerca del teléfono (en algunas marcas está dentro de «Sistema» o «Información de software») y toca **7 veces** en **Número de compilación** (o «Versión», según la marca) hasta que diga que eres desarrollador.
   - Vuelve a Ajustes, entra en **Opciones de desarrollador** y activa **Depuración USB**.
   - Conecta el cable. En el móvil sale «¿Permitir depuración USB?»: marca **Permitir siempre desde este ordenador** y pulsa **Permitir**.
   - Cuando la app diga «Conectado», pulsa **Continuar**.
3. **Copia de seguridad.** Pulsa **Hacer la copia**. Tarda unos minutos; no cierres la app aunque parezca parada. Al terminar verás un resumen con tu móvil. Si dice que tu marca o tu versión aún no están soportadas, es normal: justo para eso sirve tu copia.

Aquí termina tu parte. La barra de la izquierda solo tiene estos tres pasos: Globbie Testers no tiene los pasos 4 a 9, que son los que cambian el móvil.

## 3. Exportar y enviar

1. Al terminar la copia sale «Ya está. Solo falta enviar la copia». Pulsa **Exportar para revisar** y guarda el `.zip` donde quieras.
2. Pulsa **Copiar ficha para enviar**: copia un resumen corto de tu móvil (marca, modelo, versión), sin datos personales.
3. Envíale a Detri el `.zip` y pega la ficha en el mensaje, por el medio que habéis acordado.
4. Si quieres, ya puedes desactivar la **Depuración USB** en el móvil.
5. Cuando Detri te confirme que le llegó, puedes desinstalar Globbie Testers (Configuración de Windows › Aplicaciones › Globbie Testers › Desinstalar). La copia completa que se queda en tu PC está en `%LOCALAPPDATA%\Globbie-testers`: esa sí lleva tus datos, así que bórrala si no la quieres guardar.

### Qué lleva el zip

El zip sale **sin tus datos personales**. Globbie quita antes de guardarlo:

- El número de serie, el IMEI, las direcciones MAC y otros identificadores del móvil.
- El nombre de tu móvil, tus redes Wi-Fi, tus cuentas, correos y teléfonos.
- Los nombres de las apps que instalaste tú: salen como `com.example.userapp001`, `002`...
- Tu nombre de usuario de Windows.

Lo que sí va: la marca, el modelo, la versión de Android y de la ROM, las apps que trae el móvil de fábrica y el resultado de cada orden que leyó la app. Puedes abrir el zip y leer `ANONIMIZADO.txt`, que explica lo mismo.

## Si algo falla

- **El móvil no aparece:** prueba otro cable o puerto USB, desbloquea el móvil y acepta el aviso de depuración USB.
- **El móvil no deja de preguntar si permites la depuración:** en Opciones de desarrollador pulsa **Revocar autorizaciones de depuración USB**, desconecta, vuelve a conectar y acepta con **Permitir siempre**.
- **Windows no reconoce el móvil:** la guía del paso 2 te dice dónde está el driver oficial de tu marca. Nunca lo bajes de otras webs.
- **Hay dos dispositivos conectados:** deja conectado solo el móvil que quieres leer.
- **Cualquier otra cosa:** debajo del aviso de error sale **Exportar registros para pedir ayuda**. Ese zip también sale sin datos personales: envíaselo a Detri.
