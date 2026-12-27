import { render, screen, fireEvent, act, waitFor } from "@testing-library/react";
import { beforeEach, vi } from "vitest";
import { save } from "@tauri-apps/plugin-dialog";
import PreparePc from "./PreparePc";
import * as api from "../api";
import { useStore, initialState } from "../state/store";

vi.mock("../api");
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn() }));

const cand = (over: Partial<api.CandidateDto> = {}): api.CandidateDto => ({
  path: "C:\\Users\\a\\AppData\\Local\\Globbie\\platform-tools\\adb.exe",
  source: "globbie",
  version: "37.0.3",
  ...over,
});

const status = (over: Partial<api.ToolchainStatusDto> = {}): api.ToolchainStatusDto => ({
  state: "missing",
  current: null,
  latest: "37.0.3",
  candidates: [],
  license_text: "Texto de la licencia",
  license_sha256: "abc123",
  license_accepted: false,
  ...over,
});

let progress: (p: api.InstallProgress) => void;
const unlisten = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  useStore.setState(initialState());
  vi.mocked(api.onInstallProgress).mockImplementation(async (cb) => {
    progress = cb;
    return unlisten;
  });
  vi.mocked(api.acceptSdkLicense).mockResolvedValue(undefined);
  vi.mocked(api.installPlatformTools).mockResolvedValue(cand());
});

test("sin adb pide aceptar la licencia antes de descargar", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(status());
  render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText("No tienes las herramientas de Android")).toBeInTheDocument();
  expect(screen.getByText("Texto de la licencia")).toBeInTheDocument();
  const button = screen.getByRole("button", { name: "Descargar" });
  expect(button).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox", { name: "Acepto" }));
  expect(button).toBeEnabled();
  fireEvent.click(button);
  await waitFor(() => expect(api.installPlatformTools).toHaveBeenCalledTimes(1));
  expect(api.acceptSdkLicense).toHaveBeenCalledWith("abc123");
  expect(vi.mocked(api.acceptSdkLicense).mock.invocationCallOrder[0]).toBeLessThan(
    vi.mocked(api.installPlatformTools).mock.invocationCallOrder[0],
  );
});

test("muestra el progreso de la descarga", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_accepted: true }));
  vi.mocked(api.installPlatformTools).mockReturnValue(new Promise(() => {}));
  render(<PreparePc onDone={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Descargar" }));
  await waitFor(() => expect(api.onInstallProgress).toHaveBeenCalled());
  act(() => progress({ downloaded: 50, total: 100 }));
  expect(await screen.findByText("50 %")).toBeInTheDocument();
});

test("al fallar la descarga dice que la versión anterior sigue", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_accepted: true }));
  vi.mocked(api.installPlatformTools).mockRejectedValue("La suma de comprobación no coincide");
  render(<PreparePc onDone={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Descargar" }));
  expect(
    await screen.findByText("No se ha podido descargar. Tu versión anterior sigue funcionando."),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  expect(screen.queryByText("La suma de comprobación no coincide")).not.toBeInTheDocument();
});

test("al estar al día llama a onDone sin pedir nada", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "up_to_date", current: cand(), candidates: [cand()], license_text: null }),
  );
  const onDone = vi.fn();
  render(<PreparePc onDone={onDone} />);
  await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
  expect(api.installPlatformTools).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Descargar" })).not.toBeInTheDocument();
});

test("intermedio ve las rutas de los adb encontrados; novato no", async () => {
  const studio = cand({ path: "C:\\Android\\Sdk\\platform-tools\\adb.exe", source: "android_studio", version: "33.0.1" });
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "outdated", current: studio, candidates: [studio] }),
  );
  const { unmount } = render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText(/Tienes la 33\.0\.1 y hay una nueva/)).toBeInTheDocument();
  expect(screen.queryByText(studio.path)).not.toBeInTheDocument();
  unmount();

  useStore.setState({ level: "intermedio" });
  render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText(studio.path)).toBeInTheDocument();
  expect(screen.getByText(/Android Studio \(no se toca\)/)).toBeInTheDocument();
});

