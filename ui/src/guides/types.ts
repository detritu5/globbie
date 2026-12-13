// Forma de las guías en diapositivas (globbie_core::profiles::GuideDto).

/** Zona de la ilustración que hay que tocar, en % de su ancho y alto. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SlideDto {
  illustration: string;
  title: string;
  body: string[];
  highlight: Rect | null;
  only_novato: boolean;
  /** Texto del SVG de la ilustración. */
  svg: string;
}

export interface GuideDto {
  id: string;
  title: string;
  slides: SlideDto[];
}
