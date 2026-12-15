//! Historial de cambios en disco (`journal.jsonl`): cada cambio se anota ANTES de hacerlo
//! (estado `Pending`) y otra vez al verificarlo, para poder restaurar aunque la app se cierre.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::adb::PackageState;
use crate::safety::Action;
use crate::session::{SessionStore, StepId};
use crate::tweaks::{Tweak, TweakState};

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

/// Alerta roja sin resolver: la limpieza o la restauración se paró con el post-check en rojo.
/// Hasta que todo lo de los lotes `<= batch` esté restaurado, el informe no da el `PASS`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertEntry {
    pub batch: u64,
    pub ts: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum TweakStatus {
    Pending,
    Done,
    Failed { detail: String },
}

/// Un ajuste (no de paquetes): anotado antes de hacerlo, con el valor original al que volver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TweakEntry {
    pub id: u64,
    pub batch: u64,
    pub ts: String,
    pub session: String,
    pub step: StepId,
    pub tweak: Tweak,
    pub original: TweakState,
    pub status: TweakStatus,
}

/// Una app que instaló Globbie (para «Restaurar todo» con la opción de desinstalarlas).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstallEntry {
    pub id: u64,
    pub ts: String,
    pub session: String,
    pub package: String,
    pub source: String,
    pub version: Option<String>,
    /// Lote de la tanda que la instaló, solo si «Restaurar» la quitaría (no estaba en la copia
    /// original y no es intocable): una alerta roja de ese lote no se resuelve mientras siga.
    /// Las líneas antiguas no lo tienen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    Change(ChangeEntry),
    Restore(RestoreEntry),
    Alert(AlertEntry),
    Tweak(TweakEntry),
    Install(InstallEntry),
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
            _ => None,
        })
    }

    /// Alertas rojas anotadas, en orden de archivo.
    pub fn alerts(&self) -> Vec<AlertEntry> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Alert(a) => Some(a.clone()),
                _ => None,
            })
            .collect()
    }

    /// El lote más alto con alerta roja, si hubo alguna.
    pub fn alert_batch(&self) -> Option<u64> {
        self.alerts().iter().map(|a| a.batch).max()
    }

    fn tweak_entries(&self) -> impl Iterator<Item = &TweakEntry> {
        self.lines.iter().filter_map(|l| match l {
            Line::Tweak(t) => Some(t),
            _ => None,
        })
    }

    fn install_entries(&self) -> impl Iterator<Item = &InstallEntry> {
        self.lines.iter().filter_map(|l| match l {
            Line::Install(i) => Some(i),
            _ => None,
        })
    }

    pub fn next_batch(&self) -> u64 {
        self.change_entries()
            .map(|c| c.batch)
            .chain(self.tweak_entries().map(|t| t.batch))
            .chain(self.alerts().iter().map(|a| a.batch))
            .chain(self.install_entries().filter_map(|i| i.batch))
            .max()
            .unwrap_or(0)
            .max(self.floor_batch)
            + 1
    }

    pub fn next_id(&self) -> u64 {
        self.change_entries()
            .map(|c| c.id)
            .chain(self.tweak_entries().map(|t| t.id))
            .chain(self.install_entries().map(|i| i.id))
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

    pub fn record_alert(&mut self, e: &AlertEntry) -> io::Result<()> {
        self.append(Line::Alert(e.clone()))
    }

    pub fn record_tweak(&mut self, e: &TweakEntry) -> io::Result<()> {
        self.append(Line::Tweak(e.clone()))
    }

    pub fn record_install(&mut self, e: &InstallEntry) -> io::Result<()> {
        self.append(Line::Install(e.clone()))
    }

    /// La última línea de cada `id` gana; ordenados por `id`.
    pub fn tweaks(&self) -> Vec<TweakEntry> {
        let mut by_id: BTreeMap<u64, TweakEntry> = BTreeMap::new();
        for t in self.tweak_entries() {
            by_id.insert(t.id, t.clone());
        }
        by_id.into_values().collect()
    }

    /// Apps instaladas por Globbie, ordenadas por `id`.
    pub fn installs(&self) -> Vec<InstallEntry> {
        let mut by_id: BTreeMap<u64, InstallEntry> = BTreeMap::new();
        for i in self.install_entries() {
            by_id.insert(i.id, i.clone());
        }
        by_id.into_values().collect()
    }

    /// La última línea de cada `id` gana; ordenados por `id`.
    pub fn changes(&self) -> Vec<ChangeEntry> {
        let mut by_id: BTreeMap<u64, ChangeEntry> = BTreeMap::new();
        for c in self.change_entries() {
            by_id.insert(c.id, c.clone());
        }
        by_id.into_values().collect()
    }

    /// Restauraciones de `id` (un cambio, un ajuste o una app instalada) escritas después de su
    /// última línea.
    fn restores_of(&self, id: u64) -> impl Iterator<Item = &RestoreEntry> {
        let last_change = self.lines.iter().rposition(|l| match l {
            Line::Change(c) => c.id == id,
            Line::Tweak(t) => t.id == id,
            Line::Install(i) => i.id == id,
            _ => false,
        });
        let after = last_change.map_or(&[][..], |pos| &self.lines[pos + 1..]);
        after.iter().filter_map(move |l| match l {
            Line::Restore(r) if r.of == id => Some(r),
            _ => None,
        })
    }

    /// Hay un `RestoreEntry { ok: true }` escrito después del último cambio de ese `id`.
    pub fn restored(&self, id: u64) -> bool {
        self.restores_of(id).any(|r| r.ok)
    }

    /// Se intentó restaurar `id` y no salió: sigue sin restaurar y su último intento es
    /// `ok: false`.
    pub fn restore_failed(&self, id: u64) -> bool {
        !self.restored(id) && self.restores_of(id).last().is_some_and(|r| !r.ok)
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
    fn alerts_are_kept_and_survive_reopen() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            j.record_change(&entry(1, 1, done())).unwrap();
            assert!(j.alerts().is_empty());
            assert_eq!(j.alert_batch(), None);
            j.record_alert(&AlertEntry {
                batch: 1,
                ts: "2026-12-13T10:05:00Z".into(),
            })
            .unwrap();
            // Una alerta de un lote sin cambios anotados también cuenta para numerar.
            j.record_alert(&AlertEntry {
                batch: 3,
                ts: "2026-12-13T10:06:00Z".into(),
            })
            .unwrap();
        }
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.alerts().len(), 2);
        assert_eq!(j.alert_batch(), Some(3));
        assert_eq!(j.next_batch(), 4);
        assert_eq!(j.changes().len(), 1);
        assert_eq!(j.skipped_lines(), 0);
        let text = fs::read_to_string(s.journal_path("SER1")).unwrap();
        let v: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
        assert_eq!(v["type"], "alert");
        assert_eq!(v["batch"], 1);
    }

    #[test]
    fn journal_written_before_alerts_still_reads() {
        let (_t, s) = store();
        let path = s.journal_path("SER1");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            concat!(
                r#"{"type":"change","id":1,"batch":1,"ts":"2026-12-13T10:00:00Z","session":"s","package":"a.b","name":null,"action":"uninstall","original":{"installed":true,"disabled":false},"status":{"kind":"pending"}}"#,
                "\n",
                r#"{"type":"change","id":1,"batch":1,"ts":"2026-12-13T10:00:00Z","session":"s","package":"a.b","name":null,"action":"uninstall","original":{"installed":true,"disabled":false},"status":{"kind":"done","detail":{"after":{"installed":false,"disabled":false},"fallback":false}}}"#,
                "\n",
                r#"{"type":"restore","of":1,"ts":"2026-12-13T11:00:00Z","ok":false,"detail":"x"}"#,
                "\n",
            ),
        )
        .unwrap();
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.skipped_lines(), 0);
        assert_eq!(j.changes().len(), 1);
        assert!(j.alerts().is_empty());
        assert!(!j.restored(1));
        assert!(j.restore_failed(1));
    }

    #[test]
    fn restore_failed_only_while_not_restored() {
        let (_t, s) = store();
        let mut j = Journal::open(&s, "SER1").unwrap();
        j.record_change(&entry(1, 1, done())).unwrap();
        assert!(!j.restore_failed(1));
        j.record_restore(&restore(1, false)).unwrap();
        assert!(j.restore_failed(1));
        j.record_restore(&restore(1, true)).unwrap();
        assert!(!j.restore_failed(1));
        // Un cambio posterior del mismo id deja atrás los intentos anteriores.
        j.record_change(&entry(2, 1, done())).unwrap();
        j.record_restore(&restore(2, false)).unwrap();
        j.record_change(&entry(2, 2, done())).unwrap();
        assert!(!j.restore_failed(2));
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

    fn tweak_entry(id: u64, batch: u64, status: TweakStatus) -> TweakEntry {
        use crate::profiles::Namespace;
        use crate::snapshot::SettingValue;
        TweakEntry {
            id,
            batch,
            ts: "2026-12-14T10:00:00Z".into(),
            session: "20261214-100000".into(),
            step: StepId::InstallerBypass,
            tweak: Tweak::Setting {
                namespace: Namespace::Global,
                key: "package_verifier_enable".into(),
                value: "0".into(),
            },
            original: TweakState::Setting(SettingValue::Absent),
            status,
        }
    }

    fn install_entry(id: u64) -> InstallEntry {
        InstallEntry {
            id,
            ts: "2026-12-14T10:05:00Z".into(),
            session: "20261214-100000".into(),
            package: "com.rosan.installer.x.revived".into(),
            source: "github:wxxsfxyzm/InstallerX-Revived".into(),
            version: Some("v2.0.1".into()),
            batch: None,
        }
    }

    #[test]
    fn tweak_and_install_lines_roundtrip() {
        let (_t, s) = store();
        {
            let mut j = Journal::open(&s, "SER1").unwrap();
            // Los ids y los lotes se comparten con los cambios de paquetes.
            j.record_change(&entry(1, 1, done())).unwrap();
            assert_eq!((j.next_id(), j.next_batch()), (2, 2));
            j.record_tweak(&tweak_entry(2, 2, TweakStatus::Pending))
                .unwrap();
            j.record_tweak(&tweak_entry(2, 2, TweakStatus::Done))
                .unwrap();
            j.record_install(&install_entry(3)).unwrap();
            assert_eq!(j.tweaks().len(), 1);
            assert_eq!(j.tweaks()[0].status, TweakStatus::Done);
            assert_eq!(j.installs(), vec![install_entry(3)]);
            assert_eq!((j.next_id(), j.next_batch()), (4, 3));
        }
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.skipped_lines(), 0);
        assert_eq!(j.tweaks(), vec![tweak_entry(2, 2, TweakStatus::Done)]);
        assert_eq!(j.installs(), vec![install_entry(3)]);
        assert_eq!((j.next_id(), j.next_batch()), (4, 3));
    }

    #[test]
    fn hito2_journal_still_reads() {
        let (_t, s) = store();
        let path = s.journal_path("SER1");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let change = serde_json::to_string(&Line::Change(entry(1, 1, done()))).unwrap();
        let restore_line = serde_json::to_string(&Line::Restore(restore(1, true))).unwrap();
        let alert = serde_json::to_string(&Line::Alert(AlertEntry {
            batch: 1,
            ts: "2026-12-13T10:30:00Z".into(),
        }))
        .unwrap();
        fs::write(&path, format!("{change}\n{restore_line}\n{alert}\n")).unwrap();
        let j = Journal::open(&s, "SER1").unwrap();
        assert_eq!(j.skipped_lines(), 0);
        assert_eq!(j.changes().len(), 1);
        assert!(j.restored(1));
        assert!(j.tweaks().is_empty() && j.installs().is_empty());
    }
}
