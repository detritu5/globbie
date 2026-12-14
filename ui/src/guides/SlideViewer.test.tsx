import { render, screen, fireEvent } from "@testing-library/react";
import { vi } from "vitest";
import SlideViewer from "./SlideViewer";
import type { GuideDto, SlideDto } from "./types";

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
