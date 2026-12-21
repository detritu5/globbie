# Diseño · Bloque 2: Modo tester y versión visible

- **Fecha:** 2026-12-21
- **Estado:** Aprobado por Detri
- **Base:** `antigravity/bloque1b-bateria-y-progreso`

## 1. Objetivo y por qué

Facilitar el trabajo de los testers que prueban marcas aún en solo lectura (Honor, OPPO, Xiaomi…):
al terminar la copia deben ver con claridad cómo enviar el ZIP anonimizado junto con una ficha
corta sin datos personales, y la versión de Globbie debe ser visible para identificar la compilación.

## 2. Enfoques valorados

1. **Enfoque A (elegido):** tarjeta «Modo tester · Solo lectura» con botón de copiar ficha sin
   datos personales + versión de Globbie visible en la barra lateral, sin llamadas a GitHub Releases
   mientras el repositorio siga siendo privado.
2. **Enfoque B (descartado por ahora):** añadir comprobación remota de actualizaciones contra
   GitHub Releases (daría 404 sin token en un repositorio privado).

## 3. Alcance aprobado (solo interfaz)

- En `ui/src/steps/Backup.tsx`: cuando `!writes_allowed`, mostrar una tarjeta destacada con el
  aviso de solo lectura y un botón «Copiar ficha para enviar» que copia al portapapeles un resumen
  sin número de serie ni datos personales (versión, marca, modelo/nombre comercial, ROM, Android,
  SoC, número de apps y estado del perfil).
- En `ui/src/components/Sidebar.tsx`: mostrar la versión de la app (`v0.1.0`, desde `package.json`)
  al pie de la barra lateral.
- Todos los textos nuevos en `es.json` y `en.json`, con pruebas unitarias en `Backup.test.tsx` y
  `Sidebar.test.tsx`.
