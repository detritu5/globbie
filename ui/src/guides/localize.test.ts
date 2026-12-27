import { setLanguage } from "../i18n/t";
import { guideListTitle, localizeGuide } from "./localize";
import type { GuideDto, SlideDto } from "./types";

const slide = (title: string, body: string, svg: string): SlideDto => ({
  illustration: `${title}.svg`,
  title,
  body: [body],
  highlight: null,
  only_novato: false,
  open: null,
  check: null,
  wait_minutes: null,
  svg,
});

const spanish: GuideDto = {
  id: "g",
  title: "Guía en español",
  slides: [slide("Uno", "Texto uno", "<svg>es</svg>")],
};

const bilingual: GuideDto = {
  ...spanish,
  en: {
    title: "Guide in English",
    slides: [{ title: "One", body: ["English text"], svg: "<svg>en</svg>" }],
  },
};

test("con inglés y la interfaz en inglés se enseña el inglés", () => {
  setLanguage("en");
  const shown = localizeGuide(bilingual);
  expect(shown.title).toBe("Guide in English");
  expect(shown.slides[0].title).toBe("One");
  expect(shown.slides[0].body).toEqual(["English text"]);
  expect(shown.slides[0].svg).toBe("<svg>en</svg>");
  expect(guideListTitle({ title: "Guía en español", title_en: "Guide in English" })).toBe(
    "Guide in English",
  );
});

test("sin inglés se enseña el español aunque la interfaz esté en inglés", () => {
  setLanguage("en");
  const shown = localizeGuide(spanish);
  expect(shown.title).toBe("Guía en español");
  expect(shown.slides[0].title).toBe("Uno");
  expect(shown.slides[0].body).toEqual(["Texto uno"]);
  expect(shown.slides[0].svg).toBe("<svg>es</svg>");
  expect(guideListTitle({ title: "Guía en español" })).toBe("Guía en español");
});

test("si falta un texto o el SVG en inglés se usa el español", () => {
  setLanguage("en");
  const partial: GuideDto = {
    ...spanish,
    en: {
      title: "",
      slides: [{ title: "", body: [], svg: null }],
    },
  };
  const shown = localizeGuide(partial);
  expect(shown.title).toBe("Guía en español");
  expect(shown.slides[0].title).toBe("Uno");
  expect(shown.slides[0].body).toEqual(["Texto uno"]);
  expect(shown.slides[0].svg).toBe("<svg>es</svg>");
});

test("con la interfaz en español se enseña el español aunque haya inglés", () => {
  setLanguage("es");
  const shown = localizeGuide(bilingual);
  expect(shown.title).toBe("Guía en español");
  expect(shown.slides[0].title).toBe("Uno");
});
