# Diseño · Bloque 3: Post-OTA y resumen legible

- **Fecha:** 2026-12-21
- **Estado:** Aprobado por Detri
- **Base:** `antigravity/bloque2-modo-tester`

## 1. Objetivo y por qué

Cuando una actualización del sistema (OTA) cambia la compilación o reactiva apps que ya se habían
quitado, el usuario necesita un acceso directo y seguro para revisar la limpieza sin repetir pasos
innecesarios. Además, en el informe final es útil poder copiar o guardar un resumen legible en
texto plano (sin datos personales) aparte del ZIP técnico de registros.

## 2. Enfoques valorados

1. **Enfoque A (elegido):** aprovechar `SnapshotDiff` de la lectura rápida en `Backup.tsx` para
   detectar cambios post-OTA y saltar al paso 6 (`debloat`), más botones de copiar y guardar
   resumen legible `.txt` en `Report.tsx`. Solo interfaz, verificable al 100% en local.
2. **Enfoque B (descartado por ahora):** añadir un comando dedicado en núcleo Rust (`ota_recheck`)
   para revalidar ajustes y `appops` antes de la limpieza; más complejo y exige pruebas en móvil real.

## 3. Alcance aprobado (solo interfaz)

- En `ui/src/steps/Backup.tsx`: si `writes_allowed` y el `diff` de lectura rápida trae
  `build_changed` o `enabled.length > 0`, mostrar la tarjeta «Actualización del sistema detectada
  (OTA)» con botón directo «Revisar limpieza tras OTA» que abre el paso 6 (`debloat`).
- En `ui/src/steps/Report.tsx`: añadir botones «Copiar resumen legible» y «Guardar resumen (.txt)»
  generando un texto limpio (fecha, versión de Globbie, modelo, veredicto, cambios, estado de pasos
  y apps protegidas), sin número de serie ni datos personales.
- Todos los textos nuevos en `es.json` y `en.json`, con pruebas unitarias en `Backup.test.tsx` y
  `Report.test.tsx`.
