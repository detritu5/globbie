import "@testing-library/jest-dom/vitest";
import { beforeEach } from "vitest";
import { setLanguage } from "./i18n/t";

// jsdom dice «en-US»; las pruebas leen los textos en español, el idioma de partida de la app.
Object.defineProperty(window.navigator, "language", { value: "es-ES", configurable: true });

beforeEach(() => {
  setLanguage("es");
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.font;
  document.documentElement.style.removeProperty("--text-scale");
});
