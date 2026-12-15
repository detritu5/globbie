# Globbie

Globbie es una app de Windows que guía, paso a paso, la "globalización" de móviles chinos Android: prepara el PC, conecta el móvil, hace una copia de seguridad y, en hitos posteriores, instala apps y limpia lo que sobra. De momento solo soporta el perfil Vivo con OriginOS 7.

## Estado

**En desarrollo, uso privado: no lo uses todavía.** Los pasos 1 a 3 (preparar el PC, conectar el móvil y copia de seguridad) son de solo lectura. Desde el hito 2 la limpieza cambia cosas en el móvil, y el hito 3 añade los pasos 4 a 9 (instalar apps, quitar el bloqueo del instalador, limpieza, notificaciones, ajustes a mano e informe). Todo se puede deshacer desde «Restaurar e historial».

## Cómo conseguir el instalador

El instalador de Windows lo construye el CI de GitHub (repositorio privado, hace falta iniciar sesión). Los pasos para bajarlo, instalarlo y hacer la prueba con el móvil real están en [docs/pruebas/hito1-solo-lectura.md](docs/pruebas/hito1-solo-lectura.md) (hito 1), [docs/pruebas/hito2-limpieza-a57.md](docs/pruebas/hito2-limpieza-a57.md) (limpieza del Samsung) y [docs/pruebas/hito3-vivo.md](docs/pruebas/hito3-vivo.md) (Vivo X500 Pro Max, pasos 4 a 9).

## Estructura

- `crates/globbie-core/`: el núcleo en Rust (adb, herramientas, copia, perfiles). No depende de Tauri.
- `src-tauri/`: la capa fina de Tauri 2 (comandos y eventos).
- `ui/`: la interfaz en React + TypeScript.
- `profiles/`: perfiles por marca y ROM, con sus listas de paquetes y guías.
- `docs/`: diseño, planes y guías de prueba.
- `.github/workflows/`: el CI que compila y empaqueta el instalador.
