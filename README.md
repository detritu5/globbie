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
> **En desarrollo y de uso privado.** Globbie aún no está terminada: por favor, no la uses ni la compartas hasta que se publique la primera versión.

---

## 📖 Qué es

Los móviles chinos (Vivo, OPPO, OnePlus, Xiaomi, realme…) vienen con una ROM pensada para China: sin servicios de Google, con un instalador que bloquea apps de fuera, apps y telemetría que no sirven en otro país y notificaciones que llegan tarde. Globbie conecta el móvil al PC por ADB y lo deja **lo más parecido posible a su versión global, manteniendo la ROM china**.

Lo hace con un asistente paso a paso pensado para quien nunca ha usado ADB: prepara el PC, guía la conexión con diapositivas ilustradas, hace una copia de seguridad, limpia lo que sobra en lotes con comprobaciones y deja deshacerlo todo.

- ✅ Sin root, sin desbloquear el bootloader y sin cambiar de ROM
- ✅ Copia de seguridad del móvil antes de tocar nada
- ✅ Todo cambio se puede deshacer: uno, un lote o todo
- ✅ Lista de paquetes **intocables** que ningún nivel puede saltarse
- ✅ Tres niveles de usuario: **Novato**, **Intermedio** y **Avanzado**
- ✅ También para móviles globales, empezando por Samsung (One UI)
- ⚠️ Sin bloqueos *permanentes*, pero si algo crítico falla puede hacer falta restaurar **antes de reiniciar** y, en el peor caso, **restablecer el móvil de fábrica**

\* Solo se usan cuatro órdenes de escritura, siempre con `--user 0`: `pm uninstall -k`, `pm disable-user`, `pm enable` y `cmd package install-existing`. **Algunas apps del sistema** no se dejan quitar ni desactivar sin root: Globbie las marca como «Protegido por el sistema» y las deja como estaban.

---

## Capturas

| <img width="256" src="docs/capturas/conectar.png"> | <img width="256" src="docs/capturas/copia.png"> | <img width="256" src="docs/capturas/limpieza.png"> |
|:---:|:---:|:---:|
| Conectar el móvil | Copia de seguridad | Limpieza |
| <img width="256" src="docs/capturas/informe.png"> | <img width="256" src="docs/capturas/historial.png"> |  |
| Informe final | Restaurar e historial |  |

Las ilustraciones de las guías son dibujos propios de cada marca, no capturas reales del móvil.

### Móviles compatibles

| Perfil | Móvil | Estado |
| :--- | :--- | :--- |
| `vivo-originos7` | Vivo X500 Pro Max (OriginOS 7, Android 17, MediaTek) | Listas teóricas, pendiente de probar con el móvil real |
| `samsung-oneui` | Samsung Galaxy A57 (One UI 9, Android 17) | Copia de solo lectura probada; limpieza pendiente de probar |
| Próximamente | OPPO, OnePlus, Xiaomi y realme (ColorOS, HyperOS) | — |

Un móvil que no encaja con ningún perfil entra en **modo solo lectura**: Globbie hace la copia y el informe, pero no cambia nada.

## Cómo se usa

1. **Preparar el PC:** Globbie busca adb, descarga o actualiza las platform-tools oficiales de Google (tras aceptar su licencia y comprobar la suma SHA-256) y no toca el adb de Android Studio.
2. **Conectar el móvil:** activa la depuración USB siguiendo las diapositivas y acepta el aviso del PC en el móvil. Globbie lo detecta sola.
3. **Copia de seguridad:** guarda el estado original del móvil (paquetes, ajustes, teclado, registros) en el PC. Sin copia no se toca nada.
4. **Instalar apps** *(próximamente)*: apps de Google y herramientas libres desde sus GitHub oficiales.
5. **Quitar el bloqueo del instalador** *(próximamente, solo en ROM china)*.
6. **Limpieza:** revisa la lista, pulsa «Mantener» en lo que quieras conservar y aplica. Se hace en lotes de 8 y, después de cada lote, se comprueba que el móvil sigue sano.
7. **Notificaciones** *(próximamente)*: que lleguen a tiempo las apps importantes.
8. **Ajustes en el móvil** *(próximamente)*: guías para lo que solo se puede hacer a mano.
9. **Informe final:** vuelve a comprobar el móvil y solo dice «Todo en orden. Ya puedes reiniciar el móvil.» si de verdad lo está.

Si algo va mal, Globbie para, muestra una **alerta roja** y ofrece «Restaurar el último lote» o «Restaurar todo». Nunca propone reiniciar con el móvil a medias.

### Niveles

| Nivel | Qué ves y qué puedes hacer |
| :--- | :--- |
| **Novato** (por defecto) | Solo el camino recomendado, sin consola. Los extras opcionales no se tocan. |
| **Intermedio** | Consola plegada. Eliges qué extras opcionales quitar. |
| **Avanzado** | Consola abierta y el comando exacto de cada cambio. |

En los tres niveles rigen las mismas reglas de seguridad.

## Cómo conseguir el instalador

El instalador de Windows (`Globbie_<versión>_x64-setup.exe`) lo construye el CI de GitHub como artefacto `Globbie-instalador` del job `windows` (repositorio privado: hace falta iniciar sesión). Los pasos para bajarlo, instalarlo y probarlo con un móvil real están en las guías de prueba:

- [Hito 1: solo lectura](docs/pruebas/hito1-solo-lectura.md)
- [Hito 2: limpieza con el Samsung A57](docs/pruebas/hito2-limpieza-a57.md)

### Verificación

El instalador aún **no está firmado**, así que Windows mostrará el aviso de SmartScreen («Windows protegió su PC»). Descárgalo solo desde el CI de este repositorio.

## Para desarrolladores

- `crates/globbie-core/`: el núcleo en Rust (adb, platform-tools, copia, perfiles, verificador, limpieza, historial). No depende de Tauri.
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

De momento Globbie está solo en español (los textos de la interfaz viven aparte, en `ui/src/i18n/`, para poder traducirlos más adelante). El móvil debe estar en español para que las guías coincidan con lo que ves en pantalla.

## Agradecimientos

* [Universal Android Debloater Next Generation (UAD-ng)](https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation/), cuyas listas se usaron como referencia para contrastar las nuestras (no se incluyen en la app)
* [Canta](https://github.com/samolego/Canta) de @samolego, en cuyo README se inspiran la estructura y el aviso de este
* [Prune](https://github.com/cyb3rl00m/prune-debloater), referencia visual de la interfaz (solo ideas, nada de código)
* Las [platform-tools](https://developer.android.com/tools/releases/platform-tools) de Google y [Tauri](https://tauri.app/)

## Licencia

Todavía sin licencia: todos los derechos reservados. Se decidirá al publicar la primera versión.
