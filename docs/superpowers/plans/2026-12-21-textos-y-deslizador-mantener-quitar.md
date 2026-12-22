# Textos claros y deslizador Mantener / Quitar: plan de implementación

> **Para agentes:** SUB-SKILL OBLIGATORIA: usa superpowers:subagent-driven-development o superpowers:executing-plans para ejecutar este plan tarea a tarea. Los pasos llevan casillas (`- [ ]`).

**Objetivo:** que en Instalar apps (paso 4) y Limpieza (paso 6) cada fila diga siempre lo que va a pasar de verdad con esa app, y que se elija con un deslizador.

**Arquitectura:** un componente nuevo, `ChoiceSwitch`, con una palabra a cada lado. Izquierda = el móvil se queda como está; derecha = Globbie actúa. La etiqueta de cada fila se calcula a partir de la elección, no de la acción teórica del plan. Solo cambia la interfaz (`ui/`); no se toca Rust, ni las listas, ni qué viene elegido por defecto, ni lo que se envía a `applyDebloat` / `installApps`.

**Tecnología:** React 19, TypeScript, Vitest + Testing Library, CSS propio (`ui/src/theme.css`).

**Origen:** petición de Detri del 21 dic 2026, resumida en «Qué se ha encontrado».

**Base:** rama `claude/project-thread-irhnia` (PR 12, sin fusionar), porque toca los mismos archivos.

![Maqueta en el tema Tinta](img/2026-12-21-deslizador-tinta.png)

## Qué se ha encontrado

| Dónde | Qué confunde | Causa |
| :--- | :--- | :--- |
| Paso 4, apps pendientes | A la derecha pone «Ya está instalada» | No es un estado: es el botón para marcarla a mano (`markButton`), pero parece una etiqueta |
| Paso 4, apps pendientes | No hay ningún texto que diga si se va a instalar | `rowStatus` devuelve `null` para las que faltan |
| Paso 4, apps ya instaladas | Casilla vacía y apagada junto a «Ya instalada» | Se pinta la casilla también en las terminadas |
| Paso 6, grupo 3 | «Se desinstala» aunque no se haya elegido quitarla | La etiqueta sale de `it.action`, sin mirar la selección |
| Paso 6, grupos 1 y 2 | Al marcar «Mantener» sigue poniendo «Se desinstala» | La misma causa |
| Paso 6, apps bloqueadas | «Se desinstala» junto a un candado que dice que no se toca | La misma causa |
| Paso 6 | Marcar significa «mantener» en los grupos 1 y 2, y «quitar» en el 3 | Dos casillas con sentido contrario |
| Paso 6, todo en «Mantener» | «No hay nada que quitar en tu móvil», y sí lo hay | Un solo texto para dos casos |
| Avisos del filtro (4 y 6) | Hablan de «marcadas», y ya no habrá casillas | Texto antiguo |
| Paso 7, título | «Apps que se blindan», aunque desmarques alguna | Texto fijo |

Revisados y sin cambios: paso 5, paso 8 e historial (sus etiquetas ya salen del estado real), la casilla «Entiendo y acepto» y la de «Restaurar todo» (una sola casilla con una sola frase).

## Restricciones globales

- Regla del deslizador, igual en toda la app: **izquierda = no se toca, derecha = Globbie actúa**.
- La selección por defecto no cambia: grupos 1 y 2 en «Quitar», grupo 3 en «Mantener».
- Todo texto nuevo va en `ui/src/i18n/es.json` y `en.json` con la misma clave (lo exige `t.test.ts`).
- El rojo es solo para peligro: el deslizador usa `--select`.
- El estado no se distingue solo por el color: también por la posición y la palabra en negrita.
- Novato no elige apps en el paso 4 (sus filas vienen bloqueadas): ve la etiqueta, sin deslizador.
- En Novato no aparece el grupo 3. No se cambia.
- Commits en español, con las pruebas en verde y las líneas de atribución de la sesión.

