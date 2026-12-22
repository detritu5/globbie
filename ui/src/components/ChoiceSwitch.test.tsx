import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import ChoiceSwitch from "./ChoiceSwitch";

const onChange = vi.fn<(next: boolean) => void>();
const sw = () => screen.getByRole("switch", { name: "Quitar Bixby" });

function setup(checked: boolean, disabled = false) {
  render(
    <ChoiceSwitch checked={checked} onChange={onChange} off="Mantener" on="Quitar" label="Quitar Bixby" disabled={disabled} />,
  );
}

beforeEach(() => onChange.mockClear());

test("pulsar el deslizador cambia de lado", () => {
  setup(false);
  expect(sw()).not.toBeChecked();
  fireEvent.click(sw());
  expect(onChange).toHaveBeenCalledTimes(1);
  expect(onChange).toHaveBeenCalledWith(true);
});

test("cada palabra lleva a su lado y no hace nada si ya está ahí", () => {
  setup(false);
  fireEvent.click(screen.getByText("Mantener"));
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Quitar"));
  expect(onChange).toHaveBeenCalledWith(true);
});

test("arrastrar hacia el lado en el que ya está no lo cambia", () => {
  setup(true);
  fireEvent.pointerDown(sw(), { clientX: 10, pointerId: 1 });
  fireEvent.pointerUp(sw(), { clientX: 40, pointerId: 1 });
  fireEvent.click(sw());
  expect(onChange).not.toHaveBeenCalled();
  expect(sw()).toBeChecked();
  fireEvent.pointerDown(sw(), { clientX: 40, pointerId: 1 });
  fireEvent.pointerUp(sw(), { clientX: 5, pointerId: 1 });
  fireEvent.click(sw());
  expect(onChange).toHaveBeenCalledWith(false);
});

test("la palabra elegida queda señalada", () => {
  setup(true);
  expect(screen.getByText("Quitar")).toHaveAttribute("data-on");
  expect(screen.getByText("Mantener")).not.toHaveAttribute("data-on");
});

test("desactivado no responde", () => {
  setup(false, true);
  expect(sw()).toBeDisabled();
  fireEvent.click(screen.getByText("Quitar"));
  expect(onChange).not.toHaveBeenCalled();
});

test("un arrastre sin clic posterior (pantalla táctil) también cambia de lado", () => {
  setup(false);
  fireEvent.pointerDown(sw(), { clientX: 5, pointerId: 1 });
  fireEvent.pointerUp(sw(), { clientX: 40, pointerId: 1 });
  expect(onChange).toHaveBeenCalledTimes(1);
  expect(onChange).toHaveBeenCalledWith(true);
});

test("un arrastre sin clic no se come la pulsación de teclado siguiente", () => {
  setup(false);
  fireEvent.pointerDown(sw(), { clientX: 40, pointerId: 1 });
  fireEvent.pointerUp(sw(), { clientX: 5, pointerId: 1 });
  expect(onChange).not.toHaveBeenCalled();
  fireEvent.keyDown(sw(), { key: " " });
  fireEvent.click(sw());
  expect(onChange).toHaveBeenCalledWith(true);
});

test("el botón derecho no arrastra", () => {
  setup(false);
  fireEvent.pointerDown(sw(), { clientX: 5, pointerId: 1, button: 2 });
  fireEvent.pointerUp(sw(), { clientX: 40, pointerId: 1, button: 2 });
  expect(onChange).not.toHaveBeenCalled();
});
