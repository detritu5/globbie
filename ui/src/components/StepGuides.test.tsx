import { render, screen, fireEvent } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import StepGuides from "./StepGuides";
import * as api from "../api";
import type { GuideDto } from "../guides/types";
import { setLanguage } from "../i18n/t";

vi.mock("../api");

const list = [
  { id: "con-ingles", title: "Guía con inglés", title_en: "Guide with English" },
  { id: "solo-espanol", title: "Guía solo en español" },
];

const dto = (id: string, over: Partial<GuideDto> = {}): GuideDto => ({
  id,
  title: id === "con-ingles" ? "Guía con inglés" : "Guía solo en español",
  slides: [
    {
      illustration: "a.svg",
      title: id === "con-ingles" ? "Paso en español" : "Solo español",
      body: ["Texto en español"],
      highlight: null,
      only_novato: false,
      open: null,
      check: null,
      wait_minutes: null,
      svg: "<svg xmlns='http://www.w3.org/2000/svg'/>",
    },
  ],
  ...over,
});

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.getProgress).mockResolvedValue({
    steps: {},
    guides_done: [],
    keyboard_chosen: false,
    manual_installed: [],
    forced_steps: [],
    updated: "",
  });
  vi.mocked(api.getGuide).mockImplementation(async (_p, id) => {
    if (id === "con-ingles") {
      return dto(id, {
        en: {
          title: "Guide with English",
          slides: [{ title: "English step", body: ["English text"], svg: null }],
        },
      });
    }
    return dto(id);
  });
});

function renderGuides() {
  return render(
    <StepGuides
      load={async () => list}
      profileId="vivo-originos7"
      level="novato"
      title="Guías"
      onConfirmed={vi.fn()}
    />,
  );
}

test("la lista y la guía siguen el idioma de la interfaz", async () => {
  const { rerender } = renderGuides();
  expect(await screen.findByText("Guía con inglés")).toBeInTheDocument();
  expect(screen.getByText("Guía solo en español")).toBeInTheDocument();

  setLanguage("en");
  rerender(
    <StepGuides
      load={async () => list}
      profileId="vivo-originos7"
      level="novato"
      title="Guías"
      onConfirmed={vi.fn()}
    />,
  );
  expect(await screen.findByText("Guide with English")).toBeInTheDocument();
  expect(screen.getByText("Guía solo en español")).toBeInTheDocument();

  fireEvent.click(screen.getAllByRole("button", { name: "Open the guide" })[0]);
  expect(await screen.findByRole("heading", { name: "English step" })).toBeInTheDocument();
  expect(screen.getByText("English text")).toBeInTheDocument();
});

test("una guía sin inglés se abre en español aunque la interfaz esté en inglés", async () => {
  setLanguage("en");
  renderGuides();
  expect(await screen.findByText("Guía solo en español")).toBeInTheDocument();
  fireEvent.click(screen.getAllByRole("button", { name: "Open the guide" })[1]);
  expect(await screen.findByRole("heading", { name: "Solo español" })).toBeInTheDocument();
  expect(screen.getByText("Texto en español")).toBeInTheDocument();
});