## Puntos de atención

1. **Arrastrar hacia el lado en el que ya está:** debe quedarse igual, no saltar al contrario (Tarea 1).
2. **Pulsar la palabra «Mantener» cuando ya está en Mantener:** no cambia nada (Tarea 1).
3. **Una instalación que falla:** la fila no puede seguir diciendo «Se instalará» (Tarea 3).
4. **Elegir «Mantener» con el filtro «Para quitar» puesto:** la fila sale de la lista y el recuento del botón baja (Tarea 2).
5. **Letra muy grande o ventana estrecha:** el deslizador baja de línea, no se corta ni tapa el nombre (Tarea 4).

---

### Tarea 1: componente `ChoiceSwitch`

**Archivos:**
- Crear: `ui/src/components/ChoiceSwitch.tsx`
- Crear: `ui/src/components/ChoiceSwitch.test.tsx`
- Modificar: `ui/src/theme.css` (después de `.toggle input`, línea 354)

**Interfaces:**
- Usa: nada.
- Produce:

```ts
export default function ChoiceSwitch(props: {
  checked: boolean;                    // true = derecha
  onChange: (next: boolean) => void;   // solo se llama si cambia
  off: string;                         // palabra de la izquierda
  on: string;                          // palabra de la derecha
  label: string;                       // nombre accesible, p. ej. «Quitar Bixby»
  disabled?: boolean;
}): JSX.Element
```

- [ ] **Paso 1: escribir las pruebas que fallan**

Con `off="Mantener" on="Quitar" label="Quitar Bixby"` y `const sw = screen.getByRole("switch", { name: "Quitar Bixby" })`:

```tsx
test("pulsar el deslizador cambia de lado", () => {
  // checked={false}
  fireEvent.click(sw);
  expect(onChange).toHaveBeenCalledWith(true);
});

test("cada palabra lleva a su lado y no hace nada si ya está ahí", () => {
  // checked={false}
  fireEvent.click(screen.getByText("Mantener"));
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Quitar"));
  expect(onChange).toHaveBeenCalledWith(true);
});

test("arrastrar hacia el lado en el que ya está no lo cambia", () => {
  // checked={true}
  fireEvent.pointerDown(sw, { clientX: 10, pointerId: 1 });
  fireEvent.pointerUp(sw, { clientX: 40, pointerId: 1 });
  fireEvent.click(sw);
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.pointerDown(sw, { clientX: 40, pointerId: 1 });
  fireEvent.pointerUp(sw, { clientX: 5, pointerId: 1 });
  fireEvent.click(sw);
  expect(onChange).toHaveBeenCalledWith(false);
});

test("la palabra elegida queda señalada", () => {
  // checked={true}
  expect(screen.getByText("Quitar")).toHaveAttribute("data-on");
  expect(screen.getByText("Mantener")).not.toHaveAttribute("data-on");
});

test("desactivado no responde", () => {
  // disabled
  expect(sw).toBeDisabled();
  fireEvent.click(screen.getByText("Quitar"));
  expect(onChange).not.toHaveBeenCalled();
});
```

- [ ] **Paso 2: comprobar que fallan**

`npm --prefix ui test -- ChoiceSwitch` → FAIL: no existe el módulo.

- [ ] **Paso 3: implementar `ChoiceSwitch`**

`<div className="choice-switch">` con: palabra izquierda, `<input type="checkbox" role="switch" aria-label={label}>` y palabra derecha. Las palabras son `<span aria-hidden="true" onClick>`, para que el lector de pantalla y el tabulador solo vean el interruptor. Arrastre: en `pointerdown` guarda `clientX` y llama a `setPointerCapture?.(pointerId)` (jsdom no lo tiene); en `pointerup` guarda la distancia. En `onChange` del input, si la distancia es de 8 px o más el valor es `distancia > 0`; si no, el contrario del actual. Después pone la distancia a 0. Nunca llama a `onChange` con el valor que ya tiene.

