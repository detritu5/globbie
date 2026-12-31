<div align="center">

# Globbie

<img src="src-tauri/icons/128x128@2x.png" width="128" alt="Icono de Globbie" />

¡Convierte tu móvil Android chino en uno «global» sin root!\*
Desde tu PC con Windows, por ADB y con las [herramientas oficiales de Google](https://developer.android.com/tools/releases/platform-tools).

## Descarga

![Estado](https://img.shields.io/badge/estado-en_desarrollo-orange?style=for-the-badge)
![Plataforma](https://img.shields.io/badge/Windows-10_%7C_11-blue?style=for-the-badge&logo=windows)
![Android](https://img.shields.io/badge/Android-17-3DDC84?style=for-the-badge&logo=android&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?style=for-the-badge&logo=tauri&logoColor=white)

---

Todavía no hay versión pública. El instalador de Windows lo genera el CI del repositorio (ver [Cómo conseguir el instalador](#cómo-conseguir-el-instalador)).

</div>

> [!WARNING]
> **AVISO:** ⛔ Úsala bajo tu propia responsabilidad. No me hago responsable de ninguna pérdida de datos ni de ningún daño que cause esta app ⛔.

> [!IMPORTANT]
> **En desarrollo y aún no publicada.** Globbie aún no está terminada: por favor, no la uses ni la compartas hasta que se publique la primera versión.

---

## 📖 Qué es

Globbie es una app de escritorio para Windows que "globaliza" un móvil Android con ROM china: lo conecta por ADB y lo deja lo más parecido posible a su versión global **sin cambiar la ROM, sin root y sin desbloquear el bootloader**. Instala las apps de Google y las herramientas libres necesarias, quita el bloqueo del instalador chino, limpia la telemetría y los servicios chinos, arregla las notificaciones y guía al usuario en los ajustes que solo se pueden hacer a mano en la pantalla del móvil.

El primer móvil soportado es el **Vivo X500 Pro Max (OriginOS 7, Android 17, MediaTek Dimensity 9600 Pro)**. Ya hay perfiles de Honor (MagicOS) y OPPO/OnePlus (ColorOS) a falta de probarlos con un móvil real; después vendrán Xiaomi y realme.

Todo va en un asistente paso a paso pensado para quien nunca ha usado ADB, con guías en diapositivas ilustradas, comprobaciones después de cada cambio y la opción de deshacerlo todo.

- ✅ Sin root, sin desbloquear el bootloader y sin cambiar de ROM
- ✅ Copia de seguridad del móvil antes de tocar nada
- ✅ Todo cambio se puede deshacer: uno, un lote o todo
- ✅ Lista de paquetes **intocables** que ningún nivel puede saltarse
- ✅ Tres niveles de usuario: **Novato**, **Intermedio** y **Avanzado**
- ✅ También para móviles globales, empezando por Samsung (One UI)
- ⚠️ Sin bloqueos *permanentes*, pero si algo crítico falla puede hacer falta restaurar **antes de reiniciar** y, en el peor caso, **restablecer el móvil de fábrica**

\* Todo se hace para el usuario 0 (`--user 0`), sin tocar `/system`: desinstalar o desactivar apps, ajustes de Android, Doze y AppOps. **Algunas apps del sistema** no se dejan quitar ni desactivar sin root: Globbie las limita con AppOps o las deja como estaban. Las apps chinas preinstaladas en `/data/preload` se desinstalan desde el propio móvil: Globbie abre la ventana de Android y tú pulsas «Aceptar».

---

## Capturas

| <img width="256" src="docs/capturas/conectar.png"> | <img width="256" src="docs/capturas/instalar.png"> | <img width="256" src="docs/capturas/limpieza.png"> |
|:---:|:---:|:---:|
| Conectar el móvil | Instalar apps | Limpieza |
| <img width="256" src="docs/capturas/ajustes.png"> | <img width="256" src="docs/capturas/informe.png"> | <img width="256" src="docs/capturas/historial.png"> |
| Ajustes de la app | Informe final | Restaurar e historial |

Las ilustraciones de las guías son dibujos propios de cada marca, no capturas reales del móvil. Las capturas usan la copia real anonimizada del Vivo X500 Pro Max; el historial y el informe son un ejemplo simulado.

### Móviles compatibles

| Perfil | Móvil | Estado |
| :--- | :--- | :--- |
| `vivo-originos7` | Vivo X500 Pro Max (V2602A, OriginOS 7, Android 17, MediaTek) | Probado en el móvil real: copia, y pasos 4 a 9 el 21 de diciembre de 2026. Los cambios posteriores están en parte sin probar |
| `samsung-oneui` | Samsung Galaxy A57 (SM-A576B, One UI 9, Android 17) | Copia de solo lectura probada; la limpieza, pendiente de probar en el móvil |
| `honor-magicos` | Honor con MagicOS 11 y Android 17, ROM china (p. ej. Magic 9 Pro Max) | Listas escritas sin móvil real: Globbie las adapta al móvil y solo desactiva |
| `oppo-coloros` | OPPO y OnePlus con ColorOS 17 y Android 17, ROM china (p. ej. Find X9 Pro, OnePlus 15) | Listas escritas sin móvil real: Globbie las adapta al móvil y solo desactiva |
| `generico` | Cualquier otro móvil Android, global o chino (Pixel, Xiaomi, realme…) | Lista preparada con la copia del móvil y la lista de UAD-ng. Probada con copias de un Pixel, un Xiaomi y un OPPO; pendiente en un móvil real |

Un móvil sin perfil propio también puede hacer todos los pasos: Globbie identifica el bloatware instalado con la lista de UAD-ng (la que usa Canta), solo desactiva y nunca ofrece las apps protegidas.

## Cómo se usa

1. **Preparar el PC:** Globbie busca adb, descarga o actualiza las platform-tools oficiales de Google (tras aceptar su licencia y comprobar la suma SHA-256) y no toca el adb de Android Studio.
2. **Conectar el móvil:** activa la depuración USB siguiendo las diapositivas y acepta el aviso del PC en el móvil. Globbie lo detecta sola. Si no hay cable, pulsa **Conectar sin cable**, activa la depuración inalámbrica y escribe el código de emparejamiento (el código QR no se usa).
3. **Copia de seguridad:** guarda el estado original del móvil (paquetes, ajustes, teclado, registros) en el PC. Sin copia no se toca nada.
4. **Instalar apps:** las herramientas libres se descargan de sus GitHub oficiales (cada archivo se comprueba antes de instalarlo) y las apps de Google se abren en Play Store en el móvil. Gboard pasa a ser el teclado solo si está instalado y activo.
5. **Quitar el bloqueo del instalador** *(solo en ROM china)*: ajustes de Android 17 y `com.vivo.appfilter` congelado, sin tocar el instalador del sistema.
6. **Limpieza:** revisa la lista, pon el deslizador en «Mantener» o en «Quitar» en cada app y aplica. Cada una lleva la etiqueta de la comunidad de UAD-ng (Recomendada, Avanzada, Experta, No segura; las que esa lista no conoce salen como «App normal» si no son del sistema, o «Sin clasificar»), solo como orientación. Se hace en lotes de 8 y, después de cada lote, se comprueba que el móvil sigue sano.
7. **Notificaciones y batería:** Doze y AppOps para que Google Play Services, la mensajería y las apps clave avisen al momento.
8. **Ajustes en el móvil:** guías ilustradas para lo que solo se puede hacer a mano, con un botón que abre la pantalla exacta del móvil.
9. **Informe final:** vuelve a comprobar el móvil y solo dice «Todo en orden. Ya puedes reiniciar el móvil.» si de verdad lo está.

Si algo va mal, Globbie para, muestra una **alerta roja** y ofrece «Restaurar el último lote» o «Restaurar todo». Nunca propone reiniciar con el móvil a medias.

### Niveles

| Nivel | Qué ves y qué puedes hacer |
| :--- | :--- |
| **Novato** (por defecto) | Solo el camino recomendado, sin consola. Los extras opcionales no se tocan. |
| **Intermedio** | Consola plegada. Eliges qué extras opcionales quitar. |
| **Avanzado** | Consola abierta y el comando exacto de cada cambio. |

En los tres niveles rigen las mismas reglas de seguridad. El nivel se cambia en **Ajustes**, donde también se eligen el tema (Tinta, Viñeta, Globo, Recreativa o Grok), el idioma (español o inglés) y, en Accesibilidad, el tipo y el tamaño de letra.

## Cómo conseguir el instalador

El instalador de Windows (`Globbie_<versión>_x64-setup.exe`) lo construye el CI de GitHub como artefacto `Globbie-instalador` del job `windows` (el repositorio es público; para bajar los artefactos del CI hace falta iniciar sesión en GitHub). El mismo job saca también **Globbie Testers** (`Globbie Testers_<versión>_x64-setup.exe`, artefacto `Globbie-testers-instalador`): el mismo código compilado con la feature `testers`, que solo enseña los pasos 1 a 3 y cuyo núcleo rechaza toda orden que cambie el móvil (`crates/globbie-core/src/edition.rs`). Se instala aparte y guarda sus datos en `%LOCALAPPDATA%\Globbie-testers`. Es el que se pasa a los testers con `docs/pruebas/guia-testers.md`. Los pasos para bajarlo, instalarlo y probarlo con un móvil real están en las guías de prueba:

- [Hito 1: solo lectura](docs/pruebas/hito1-solo-lectura.md)
- [Hito 2: limpieza con el Samsung A57](docs/pruebas/hito2-limpieza-a57.md)
- [Hito 3: Vivo X500 Pro Max, pasos 4 a 9](docs/pruebas/hito3-vivo.md)

### Verificación

El instalador aún **no está firmado**, así que Windows mostrará el aviso de SmartScreen («Windows protegió su PC»). Descárgalo solo desde el CI de este repositorio.

## Para desarrolladores

- `crates/globbie-core/`: el núcleo en Rust (adb, platform-tools, copia, perfiles, verificador, descargas, instalación, limpieza, historial). No depende de Tauri.
- `src-tauri/`: la capa fina de Tauri 2 (comandos y eventos).
- `ui/`: la interfaz en React + TypeScript.
- `profiles/`: perfiles por marca y ROM, con sus listas de paquetes y guías (ver [profiles/README.md](profiles/README.md)).
- `docs/`: diseño, planes, guías de prueba y capturas.
- `tools/`: utilidades, como `redact_capture.py` para anonimizar las copias de un móvil real.
- `.github/workflows/`: el CI que compila, prueba y empaqueta el instalador.

```sh
cargo test -p globbie-core
cargo test -p globbie-app
npm --prefix ui ci && npm --prefix ui test
```

El diseño completo está en [docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md](docs/superpowers/specs/2026-12-13-globbie-windows-app-design.md).

## Traducciones

La interfaz y las guías ilustradas están en español y en inglés (los textos de la interfaz viven en `ui/src/i18n/`; los de las guías, en `profiles/*/guides/` y `profiles/*/guides/en/`). El móvil debe estar en español para que las guías coincidan con lo que ves en pantalla: en inglés se traducen las explicaciones y los menús del móvil se dejan como aparecen.

## Agradecimientos

* [Universal Android Debloater Next Generation (UAD-ng)](https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation/), cuyas listas se usaron como referencia para contrastar las nuestras. De ahí salen también las etiquetas de seguridad de Limpieza: la lista (GPL-3) no va dentro de Globbie, se descarga de su repositorio al PC de quien la usa
* [Canta](https://github.com/samolego/Canta) de @samolego, en cuyo README se inspiran la estructura y el aviso de este
* [Prune](https://github.com/cyb3rl00m/prune-debloater), referencia visual de la interfaz (solo ideas, nada de código)
* Las [platform-tools](https://developer.android.com/tools/releases/platform-tools) de Google y [Tauri](https://tauri.app/)

## Licencia

Este proyecto se distribuye bajo la GNU GPL v3.0. El texto completo está en [LICENSE](LICENSE).
