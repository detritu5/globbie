import type { Level } from "../api";
import { setLevel as saveLevel } from "../api";
import { t } from "../i18n/t";
import { detail } from "../state/errors";
import { useStore } from "../state/store";

const LEVELS: Level[] = ["novato", "intermedio", "avanzado"];

export default function LevelPicker() {
  const level = useStore((s) => s.level);
  const setLevel = useStore((s) => s.setLevel);
  const setError = useStore((s) => s.setError);

  const choose = (l: Level) => {
    setLevel(l);
    saveLevel(l)
      .then(() => useStore.getState().markLevelSaved())
      .catch((e) => setError(t("error.level", { detail: detail(e) })));
  };

  return (
    <div className="level-picker" role="radiogroup" aria-label={t("level.title")}>
      {LEVELS.map((l) => (
        <button
          key={l}
          type="button"
          role="radio"
          aria-checked={level === l}
          className={level === l ? "on" : ""}
          onClick={() => choose(l)}
        >
          {t(`level.${l}`)}
        </button>
      ))}
    </div>
  );
}