- [ ] **Paso 4: estilos**

```css
.choice-switch { flex: none; display: flex; align-items: center; gap: 8px; }
.choice-switch span { padding: 4px 2px; color: var(--muted); cursor: pointer; user-select: none; }
.choice-switch span[data-on] { color: var(--text); font-weight: 700; }
.choice-switch input { appearance: none; flex: none; margin: 0; width: 46px; height: 26px; border-radius: 999px; position: relative;
  border: max(2px, var(--line)) solid var(--muted); background: var(--surface-2); cursor: pointer; touch-action: none; }
.choice-switch input::before { content: ""; position: absolute; top: 50%; left: 3px; width: 16px; height: 16px; border-radius: 50%;
  background: var(--muted); transform: translateY(-50%); transition: left 0.15s; }
.choice-switch input:checked { background: var(--select); border-color: var(--select); }
.choice-switch input:checked::before { left: calc(100% - 19px); background: var(--surface); }
.choice-switch:has(input:disabled) { opacity: 0.5; }
.choice-switch:has(input:disabled) :is(span, input) { cursor: not-allowed; }
@media (prefers-reduced-motion: reduce) { .choice-switch input::before { transition: none; } }
```

- [ ] **Paso 5: comprobar que pasan**

`npm --prefix ui test -- ChoiceSwitch` → 5 pruebas PASS.

- [ ] **Paso 6: commit** — `Interfaz: deslizador de dos opciones (ChoiceSwitch)`

---

### Tarea 2: Limpieza dice lo que va a pasar

**Archivos:**
- Modificar: `ui/src/steps/Debloat.tsx` (`Row`, `Review`, texto de «nada elegido»)
- Modificar: `ui/src/i18n/es.json`, `ui/src/i18n/en.json`, `ui/src/theme.css`
- Probar: `ui/src/steps/Debloat.test.tsx`

**Interfaces:**
- Usa: `ChoiceSwitch` (Tarea 1).
- Produce: la clase `.tag.stays` (etiqueta de «no se toca»), que usa la Tarea 3.

**Textos** (se borran `debloat.keep_aria` y `debloat.blocked`, que ya no se usa):

| Clave | Español | Inglés |
| :--- | :--- | :--- |
| `debloat.stays` (nueva) | Se mantiene | Stays |
| `debloat.untouched` (nueva) | No se toca | Not touched |
| `debloat.tier_hint.1`, `.2` (nuevas) | Se quitan, salvo las que pongas en «Mantener». | These get removed, except the ones you set to «Keep». |
| `debloat.tier_hint.3` (nueva) | Se mantienen, salvo las que pongas en «Quitar». | These stay, except the ones you set to «Remove». |
| `debloat.all_kept` (nueva) | Has elegido mantener todas las apps: no se quitará nada. | You've chosen to keep every app: nothing will be removed. |
| `debloat.apply_one` / `_other` | Quitar {n} app / Quitar {n} apps | Remove {n} app / Remove {n} apps |
| `debloat.confirm_yes` | Sí, quitar | Yes, remove |
| `debloat.hidden_selected_one` | {n} app en «Quitar» oculta por el filtro: también se quitará | {n} app set to «Remove» hidden by the filter: it will be removed too |
| `debloat.hidden_selected_other` | {n} apps en «Quitar» ocultas por el filtro: también se quitarán | {n} apps set to «Remove» hidden by the filter: they will be removed too |

**Etiqueta de cada fila:**

| Estado | Etiqueta | Clase | Deslizador |
| :--- | :--- | :--- | :--- |
| `proposed`, elegida | `debloat.action.<acción>` | `tag <acción>` | en «Quitar» |
| `proposed`, no elegida | `debloat.stays` | `tag stays` | en «Mantener» |
| `blocked` | `debloat.untouched` | `tag stays` | no hay |

- [ ] **Paso 1: escribir las pruebas que fallan** (`rowOf = (n) => screen.getByText(n).closest("li")!`)

