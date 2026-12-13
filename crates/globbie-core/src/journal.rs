//! Historial de cambios en disco (`journal.jsonl`): cada cambio se anota ANTES de hacerlo
//! (estado `Pending`) y otra vez al verificarlo, para poder restaurar aunque la app se cierre.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::adb::PackageState;
use crate::safety::Action;
use crate::session::SessionStore;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum ChangeStatus {
    Pending,
    Done { after: PackageState, fallback: bool },
    Protected { detail: String },
    Failed { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeEntry {
    pub id: u64,
    pub batch: u64,
    pub ts: String,
    pub session: String,
    pub package: String,
    pub name: Option<String>,
    pub action: Action,
    pub original: PackageState,
    pub status: ChangeStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RestoreEntry {
    pub of: u64,
    pub ts: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    Change(ChangeEntry),
    Restore(RestoreEntry),
}

pub struct Journal {
    path: PathBuf,
    /// Líneas leídas y escritas, en orden de archivo.
    lines: Vec<Line>,
    /// El archivo no termina en salto de línea (línea final cortada): hay que cerrarla al escribir.
    needs_newline: bool,
    /// Líneas que no se pudieron leer como entrada (dañadas o cortadas).
    skipped: usize,
    /// Mayores `id` y `batch` vistos, incluso en líneas dañadas, para no reutilizarlos.
    floor_id: u64,
    floor_batch: u64,
}

impl Journal {
    pub fn open(store: &SessionStore, serial: &str) -> io::Result<Journal> {
        let path = store.journal_path(serial);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut lines = Vec::new();
        let (mut skipped, mut floor_id, mut floor_batch) = (0usize, 0u64, 0u64);
        let needs_newline = match fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                for l in text.lines().filter(|l| !l.trim().is_empty()) {
                    match serde_json::from_str::<Line>(l) {
                        Ok(line) => lines.push(line),
                        Err(_) => {
                            skipped += 1;
                            // Mejor esfuerzo: conservar los números para que sigan creciendo.
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
                                for key in ["id", "of"] {
                                    floor_id = floor_id.max(v[key].as_u64().unwrap_or(0));
                                }
                                floor_batch = floor_batch.max(v["batch"].as_u64().unwrap_or(0));
                            }
                        }
                    }
                }
                !bytes.is_empty() && !bytes.ends_with(b"\n")
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => return Err(e),
        };
        Ok(Journal {
            path,
            lines,
            needs_newline,
            skipped,
            floor_id,
            floor_batch,
        })
    }

    /// Cuántas líneas del historial no se pudieron leer (la interfaz avisa si no es 0).
    pub fn skipped_lines(&self) -> usize {
        self.skipped
    }

    fn change_entries(&self) -> impl Iterator<Item = &ChangeEntry> {
        self.lines.iter().filter_map(|l| match l {
            Line::Change(c) => Some(c),
            Line::Restore(_) => None,
        })
    }

    pub fn next_batch(&self) -> u64 {
        self.change_entries()
            .map(|c| c.batch)
            .max()
            .unwrap_or(0)
            .max(self.floor_batch)
            + 1
    }

    pub fn next_id(&self) -> u64 {
        self.change_entries()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            .max(self.floor_id)
            + 1
    }

    fn append(&mut self, line: Line) -> io::Result<()> {
        self.append_with(line, |f, bytes| f.write_all(bytes))
    }

    fn append_with(
        &mut self,
        line: Line,
        write: impl FnOnce(&mut std::fs::File, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut text = serde_json::to_string(&line).map_err(io::Error::other)?;
        text.push('\n');
        if self.needs_newline {
            text.insert(0, '\n');
        }
        // Si la escritura falla a medias queda un fragmento sin salto de línea:
        // se da por hecho hasta que una escritura completa lo confirme.
        self.needs_newline = true;
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        write(&mut f, text.as_bytes())?;
        f.sync_data()?;
        self.needs_newline = false;
        self.lines.push(line);
        Ok(())
    }

    pub fn record_change(&mut self, e: &ChangeEntry) -> io::Result<()> {
        self.append(Line::Change(e.clone()))
    }

    pub fn record_restore(&mut self, e: &RestoreEntry) -> io::Result<()> {
        self.append(Line::Restore(e.clone()))
    }

    /// La última línea de cada `id` gana; ordenados por `id`.
    pub fn changes(&self) -> Vec<ChangeEntry> {
        let mut by_id: BTreeMap<u64, ChangeEntry> = BTreeMap::new();
        for c in self.change_entries() {
            by_id.insert(c.id, c.clone());
        }
        by_id.into_values().collect()
    }

    /// Hay un `RestoreEntry { ok: true }` escrito después del último cambio de ese `id`.
    pub fn restored(&self, id: u64) -> bool {
        let last_change = self
            .lines
            .iter()
            .rposition(|l| matches!(l, Line::Change(c) if c.id == id));
        let Some(pos) = last_change else {
            return false;
        };
        self.lines[pos + 1..]
            .iter()
            .any(|l| matches!(l, Line::Restore(r) if r.of == id && r.ok))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, batch: u64, status: ChangeStatus) -> ChangeEntry {
        ChangeEntry {
            id,
            batch,
            ts: "2026-12-13T10:00:00Z".into(),
            session: "20261213-100000".into(),
            package: format!("com.example.p{id}"),
            name: Some("Ejemplo".into()),
            action: Action::Uninstall,
            original: PackageState {
                installed: true,
                disabled: false,
            },
            status,
        }
    }

    fn done() -> ChangeStatus {
        ChangeStatus::Done {
            after: PackageState {
                installed: false,
                disabled: false,
            },
            fallback: false,
        }
    }

    fn restore(of: u64, ok: bool) -> RestoreEntry {
        RestoreEntry {
            of,
            ts: "2026-12-13T11:00:00Z".into(),
            ok,
            detail: String::new(),
        }
    }

    fn store() -> (tempfile::TempDir, SessionStore) {
        let tmp = tempfile::tempdir().unwrap();
        let s = SessionStore::new(tmp.path().join("Datos ñ"));
        (tmp, s)
    }

    #[test]
    fn last_status_wins() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "SER1").unwrap();
        j.record_change(&entry(1, 1, ChangeStatus::Pending))
            .unwrap();
        j.record_change(&entry(1, 1, done())).unwrap();
        let c = j.changes();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].status, done());
    }

    #[test]
    fn survives_reopen() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            assert_eq!((j.next_id(), j.next_batch()), (1, 1));
            j.record_change(&entry(1, 1, done())).unwrap();
            j.record_change(&entry(2, 1, done())).unwrap();
        }
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.changes().len(), 2);
        assert_eq!(j.next_id(), 3);
        assert_eq!(j.next_batch(), 2);
    }

    #[test]
    fn pending_stays_pending_after_crash() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            j.record_change(&entry(1, 1, ChangeStatus::Pending))
                .unwrap();
        }
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.changes()[0].status, ChangeStatus::Pending);
    }

    #[test]
    fn truncated_last_line_is_ignored() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            j.record_change(&entry(1, 1, done())).unwrap();
        }
        let path = s.journal_path("SER1");
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(br#"{"type":"change","id":2,"batch":1,"ts":"20"#)
            .unwrap();
        drop(f);
        let mut j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.changes().len(), 1);
        assert_eq!(j.next_id(), 2);
        // Seguir escribiendo no corrompe la línea nueva.
        j.record_change(&entry(2, 1, done())).unwrap();
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.changes().len(), 2);
    }

    #[test]
    fn restore_marks_change_restored() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "SER1").unwrap();
        j.record_change(&entry(1, 1, done())).unwrap();
        assert!(!j.restored(1));
        j.record_restore(&restore(1, false)).unwrap();
        assert!(!j.restored(1));
        j.record_restore(&restore(1, true)).unwrap();
        assert!(j.restored(1));
        assert!(!j.restored(99));
        // Un cambio posterior del mismo id invalida la restauración.
        j.record_change(&entry(1, 2, done())).unwrap();
        assert!(!j.restored(1));
        let j = Journal::open(&s, "SER1").unwrap();
        assert!(!j.restored(1));
    }

    #[test]
    fn serial_with_odd_chars_uses_sanitized_folder() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "192.168.1.5:5555").unwrap();
        j.record_change(&entry(1, 1, ChangeStatus::Pending))
            .unwrap();
        let p = s.journal_path("192.168.1.5:5555");
        assert!(p.ends_with("sessions/192.168.1.5_5555/journal.jsonl"));
        assert!(p.exists());
    }

    #[test]
    fn line_format_uses_tags() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "SER1").unwrap();
        j.record_change(&entry(1, 1, done())).unwrap();
        j.record_restore(&restore(1, true)).unwrap();
        let text = fs::read_to_string(s.journal_path("SER1")).unwrap();
        let v: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(v[0]["type"], "change");
        assert_eq!(v[0]["status"]["kind"], "done");
        assert_eq!(v[1]["type"], "restore");
    }

    #[test]
    fn failed_partial_write_does_not_glue_next_record() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "SER1").unwrap();
        j.record_change(&entry(1, 1, done())).unwrap();
        let r = j.append_with(Line::Change(entry(2, 1, ChangeStatus::Pending)), |f, b| {
            f.write_all(&b[..b.len() / 2])?;
            Err(io::Error::other("disco lleno"))
        });
        assert!(r.is_err());
        j.record_change(&entry(3, 1, ChangeStatus::Pending))
            .unwrap();
        let j = Journal::open(&s, "SER1").unwrap();
        let ids: Vec<u64> = j.changes().iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1, 3]);
        assert_eq!(j.skipped_lines(), 1);
        assert_eq!(j.next_id(), 4);
    }

    #[test]
    fn corrupt_line_with_id_keeps_ids_monotonic() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            j.record_change(&entry(1, 1, done())).unwrap();
        }
        let mut f = OpenOptions::new()
            .append(true)
            .open(s.journal_path("SER1"))
            .unwrap();
        f.write_all(b"{\"type\":\"change\",\"id\":7,\"batch\":4,\"status\":\"roto\"}\n")
            .unwrap();
        drop(f);
        let mut j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.skipped_lines(), 1);
        assert_eq!(j.changes().len(), 1);
        assert_eq!((j.next_id(), j.next_batch()), (8, 5));
        j.record_change(&entry(8, 5, done())).unwrap();
        assert_eq!(Journal::open(&s, "SER1").unwrap().skipped_lines(), 1);
    }

    #[test]
    fn garbage_line_is_counted_without_panic() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            j.record_change(&entry(1, 1, done())).unwrap();
        }
        let mut f = OpenOptions::new()
            .append(true)
            .open(s.journal_path("SER1"))
            .unwrap();
        f.write_all(b"esto no es json \xff\n").unwrap();
        drop(f);
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.skipped_lines(), 1);
        assert_eq!((j.next_id(), j.next_batch()), (2, 2));
    }
}
