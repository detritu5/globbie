# Globbie

Globbie es una app de Windows que guía, paso a paso, la "globalización" de móviles chinos Android: prepara el PC, conecta el móvil, hace una copia de seguridad y, en hitos posteriores, instala apps y limpia lo que sobra. De momento solo soporta el perfil Vivo con OriginOS 7.

## Estado

**En desarrollo, uso privado: no lo uses todavía.** El hito 1 es de solo lectura (pasos 1 a 3: preparar el PC, conectar el móvil y copia de seguridad). La app no cambia nada en el móvil.

## Cómo conseguir el instalador

El instalador de Windows lo construye el CI de GitHub (repositorio privado, hace falta iniciar sesión). Los pasos para bajarlo, instalarlo y hacer la prueba con el móvil real están en [docs/pruebas/hito1-solo-lectura.md](docs/pruebas/hito1-solo-lectura.md).

## Estructura

- `crates/globbie-core/`: el núcleo en Rust (adb, herramientas, copia, perfiles). No depende de Tauri.
- `src-tauri/`: la capa fina de Tauri 2 (comandos y eventos).
- `ui/`: la interfaz en React + TypeScript.
- `profiles/`: perfiles por marca y ROM, con sus listas de paquetes y guías.
- `docs/`: diseño, planes y guías de prueba.
- `.github/workflows/`: el CI que compila y empaqueta el instalador.