```tsx
test("la etiqueta de cada fila sigue al deslizador", async () => {
  setup("intermedio");
  await screen.findByText("Bixby");
  // Grupo 3: viene en «Mantener» y no dice que se quite.
  expect(within(rowOf("Bixby")).getByText("Se mantiene")).toBeInTheDocument();
  expect(within(rowOf("Bixby")).queryByText("Se desactiva")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Quitar Bixby" }));
  expect(within(rowOf("Bixby")).getByText("Se desactiva")).toBeInTheDocument();
  // Grupo 2: viene en «Quitar»; al mantenerla deja de decir que se desinstala.
  const tips = screen.getByRole("switch", { name: "Quitar Consejos" });
  expect(tips).toBeChecked();
  fireEvent.click(tips);
  expect(within(rowOf("Consejos")).getByText("Se mantiene")).toBeInTheDocument();
  expect(within(rowOf("Consejos")).queryByText("Se desinstala")).not.toBeInTheDocument();
});

test("una app bloqueada dice que no se toca y no tiene deslizador", async () => {
  setup("intermedio");
  await screen.findByText("Samsung Internet");
  const row = within(rowOf("Samsung Internet"));
  expect(row.getByText("No se toca")).toBeInTheDocument();
  expect(row.queryByText("Se desinstala")).not.toBeInTheDocument();
  expect(row.queryByRole("switch")).not.toBeInTheDocument();
});

test("con todo en Mantener no dice que no haya nada que quitar", async () => {
  setup("novato");
  await screen.findByText("Consejos");
  for (const sw of screen.getAllByRole("switch")) fireEvent.click(sw);
  expect(screen.getByText("Has elegido mantener todas las apps: no se quitará nada.")).toBeInTheDocument();
  expect(screen.queryByText("No hay nada que quitar en tu móvil con este nivel.")).not.toBeInTheDocument();
});

test("con el filtro «Para quitar», mantener una app la saca de la lista y baja el recuento", async () => {
  setup("intermedio");
  await screen.findByText("Consejos");
  fireEvent.click(screen.getByRole("button", { name: "Para quitar" }));
  fireEvent.click(screen.getByRole("switch", { name: "Quitar Consejos" }));
  expect(screen.queryByText("Consejos")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Quitar 2 apps" })).toBeInTheDocument();
});
```

- [ ] **Paso 2: comprobar que fallan** — `npm --prefix ui test -- Debloat` → FAIL en las 4 nuevas.

- [ ] **Paso 3: implementar.** `Row` usa un solo `ChoiceSwitch` para los tres grupos: `checked={selected}`, `off=debloat.keep`, `on=debloat.remove`, `label=debloat.remove_aria`. `debloat.tier_hint.<n>` va bajo el título del grupo solo si alguna fila visible es `proposed`. Con 0 elegidas: `debloat.all_kept` si hay alguna `proposed` visible para el nivel, si no `debloat.nothing`. `toggle(pkg)` y `chosen(plan)` no cambian. CSS: `.tag.stays { border-style: dashed; }`.

- [ ] **Paso 4: adaptar las pruebas antiguas sin quitar comprobaciones.** `checkbox "Mantener X"` pasa a `switch "Quitar X"` con el estado invertido; `checkbox "Quitar Bixby"` a `switch`; «Aplicar N cambios» a «Quitar N apps»; «Sí, aplicar» a «Sí, quitar»; y los dos avisos del filtro a su texto nuevo. Busca también en `ui/src/App.test.tsx`. Las listas que se esperan en `applyDebloat` **no cambian**: si alguna falla, es un error del código.

- [ ] **Paso 5: comprobar que pasan** — `npm --prefix ui test -- Debloat App t.test` → PASS.

- [ ] **Paso 6: commit** — `Limpieza: deslizador Mantener / Quitar y etiquetas según lo elegido`

---

