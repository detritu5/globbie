# Diseño · Bloque 1: Estabilidad y experiencia diaria

- **Fecha:** 2026-12-21
- **Estado:** Aprobado por Detri
- **Base:** `claude/project-thread-iuc0cy`

## 1. Objetivo y por qué

Mejorar la claridad y seguridad del uso diario de Globbie: evitar confusiones si se cambia de móvil
conectado con la app abierta, reducir el desplazamiento en listas largas (Limpieza e Historial) y
dar información real durante las esperas.

## 2. Reglas y límites

- Cero escrituras nuevas por ADB; `safety.rs`, `adb/guard.rs` y `adb/write.rs` no se relajan.
- Todos los textos nuevos van a la vez en `ui/src/i18n/es.json` y `ui/src/i18n/en.json`.
- El agente no ejecuta `adb` contra un móvil real.

## 3. Enfoques valorados

1. **Enfoque A (una sola PR con Rust y React):** todo junto, pero mezcla núcleo y UI y retrasa la
   revisión y la validación local de la parte de interfaz.
2. **Enfoque B (dos PRs pequeñas — elegido):**
   - **PR 1A (`antigravity/bloque1a-filtros-y-cambio-movil`):** solo interfaz, verificable al 100%
     en local (`npm --prefix ui test` + `build`).
   - **PR 1B (`antigravity/bloque1b-bateria-y-progreso`):** núcleo Rust + interfaz (batería en la
     tarjeta lateral con aviso <30% y progreso real `X de N` en Copia e Informe).

## 4. Alcance aprobado

### PR 1A (Interfaz)
1. **Buscador y filtros en Limpieza (`ui/src/steps/Debloat.tsx`):** barra de búsqueda por nombre,
   paquete o nota + chips de estado (`Todas`, `Para quitar`, `Bloqueadas`). Mantiene intactas las
   selecciones al filtrar y ofrece «Limpiar filtro» si no hay coincidencias.
2. **Buscador y filtros en Historial (`ui/src/history/History.tsx`):** barra de búsqueda por nombre,
   paquete o etiqueta de ajuste + chips de estado (`Todos`, `Activos`, `Restaurados`, `Protegidos`),
   ocultando lotes vacíos tras el filtro.
3. **Detección de cambio de móvil en caliente (`ui/src/App.tsx`):** mientras haya un móvil en
   sesión y no haya escritura en marcha (`!writing`), sondea periódicamente `deviceState()`.
   Si detecta un número de serie distinto al actual, muestra un aviso claro y vuelve al paso 2
   («Conectar el móvil») limpiando el estado del móvil anterior.

### PR 1B (Núcleo Rust + Interfaz)
1. **Nivel de batería en la tarjeta lateral (`PhoneCard`):** reutiliza `dumpsys battery` (ya en la
   lista blanca de solo lectura) y avisa suavemente si baja del 30% y no está cargando.
2. **Progreso real `X de N` en Copia e Informe:** emite eventos de progreso desde `snapshot.rs` y
   `report.rs` y reemplaza la barra indeterminada por progreso real con etiqueta del paso actual.
