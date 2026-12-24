import type { Language } from "../api";
import { getLanguage } from "../i18n/t";
import type { GuideDto, SlideDto, SlideLocaleDto } from "./types";

/** Título de la lista de guías: inglés si lo hay y la interfaz está en inglés. */
export function guideListTitle(
  guide: { title: string; title_en?: string | null },
  lang: Language = getLanguage(),
): string {
  if (lang === "en" && guide.title_en) return guide.title_en;
  return guide.title;
}

/**
 * Guía lista para pintar en el idioma de la interfaz. El español es el de siempre.
 * Si falta el inglés, o un texto o un SVG en inglés, se usa el español.
 */
export function localizeGuide(guide: GuideDto, lang: Language = getLanguage()): GuideDto {
  if (lang !== "en" || !guide.en) return guide;
  const en = guide.en;
  return {
    ...guide,
    title: en.title || guide.title,
    slides: guide.slides.map((slide, i) => localizeSlide(slide, en.slides[i])),
  };
}

function localizeSlide(slide: SlideDto, en: SlideLocaleDto | undefined): SlideDto {
  if (!en) return slide;
  return {
    ...slide,
    title: en.title || slide.title,
    body: en.body.length > 0 ? en.body : slide.body,
    svg: en.svg || slide.svg,
  };
}