### Tarea 3: Instalar apps dice lo que va a pasar

**Archivos:**
- Modificar: `ui/src/steps/InstallApps.tsx` (`rowStatus`, `markButton`, filas de Herramientas y de Opcionales)
- Modificar: `ui/src/i18n/es.json`, `ui/src/i18n/en.json`, `ui/src/theme.css`
- Probar: `ui/src/steps/InstallApps.test.tsx`

**Interfaces:**
- Usa: `ChoiceSwitch` (Tarea 1) y `.tag.stays` (Tarea 2).
- Produce: nada para otras tareas.

**Textos:**

| Clave | Español | Inglés |
| :--- | :--- | :--- |
| `install.will` (nueva) | Se instalará | Will be installed |
| `install.wont` (nueva) | No se instalará | Won't be installed |
| `install.not_installed` (nueva) | Sin instalar | Not installed |
| `install.choose_on` (nueva) | Instalar | Install |
| `install.choose_off` (nueva) | No instalar | Don't install |
| `install.choose_aria` (nueva) | Instalar {name} | Install {name} |
| `install.mark_installed` | ¿Ya la tienes? Márcala como instalada | Already have it? Mark it as installed |
| `install.optional_intro` | Solo se instalan las que elijas. | Only the ones you choose are installed. |
| `install.play_installed` | Ya instalada | Already installed |
| `install.hidden_selected_one` | {n} app que se instalará está oculta por el filtro | {n} app that will be installed is hidden by the filter |
| `install.hidden_selected_other` | {n} apps que se instalarán están ocultas por el filtro | {n} apps that will be installed are hidden by the filter |

**Etiqueta de cada fila** (gana la primera que se cumpla):

| Condición | Etiqueta | Deslizador |
| :--- | :--- | :--- |
| `status === "installed"` | Ya instalada | no hay |
| `marked` | Marcada por ti como instalada | no hay |
| `status === "disabled"` | Instalada pero desactivada | sí |
| hay resultado y no es `installed` ni `already_installed` | Sin instalar (`tag stays`) | sí |
| elegida | Se instalará (`tag install`) | en «Instalar» |
| no elegida | No se instalará (`tag stays`) | en «No instalar» |

En Novato no hay deslizador en ninguna fila. Las grabadoras de llamadas siguen con su selector de una sola opción y llevan etiqueta solo en los tres primeros casos.

- [ ] **Paso 1: escribir las pruebas que fallan** (`rowOf` como en la Tarea 2)

```tsx
test("una app pendiente dice si se instalará, no que ya está instalada", async () => {
  setup("intermedio");
  await screen.findByText("Canta");
  expect(screen.queryByText("Ya está instalada")).not.toBeInTheDocument();
  expect(within(rowOf("Canta")).getByText("Se instalará")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("switch", { name: "Instalar Canta" }));
  expect(within(rowOf("Canta")).getByText("No se instalará")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Instalar 1 app" })).toBeInTheDocument();
});

test("una app ya instalada solo lleva su etiqueta", async () => {
  setup("intermedio");
  await screen.findByText("InstallerX Revived");
  const row = within(rowOf("InstallerX Revived"));
  expect(row.getByText("Ya instalada")).toBeInTheDocument();
  expect(row.queryByRole("switch")).not.toBeInTheDocument();
  expect(row.queryByRole("button")).not.toBeInTheDocument();
});

test("si la instalación falla la fila dice Sin instalar", async () => {
  vi.mocked(api.installApps).mockResolvedValue(
    outcome([["canta", { kind: "not_confirmed_on_phone", message: "Canta: sin confirmar en el móvil." }]]),
  );
  setup("intermedio");
  fireEvent.click(await screen.findByRole("button", { name: "Instalar 2 apps" }));
  expect(await within(rowOf("Canta")).findByText("Sin instalar")).toBeInTheDocument();
  expect(within(rowOf("Canta")).queryByText("Se instalará")).not.toBeInTheDocument();
});
```

