import { useMemo, useState } from "react";
import type { NotifRow } from "../api";
import { t } from "../i18n/t";
import { appName } from "../state/appNames";

/** Sin mayúsculas ni tildes, para que «camara» encuentre «Cámara». */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

interface Entry {
  pkg: string;
  name: string;
  done: boolean;
  key: string;
}

/** Primero las que tienen nombre conocido; dentro de cada grupo, por orden alfabético. */
function toEntries(rows: NotifRow[]): Entry[] {
  return rows
    .map((r) => {
      const name = appName(r.package, r.name);
      return { pkg: r.package, name, done: r.done, key: fold(`${name} ${r.package}`) };
    })
    .sort(
      (a, b) => Number(a.name === a.pkg) - Number(b.name === b.pkg) || a.name.localeCompare(b.name),
    );
}

/** Dos listas desplegables (apps del usuario y del sistema) con un buscador común. */
export default function AppPicker({
  userApps,
  systemApps,
  selected,
  onToggle,
}: {
  userApps: NotifRow[];
  systemApps: NotifRow[];
  selected: ReadonlySet<string>;
  onToggle: (pkg: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState({ user: false, system: false });
  const user = useMemo(() => toEntries(userApps), [userApps]);
  const system = useMemo(() => toEntries(systemApps), [systemApps]);

  const words = fold(query).split(/\s+/).filter(Boolean);
  const searching = words.length > 0;
  const groups = ([["user", user], ["system", system]] as const).map(([id, all]) => ({
    id,
    total: all.length,
    marked: all.filter((e) => selected.has(e.pkg)).length,
    found: searching ? all.filter((e) => words.every((w) => e.key.includes(w))) : all,
  }));

  return (
    <div className="app-picker">
      <input
        type="search"
        className="filter-input"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t("notif.pick_search")}
        aria-label={t("notif.pick_search")}
      />
      {searching && groups.every((g) => g.found.length === 0) && (
        <p role="status" className="muted">
          {t("notif.pick_none")}
        </p>
      )}
      {groups.map((g) => {
        if (searching ? g.found.length === 0 : g.total === 0) return null;
        // Al buscar se abren solas; al borrar la búsqueda vuelven a como las dejó el usuario.
        const isOpen = searching || open[g.id];
        const label = t(`notif.pick_${g.id}`);
        return (
          <div key={g.id} className="app-picker-group">
            <button
              type="button"
              className="app-picker-head"
              aria-expanded={isOpen}
              disabled={searching}
              onClick={() => setOpen((o) => ({ ...o, [g.id]: !o[g.id] }))}
            >
              <span aria-hidden="true">{isOpen ? "▾" : "▸"}</span> {label} ({g.found.length})
              {g.marked > 0 && <span className="tag">{t("notif.pick_marked", { n: g.marked })}</span>}
            </button>
            {isOpen && (
              <>
                {g.id === "system" && <p className="muted">{t("notif.pick_system_hint")}</p>}
                <ul className="app-picker-list" aria-label={label}>
                  {g.found.map((e) => (
                    <li key={e.pkg}>
                      <label>
                        <input
                          type="checkbox"
                          aria-label={t("notif.pick_aria", { name: e.name })}
                          checked={selected.has(e.pkg)}
                          onChange={() => onToggle(e.pkg)}
                        />
                        <span>
                          {e.name}
                          {e.name !== e.pkg && <small className="muted">{e.pkg}</small>}
                        </span>
                        {e.done && <span className="tag">{t("notif.already")}</span>}
                      </label>
                    </li>
                  ))}
                </ul>
              </>
            )}
          </div>
        );
      })}
    </div>
  );
}
