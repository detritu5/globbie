import { render, screen, fireEvent, act } from "@testing-library/react";
import { afterEach, beforeEach, vi } from "vitest";
import SlideViewer from "./SlideViewer";
import type { GuideDto, SlideDto } from "./types";
import * as api from "../api";
import { setLanguage } from "../i18n/t";

vi.mock("../api");

beforeEach(() => {
  vi.clearAllMocks();
});

const slide = (title: string, over: Partial<SlideDto> = {}): SlideDto => ({
  illustration: `${title.toLowerCase()}.svg`,
  title,
  body: [`Texto de ${title}`],
  highlight: null,
  only_novato: false,
  open: null,
  check: null,
  wait_minutes: null,
  svg: `<svg xmlns="http://www.w3.org/2000/svg"><text>${title}</text></svg>`,
  ...over,
});

const guide: GuideDto = {
  id: "g",
  title: "Guía de prueba",
  slides: [slide("Uno"), slide("Dos", { only_novato: true }), slide("Tres")],
};

test("intermedio salta las diapositivas only_novato", () => {
  const onFinish = vi.fn();
  const { unmount } = render(<SlideViewer guide={guide} level="intermedio" onFinish={onFinish} />);
  expect(screen.getByRole("heading", { name: "Uno" })).toBeInTheDocument();
  expect(screen.getByText("Diapositiva 1 de 2")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Anterior" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
  expect(screen.getByRole("heading", { name: "Tres" })).toBeInTheDocument();
  expect(screen.queryByText("Texto de Dos")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Hecho" }));
  expect(onFinish).toHaveBeenCalledTimes(1);
  unmount();

  render(<SlideViewer guide={guide} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByText("Diapositiva 1 de 3")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
  expect(screen.getByRole("heading", { name: "Dos" })).toBeInTheDocument();
});

test("el recuadro de highlight se pinta en su posición", () => {
  const g: GuideDto = {
    ...guide,
    slides: [slide("Uno", { highlight: { x: 8, y: 62, w: 84, h: 9 } }), slide("Tres")],
  };
  const { container } = render(<SlideViewer guide={g} level="novato" onFinish={vi.fn()} />);
  const box = screen.getByTestId("slide-highlight");
  expect(box).toHaveStyle({ left: "8%", top: "62%", width: "84%", height: "9%" });
  const img = screen.getByRole("img", { name: "Uno" });
  expect(img.getAttribute("src")).toBe(
    "data:image/svg+xml;utf8," + encodeURIComponent(g.slides[0].svg),
  );
  // Nunca se inyecta el SVG como HTML.
  expect(container.querySelector("svg")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
  expect(screen.queryByTestId("slide-highlight")).not.toBeInTheDocument();
});

const openSlide = (over: Partial<SlideDto> = {}) =>
  slide("Abrir", { open: { action: "android.settings.SETTINGS", package: null }, ...over });

test("slide_open_and_check_buttons", async () => {
  // La diapositiva «Dos» solo es para novatos: en Intermedio el índice del PC sigue siendo el del archivo.
  const g: GuideDto = {
    id: "gu",
    title: "Guía",
    slides: [
      slide("Uno"),
      slide("Dos", { only_novato: true }),
      openSlide({ check: { kind: "default_ime_is_gboard" } }),
    ],
  };
  vi.mocked(api.openSlide).mockResolvedValue(undefined);
  vi.mocked(api.runSlideCheck).mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(<SlideViewer guide={g} level="intermedio" onFinish={vi.fn()} />);
  expect(screen.queryByRole("button", { name: "Abrir en el móvil" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Comprobar" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));

  fireEvent.click(screen.getByRole("button", { name: "Abrir en el móvil" }));
  expect(api.openSlide).toHaveBeenCalledWith("gu", 2, null);

  fireEvent.click(screen.getByRole("button", { name: "Comprobar" }));
  expect(await screen.findByText("Todavía no: revisa el paso")).toBeInTheDocument();
  expect(api.runSlideCheck).toHaveBeenCalledWith("gu", 2);
  fireEvent.click(screen.getByRole("button", { name: "Comprobar" }));
  const ok = await screen.findByRole("status");
  expect(ok).toHaveTextContent("Hecho");
  expect(screen.queryByText("Todavía no: revisa el paso")).not.toBeInTheDocument();
});

test("pasa el paquete a open_slide y enseña el error si no se pudo abrir ni comprobar", async () => {
  const g: GuideDto = { id: "reglas-notificaciones", title: "Reglas", slides: [openSlide({ check: { kind: "default_ime_is_gboard" } })] };
  vi.mocked(api.openSlide).mockRejectedValue("El móvil no responde");
  vi.mocked(api.runSlideCheck).mockRejectedValue("Sin conexión");
  render(<SlideViewer guide={g} level="novato" pkg="com.whatsapp" onFinish={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Abrir en el móvil" }));
  expect(api.openSlide).toHaveBeenCalledWith("reglas-notificaciones", 0, "com.whatsapp");
  expect(await screen.findByRole("alert")).toHaveTextContent("No se ha podido abrir en el móvil: El móvil no responde");
  fireEvent.click(screen.getByRole("button", { name: "Comprobar" }));
  expect(await screen.findByText(/No se ha podido comprobar: Sin conexión/)).toBeInTheDocument();
});

describe("cuenta atrás", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  const waitGuide: GuideDto = {
    id: "w",
    title: "Espera",
    slides: [slide("Espera", { wait_minutes: 2 }), slide("Fin")],
  };

  test("countdown_runs_and_skip_only_avanzado", () => {
    const { unmount } = render(<SlideViewer guide={waitGuide} level="intermedio" onFinish={vi.fn()} />);
    expect(screen.getByRole("timer")).toHaveTextContent("02:00");
    expect(screen.getByRole("button", { name: "Siguiente" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Saltar espera" })).not.toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(61_000));
    expect(screen.getByRole("timer")).toHaveTextContent("00:59");
    act(() => void vi.advanceTimersByTime(59_000));
    expect(screen.getByText("Ya puedes seguir")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Siguiente" })).toBeEnabled();
    unmount();

    render(<SlideViewer guide={waitGuide} level="avanzado" onFinish={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Siguiente" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Saltar espera" }));
    expect(screen.getByRole("button", { name: "Siguiente" })).toBeEnabled();
    expect(screen.queryByRole("timer")).not.toBeInTheDocument();
  });

  test("los puntos no saltan por encima de una espera sin terminar", () => {
    const g: GuideDto = {
      id: "w3",
      title: "Espera en medio",
      slides: [slide("Antes"), slide("Espera", { wait_minutes: 1 }), slide("Fin")],
    };
    render(<SlideViewer guide={g} level="intermedio" onFinish={vi.fn()} />);
    const dot = (n: number) => screen.getByRole("button", { name: `Ir a la diapositiva ${n}` });
    // Desde antes de la espera se puede llegar a ella, pero no pasarla.
    expect(dot(2)).toBeEnabled();
    expect(dot(3)).toBeDisabled();
    fireEvent.click(dot(3));
    expect(screen.getByRole("heading", { name: "Antes" })).toBeInTheDocument();
    fireEvent.click(dot(2));
    expect(dot(3)).toBeDisabled();
    expect(dot(1)).toBeEnabled();
    act(() => void vi.advanceTimersByTime(60_000));
    expect(dot(3)).toBeEnabled();
    fireEvent.click(dot(3));
    expect(screen.getByRole("heading", { name: "Fin" })).toBeInTheDocument();
  });

  test("la cuenta atrás se para al desmontar y no vuelve a empezar al repasar la diapositiva", () => {
    const clear = vi.spyOn(globalThis, "clearInterval");
    const { unmount } = render(<SlideViewer guide={waitGuide} level="novato" onFinish={vi.fn()} />);
    act(() => void vi.advanceTimersByTime(120_000));
    fireEvent.click(screen.getByRole("button", { name: "Siguiente" }));
    fireEvent.click(screen.getByRole("button", { name: "Anterior" }));
    expect(screen.getByRole("button", { name: "Siguiente" })).toBeEnabled();
    unmount();
    expect(clear).toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });
});

const bilingual: GuideDto = {
  ...guide,
  title: "Guía de prueba",
  slides: [slide("Uno")],
  en: {
    title: "Test guide",
    slides: [{ title: "One", body: ["English text"], svg: `<svg xmlns="http://www.w3.org/2000/svg"><text>One</text></svg>` }],
  },
};

test("con inglés y la interfaz en inglés se enseña el inglés", () => {
  setLanguage("en");
  render(<SlideViewer guide={bilingual} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByRole("heading", { name: "One" })).toBeInTheDocument();
  expect(screen.getByText("English text")).toBeInTheDocument();
  expect(screen.getByRole("img", { name: "One" })).toBeInTheDocument();
  expect(screen.queryByRole("heading", { name: "Uno" })).not.toBeInTheDocument();
});

test("sin inglés se enseña el español aunque la interfaz esté en inglés", () => {
  setLanguage("en");
  render(<SlideViewer guide={guide} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByRole("heading", { name: "Uno" })).toBeInTheDocument();
  expect(screen.getByText("Texto de Uno")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Next" })).toBeInTheDocument();
});

test("al cambiar el idioma de la interfaz cambia el de la guía", () => {
  const { rerender } = render(<SlideViewer guide={bilingual} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByRole("heading", { name: "Uno" })).toBeInTheDocument();
  expect(screen.getByText("Texto de Uno")).toBeInTheDocument();
  setLanguage("en");
  rerender(<SlideViewer guide={bilingual} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByRole("heading", { name: "One" })).toBeInTheDocument();
  expect(screen.getByText("English text")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Done" })).toBeInTheDocument();
  setLanguage("es");
  rerender(<SlideViewer guide={bilingual} level="novato" onFinish={vi.fn()} />);
  expect(screen.getByRole("heading", { name: "Uno" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Hecho" })).toBeInTheDocument();
});
