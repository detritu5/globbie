// Forma de las guías en diapositivas (globbie_core::profiles::GuideDto).

/** Zona de la ilustración que hay que tocar, en % de su ancho y alto. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Pantalla de Ajustes que la diapositiva abre en el móvil. */
export interface OpenOnPhone {
  action: string;
  package: string | null;
}

/** Lo que la app lee del móvil para saber si el usuario ya hizo lo que pide la diapositiva. */
export type SlideCheck =
  | { kind: "setting"; detail: { namespace: "global" | "secure" | "system"; key: string; equals: string } }
  | { kind: "default_ime_is_gboard" }
  | { kind: "package_enabled"; detail: { package: string } }
  | { kind: "package_installed"; detail: { package: string } };

export interface SlideDto {
  illustration: string;
  title: string;
  body: string[];
  highlight: Rect | null;
  only_novato: boolean;
  /** «Abrir en el móvil». */
  open: OpenOnPhone | null;
  /** Comprobación automática. */
  check: SlideCheck | null;
  /** Cuenta atrás de espera, en minutos. */
  wait_minutes: number | null;
  /** Texto del SVG de la ilustración. */
  svg: string;
}

export interface GuideDto {
  id: string;
  title: string;
  slides: SlideDto[];
}