En `novato_rows_are_locked`, las comprobaciones de las casillas pasan a: `screen.queryByRole("switch")` no existe, y las filas de Shevery y Canta dicen «Se instalará». Lo que se espera en `installApps` (`["shevery", "canta"]`) no cambia.

- [ ] **Paso 2: comprobar que fallan** — `npm --prefix ui test -- InstallApps` → FAIL en las nuevas.

- [ ] **Paso 3: implementar.** `rowStatus(r, chosen, result): { text: string; cls: string } | null` sigue la tabla. Una sola función pinta la fila de Herramientas y la de Opcionales (hoy está duplicada); conserva el progreso, el resultado y el aviso (`warning`). `markButton` pasa a ir **debajo del nombre**, dentro de `.plan-main`, con `className="link-btn"` y nombre accesible `«texto»: «app»`. CSS: `.tag.install` se suma a la regla de `.tag.uninstall`, y

```css
.link-btn { background: none; border: 0; padding: 0; margin-top: 6px; color: var(--muted); font-size: 0.93rem;
  text-decoration: underline; text-underline-offset: 3px; }
```

- [ ] **Paso 4: adaptar las pruebas antiguas sin quitar comprobaciones.** `checkbox "Canta"` y `"Shevery"` pasan a `switch "Instalar …"`; el botón «Ya está instalada» se busca con `/Márcala como instalada/`; en la prueba de marcar a mano, la fila marcada no tiene deslizador en vez de tener la casilla apagada; los avisos del filtro pasan al texto nuevo. En `play_store_button_polls_until_installed`, «Instalada» pasa a «Ya instalada» y se busca dentro de la fila de Play Store, porque InstallerX lleva la misma etiqueta.

- [ ] **Paso 5: comprobar que pasan** — `npm --prefix ui test -- InstallApps t.test` → PASS.

- [ ] **Paso 6: commit** — `Instalar apps: estado claro en cada fila y deslizador Instalar / No instalar`

---

### Tarea 4: repaso final, vista real y documentación

**Archivos:**
- Modificar: `ui/src/i18n/es.json`, `en.json` (`notif.title`), `ui/src/theme.css`, `HANDOFF.md`, `README.md:80`
- Modificar: `docs/pruebas/hito2-limpieza-a57.md` (líneas 43-48 y 70), `docs/pruebas/hito3-vivo.md:57`
- Rehacer: `docs/capturas/instalar.png`, `docs/capturas/limpieza.png`

- [ ] **Paso 1: paso 7.** `notif.title` pasa a «Apps que puedes blindar» / «Apps you can shield». Ajusta las pruebas que lo busquen.
- [ ] **Paso 2: ventana estrecha y letra grande.** `.plan-row { flex-wrap: wrap; }` y `.plan-main { flex: 1 1 240px; }`.
- [ ] **Paso 3: guías.** Cambia «casilla Mantener / Quitar», «Aplicar N cambios» y «Ya está instalada» por el deslizador y los textos nuevos. En la guía del A57, «marca Mantener» pasa a «pon el deslizador en Mantener».
- [ ] **Paso 4: mirarlo de verdad.** Con Playwright y las respuestas de Tauri simuladas, abre los pasos 4 y 6 en los tres temas, en español e inglés, a 1280 × 800 y a 900 × 700 con la letra más grande. Se espera: ningún texto cortado ni montado; el arrastre de verdad funciona en los dos sentidos, también si se suelta fuera del deslizador; con el tabulador y la barra espaciadora se cambia. Rehaz las dos capturas según `docs/capturas/README.md`.
- [ ] **Paso 5: todo en verde** — `npm --prefix ui test` y `npm --prefix ui run build` → sin fallos (hoy: 252 pruebas).
- [ ] **Paso 6: `HANDOFF.md`** (tabla de ramas y registro de turnos) y commit — `Guías, capturas y HANDOFF con el deslizador nuevo`.
