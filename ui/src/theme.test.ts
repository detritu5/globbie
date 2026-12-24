import css from "./theme.css?raw";

const THEMES = ["tinta", "vineta", "globo", "recreativa", "grok"];

/** Variables del bloque principal de un tema (el primero que lo nombra y define `--bg`). */
function variables(theme: string): Record<string, string> {
  const blocks = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)];
  const block = blocks.find(([, sel, body]) => sel.includes(`[data-theme="${theme}"]`) && body.includes("--bg:"));
  if (!block) throw new Error(`theme.css no define el tema ${theme}`);
  return Object.fromEntries([...block[2].matchAll(/(--[\w-]+):\s*([^;]+);/g)].map(([, k, v]) => [k, v]));
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

test.each(THEMES)("el tema %s define las mismas variables que Tinta", (theme) => {
  expect(Object.keys(variables(theme)).sort()).toEqual(Object.keys(variables("tinta")).sort());
});

const CONTRAST_PAIRS = [
  ["--text", "--bg"],
  ["--text", "--surface"],
  ["--text", "--row-active"],
  ["--muted", "--surface"],
  ["--ok", "--surface"],
  ["--amber", "--surface"],
  ["--danger", "--danger-bg"],
  ["--on-accent", "--accent"],
  ["--on-current", "--current"],
  ["--on-danger", "--danger-fill"],
] as const;

test.each(
  (["recreativa", "grok"] as const).flatMap((theme) =>
    CONTRAST_PAIRS.map(([fg, bg]) => [theme, fg, bg] as const),
  ),
)("%s se lee bien: %s sobre %s", (theme, fg, bg) => {
  const v = variables(theme);
  expect(contrast(v[fg], v[bg])).toBeGreaterThanOrEqual(4.5);
});
