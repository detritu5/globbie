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
  const startX = useRef<number | null>(null);
  /** El arrastre ya eligió: el clic que el navegador manda detrás (con ratón) no cuenta. */
  const skipClick = useRef(false);

  const choose = (next: boolean) => {
    if (!disabled && next !== checked) onChange(next);
  };

  return (
    <div className="choice-switch">
      <span aria-hidden="true" data-text={off} data-on={checked ? undefined : ""} onClick={() => choose(false)}>
        {off}
      </span>
      <input
        type="checkbox"
        role="switch"
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onPointerDown={(e) => {
          skipClick.current = false;
          startX.current = e.button === 0 ? e.clientX : null;
          // Así el gesto cuenta aunque se suelte fuera del deslizador (jsdom no lo tiene).
          if (e.button === 0) e.currentTarget.setPointerCapture?.(e.pointerId);
        }}
        onPointerUp={(e) => {
          if (startX.current === null) return;
          const dx = e.clientX - startX.current;
          startX.current = null;
          if (Math.abs(dx) < DRAG_PX) return;
          // Se elige aquí y no en el clic: con el dedo no hay clic después de arrastrar.
          skipClick.current = true;
          setTimeout(() => (skipClick.current = false));
          choose(dx > 0);
        }}
        onPointerCancel={() => (startX.current = null)}
        onKeyDown={() => (skipClick.current = false)}
        onChange={() => {
          if (skipClick.current) skipClick.current = false;
          else choose(!checked);
        }}
      />
      <span aria-hidden="true" data-text={on} data-on={checked ? "" : undefined} onClick={() => choose(true)}>
        {on}
      </span>
    </div>
  );
}
