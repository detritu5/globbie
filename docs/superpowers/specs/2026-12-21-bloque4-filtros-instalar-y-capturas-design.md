# Diseño · Bloque 4: Filtros en Instalar apps y guía de capturas

- **Fecha:** 2026-12-21
- **Estado:** Aprobado por Detri
- **Base:** `antigravity/bloque3-post-ota-y-resumen`

## 1. Objetivo y por qué

Los catálogos (`profiles/*/apps_catalog.json`) ya incluyen las utilidades verificadas principales
(Shevery, InstallerX Revived, Obtainium, LocalSend, Bada, ShizuWall, Canta, Hail, aShell You…).
Añadir buscador y filtros en el paso 4 («Instalar apps») facilita localizar apps sin scroll largo
y mantiene coherencia visual con Limpieza e Historial. Además se documenta cómo regenerar las 6
capturas de `docs/capturas/` con el tema y el logo actuales.

## 2. Alcance aprobado

- En `ui/src/steps/InstallApps.tsx`: barra de búsqueda (nombre, paquete o notas) + chips de filtro
  (`Todas`, `Pendientes`, `Instaladas`) y botón «Limpiar filtro» si no hay coincidencias, sin perder
  las selecciones ni cambiar el comportamiento de Novato.
- En `docs/capturas/README.md`: guía breve para regenerar las 6 capturas con el logo actual, los
  temas actuales y sin datos personales.
- Claves en `ui/src/i18n/es.json` y `en.json` + prueba unitaria en `InstallApps.test.tsx`.
