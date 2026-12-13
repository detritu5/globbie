import type { Level } from "../api";
import { setLevel as saveLevel } from "../api";
import { t } from "../i18n/t";
import { useStore } from "../state/store";

const LEVELS: Level[] = ["novato", "intermedio", "avanzado"];

export default function LevelPicker() {
  const level = useStore((s) => s.level);
  const setLevel = useStore((s) => s.setLevel);

  const choose = (l: Level) => {
    setLevel(l);
    void saveLevel(l);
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