test("al estar al día muestra la frase del resultado", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "up_to_date", current: cand(), candidates: [cand()], license_text: null }),
  );
  render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText("Ya tienes la última versión (37.0.3)")).toBeInTheDocument();
});

test("en la ruta automática intermedio ve las rutas", async () => {
  useStore.setState({ level: "intermedio" });
  vi.mocked(api.installPlatformTools).mockReturnValue(new Promise(() => {}));
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "up_to_date", current: cand(), candidates: [cand()], license_text: null }),
  );
  render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText(cand().path)).toBeInTheDocument();
});

test("si no se sabe la última, lo dice", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "latest_unknown", latest: null, current: cand({ version: "33.0.1" }), candidates: [cand({ version: "33.0.1" })] }),
  );
  render(<PreparePc onDone={vi.fn()} />);
  expect(
    await screen.findByText("No he podido saber cuál es la última; usaré la que tienes"),
  ).toBeInTheDocument();
});

test("si falla la selección del adb muestra el error y Reintentar sin llamar a onDone", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(
    status({ state: "up_to_date", current: cand(), candidates: [cand()], license_text: null }),
  );
  vi.mocked(api.installPlatformTools).mockRejectedValue("no se pudo elegir el adb");
  const onDone = vi.fn();
  render(<PreparePc onDone={onDone} />);
  expect(await screen.findByText(/no se pudo elegir el adb/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  expect(onDone).not.toHaveBeenCalled();
});

test("sin texto de licencia ofrece el enlace oficial y Reintentar, sin Descargar", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_text: null, license_sha256: null }));
  render(<PreparePc onDone={vi.fn()} />);
  vi.mocked(api.openExternal).mockResolvedValue(undefined);
  const link = await screen.findByRole("link", { name: "Ver los términos oficiales" });
  expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Descargar" })).not.toBeInTheDocument();
  fireEvent.click(link);
  expect(api.openExternal).toHaveBeenCalledWith("https://developer.android.com/studio/terms");
});

test("tras descargar no se muestra el estado anterior y intermedio ve el adb instalado", async () => {
  useStore.setState({ level: "intermedio" });
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_accepted: true }));
  render(<PreparePc onDone={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Descargar" }));
  expect(await screen.findByText("Herramientas de Android listas")).toBeInTheDocument();
  expect(screen.queryByText("No tienes las herramientas de Android")).not.toBeInTheDocument();
  expect(screen.getByText(cand().path)).toBeInTheDocument();
});

test("si falla la comprobación, novato puede exportar los registros", async () => {
  vi.mocked(api.toolchainStatus).mockRejectedValue("adb no responde");
  vi.mocked(api.exportSession).mockResolvedValue(undefined);
  vi.mocked(save).mockResolvedValueOnce("C:\\x\\registros.zip");
  render(<PreparePc onDone={vi.fn()} />);
  expect(await screen.findByText(/No se han podido comprobar las herramientas/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" }));
  await waitFor(() => expect(api.exportSession).toHaveBeenCalledWith("C:\\x\\registros.zip"));
});

test("si falla la descarga, novato puede exportar los registros", async () => {
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_accepted: true }));
  vi.mocked(api.installPlatformTools).mockRejectedValue("La suma de comprobación no coincide");
  render(<PreparePc onDone={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Descargar" }));
  expect(
    await screen.findByText("No se ha podido descargar. Tu versión anterior sigue funcionando."),
  ).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Exportar registros para pedir ayuda" })).toBeInTheDocument();
});

test("descargar platform-tools activa writing y lo libera al terminar", async () => {
  let resolveInstall!: (v: api.CandidateDto) => void;
  vi.mocked(api.toolchainStatus).mockResolvedValue(status({ license_accepted: true }));
  vi.mocked(api.installPlatformTools).mockImplementation(
    () =>
      new Promise<api.CandidateDto>((r) => {
        resolveInstall = r;
      }),
  );
  render(<PreparePc onDone={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: "Descargar" }));
  await waitFor(() => expect(useStore.getState().writing).toBe(true));

  resolveInstall(cand());
  await waitFor(() => expect(useStore.getState().writing).toBe(false));
});
