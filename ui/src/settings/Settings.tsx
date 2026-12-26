import { useId, useState, type ReactNode } from "react";
import type { FontChoice, Language, Level, Preferences, TextSize, Theme } from "../api";
import { setLevel as saveLevel, setPreferences as savePreferences } from "../api";
import { getLanguage, LANGUAGES, systemLanguage, t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

type Section = "profile" | "theme" | "language" | "accessibility";

const SECTIONS: Section[] = ["profile", "theme", "language", "accessibility"];
const LEVELS: Level[] = ["novato", "intermedio", "avanzado"];
const THEMES: Theme[] = ["tinta", "vineta", "globo", "recreativa", "grok"];
const FONTS: FontChoice[] = ["theme", "legible", "system"];
const SIZES: TextSize[] = ["small", "normal", "large", "larger"];

/** Escala del texto de la interfaz: multiplica los 14 px de base. */
export const TEXT_SCALE: Record<TextSize, number> = { small: 0.9, normal: 1, large: 1.15, larger: 1.3 };

/** Muestra de cada tipo de letra («la del tema» usa la de títulos del tema actual). */
const FONT_SAMPLE: Record<FontChoice, string> = {
  theme: "var(--font-head)",
  legible: '"Atkinson Hyperlegible Next", sans-serif',
  system: '"Segoe UI", system-ui, sans-serif',
};

interface Option<T extends string> {
  value: T;
  label: string;
  hint?: string;
  preview?: ReactNode;
  /** Idioma del propio nombre (p. ej. «English» se lee en inglés). */
  lang?: string;
}

/** Grupo de opciones como tarjetas. Cada tarjeta es un botón de radio de verdad. */
function Choices<T extends string>(props: {
  legend: string;
  hideLegend?: boolean;
  options: Option<T>[];
  value: T;
  onChange: (value: T) => void;
  /** rows: una debajo de otra; grid: tarjetas; tiles: tarjetas pequeñas. */
  layout?: "rows" | "grid" | "tiles";
}) {
  const id = useId();
  return (
    <fieldset className="choices">
      <legend className={props.hideLegend ? "sr-only" : undefined}>{props.legend}</legend>
      <div className={`choice-list ${props.layout === "tiles" ? "grid tiles" : (props.layout ?? "rows")}`}>
        {props.options.map((o) => {
          const on = props.value === o.value;
          return (
            <label key={o.value} className="choice" data-on={on || undefined}>
              <input
                type="radio"
                name={id}
                value={o.value}
                checked={on}
                onChange={() => props.onChange(o.value)}
                aria-labelledby={`${id}-${o.value}`}
                aria-describedby={o.hint ? `${id}-${o.value}-hint` : undefined}
              />
              {o.preview}
              <span className="choice-text">
                <span id={`${id}-${o.value}`} className="choice-label" lang={o.lang}>
                  {o.label}
                </span>
                {o.hint && (
                  <span id={`${id}-${o.value}-hint`} className="choice-hint">
                    {o.hint}
                  </span>
                )}
              </span>
            </label>
          );
        })}
      </div>
    </fieldset>
  );
}

/** Miniatura del tema: se pinta con los colores, letras y bordes del propio tema. */
function ThemeSample({ theme }: { theme: Theme }) {
  return (
    <span className="theme-sample" data-theme={theme} aria-hidden="true">
      <span className="theme-sample-side" />
      <span className="theme-sample-main">
        <span className="theme-sample-title">Aa</span>
        <span className="theme-sample-row">
          <span className="theme-sample-button" />
          <span className="theme-sample-dot" />
        </span>
      </span>
    </span>
  );
}

export default function Settings() {
  const [section, setSection] = useState<Section>("profile");
  const level = useStore((s) => s.level);
  const prefs = useStore((s) => s.preferences);

  const chooseLevel = (l: Level) => {
    const st = useStore.getState();
    st.setLevel(l);
    saveLevel(l)
      .then(() => useStore.getState().markLevelSaved())
      .catch((e) => useStore.getState().setError(t("error.level", { detail: detail(e) })));
  };

  // Se aplica al momento y se guarda en el PC; si no se puede guardar, se avisa y sigue elegido.
  const update = (patch: Partial<Preferences>) => {
    const next = { ...useStore.getState().preferences, ...patch };
    useStore.getState().setPreferences(next);
    savePreferences(next).catch((e) =>
      useStore.getState().setError(t("error.preferences", { detail: detail(e) })),
    );
  };

  const languageValue: Language | "system" = prefs.language ?? "system";

  return (
    <div className="settings">
      <nav className="settings-nav" aria-label={t("settings.nav")}>
        {SECTIONS.map((s) => (
          <button
            key={s}
            type="button"
            aria-current={section === s ? "true" : undefined}
            onClick={() => setSection(s)}
          >
            {t(`settings.section.${s}`)}
          </button>
        ))}
        <button type="button" className="settings-back" onClick={() => useStore.getState().setSettingsOpen(false)}>
          {t("settings.back")}
        </button>
      </nav>

      <section className="settings-panel" aria-labelledby="settings-panel-title">
        <h3 id="settings-panel-title">{t(`settings.section.${section}`)}</h3>

        {section === "profile" && (
          <>
            <p className="muted">{t("settings.profile.hint")}</p>
            <Choices
              legend={t("level.title")}
              hideLegend
              value={level}
              onChange={chooseLevel}
              options={LEVELS.map((l) => ({ value: l, label: t(`level.${l}`), hint: t(`level.hint.${l}`) }))}
            />
          </>
        )}

        {section === "theme" && (
          <>
            <p className="muted">{t("settings.theme.hint")}</p>
            <Choices
              legend={t("settings.section.theme")}
              hideLegend
              layout="grid"
              value={prefs.theme}
              onChange={(theme) => update({ theme })}
              options={THEMES.map((th) => ({
                value: th,
                label: t(`theme.${th}`),
                hint: t(`theme.${th}_hint`),
                preview: <ThemeSample theme={th} />,
              }))}
            />
          </>
        )}

        {section === "language" && (
          <>
            <p className="muted">{t("settings.language.hint")}</p>
            <Choices
              legend={t("settings.section.language")}
              hideLegend
              value={languageValue}
              onChange={(v) => update({ language: v === "system" ? null : v })}
              options={[
                {
                  value: "system" as const,
                  label: t("language.system"),
                  hint: t("language.system_hint", { name: t(`language.${systemLanguage()}`) }),
                },
                ...LANGUAGES.map((l) => ({ value: l, label: t(`language.${l}`), lang: l })),
              ]}
            />
            {getLanguage() !== "es" && <p className="muted settings-note">{t("settings.language.note")}</p>}
          </>
        )}

        {section === "accessibility" && (
          <>
            <Choices
              legend={t("settings.font")}
              layout="grid"
              value={prefs.font}
              onChange={(font) => update({ font })}
              options={FONTS.map((f) => ({
                value: f,
                label: t(`font.${f}`),
                hint: t(`font.${f}_hint`),
                preview: (
                  <span className="font-sample" style={{ fontFamily: FONT_SAMPLE[f] }} aria-hidden="true">
                    Aa
                  </span>
                ),
              }))}
            />
            <Choices
              legend={t("settings.size")}
              layout="tiles"
              value={prefs.text_size}
              onChange={(text_size) => update({ text_size })}
              options={SIZES.map((s) => ({
                value: s,
                label: t(`size.${s}`),
                preview: (
                  <span
                    className="size-sample"
                    style={{ fontSize: `${Math.round(20 * TEXT_SCALE[s])}px` }}
                    aria-hidden="true"
                  >
                    Aa
                  </span>
                ),
              }))}
            />
            <figure className="text-sample">
              <figcaption className="muted">{t("settings.sample_label")}</figcaption>
              <p>{t("settings.sample")}</p>
            </figure>
          </>
        )}
      </section>
    </div>
  );
}
