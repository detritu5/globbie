import { useRef } from "react";

/** A partir de aquí (px) es un arrastre y manda la dirección, no el cambio de lado. */
const DRAG_PX = 8;

/**
 * Deslizador de dos opciones con una palabra a cada lado. Regla de toda la app: izquierda = el
 * móvil se queda como está, derecha = Globbie actúa. `checked` es la derecha.
 */
export default function ChoiceSwitch({
  checked,
  onChange,
  off,
  on,
  label,
  disabled = false,
}: {
  checked: boolean;
  /** Solo se llama si la elección cambia. */
  onChange: (next: boolean) => void;
  off: string;
  on: string;
  /** Nombre para lectores de pantalla: lo que hace la derecha («Quitar Bixby»). */
  label: string;
  disabled?: boolean;
}) {
  const startX = useRef(0);
  const dragged = useRef(0);

  const choose = (next: boolean) => {
    if (!disabled && next !== checked) onChange(next);
  };

  return (
    <div className="choice-switch">
      <span aria-hidden="true" data-on={checked ? undefined : ""} onClick={() => choose(false)}>
        {off}
      </span>
      <input
        type="checkbox"
        role="switch"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onPointerDown={(e) => {
          startX.current = e.clientX;
          dragged.current = 0;
          // Así el gesto cuenta aunque se suelte fuera del deslizador (jsdom no lo tiene).
          e.currentTarget.setPointerCapture?.(e.pointerId);
        }}
        onPointerUp={(e) => {
          dragged.current = e.clientX - startX.current;
        }}
        onChange={() => {
          const dx = dragged.current;
          dragged.current = 0;
          choose(Math.abs(dx) >= DRAG_PX ? dx > 0 : !checked);
        }}
      />
      <span aria-hidden="true" data-on={checked ? "" : undefined} onClick={() => choose(true)}>
        {on}
      </span>
    </div>
  );
}
