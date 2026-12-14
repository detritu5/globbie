//! Registros de sesión en disco: `sessions/<serial>/<YYYYMMDD-HHMMSS>/`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepId {
    PreparePc,
    Connect,
    Backup,
    InstallApps,
    InstallerBypass,
    Debloat,
    Notifications,
    PhoneSettings,
    Report,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRecord {
    /// RFC 3339.
    pub ts: String,
    pub step: StepId,
    pub program: String,
    pub args: Vec<String>,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
}

pub trait CommandSink: Send + Sync {
    fn record(&self, rec: &CommandRecord);
}

pub(crate) fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}

/// Todo carácter fuera de `[A-Za-z0-9._-]` pasa a `_`.
/// Un resultado vacío, `.` o `..` pasa a `_` para no salir nunca de `sessions/`.
pub fn sanitize_serial(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out == "." || out == ".." {
        "_".to_string()
    } else {
        out
    }
}

fn folder_stamp(now: OffsetDateTime) -> String {
    now.to_offset(time::UtcOffset::UTC)
        .format(format_description!(
            "[year][month][day]-[hour][minute][second]"
        ))
        .expect("formato válido")
}

pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn platform_tools_dir(&self) -> PathBuf {
        self.root.join("platform-tools")
    }

    pub fn work_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn open_session(&self, serial: &str, now: OffsetDateTime) -> io::Result<SessionDir> {
        let path = self
            .root
            .join("sessions")
            .join(sanitize_serial(serial))
            .join(folder_stamp(now));
        fs::create_dir_all(&path)?;
        Ok(SessionDir { path })
    }

    pub fn open_pc_session(&self, now: OffsetDateTime) -> io::Result<SessionDir> {
        let path = self
            .root
            .join("sessions")
            .join("_pc")
            .join(folder_stamp(now));
        fs::create_dir_all(&path)?;
        Ok(SessionDir { path })
    }

    pub fn original_snapshot_path(&self, serial: &str) -> PathBuf {
        self.root
            .join("sessions")
            .join(sanitize_serial(serial))
            .join("original_snapshot.json")
    }

    /// Historial de cambios del móvil; sirve entre sesiones.
    pub fn journal_path(&self, serial: &str) -> PathBuf {
        self.root
            .join("sessions")
            .join(sanitize_serial(serial))
            .join("journal.jsonl")
    }

    /// Pasos hechos y guías confirmadas de este móvil; sirve entre sesiones.
    pub fn progress_path(&self, serial: &str) -> PathBuf {
        self.root
            .join("sessions")
            .join(sanitize_serial(serial))
            .join("progress.json")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }
}

pub struct SessionDir {
    pub path: PathBuf,
}

impl SessionDir {
    /// Una línea JSON en `commands.jsonl` (se abre en modo append en cada llamada).
    pub fn append_command(&self, rec: &CommandRecord) -> io::Result<()> {
        let mut line = serde_json::to_string(rec).map_err(io::Error::other)?;
        line.push('\n');
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path.join("commands.jsonl"))?;
        f.write_all(line.as_bytes())
    }

    pub fn write_json<T: Serialize>(&self, name: &str, v: &T) -> io::Result<()> {
        let data = serde_json::to_vec_pretty(v).map_err(io::Error::other)?;
        fs::write(self.path.join(name), data)
    }

    /// Comprime todos los archivos de la carpeta de la sesión.
    pub fn export_zip(&self, dest: &Path) -> io::Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(dest)?);
        let opts = zip::write::SimpleFileOptions::default();
        add_dir(&mut zip, &self.path, &self.path, opts)?;
        zip.finish().map_err(io::Error::other)?;
        Ok(())
    }
}

fn add_dir(
    zip: &mut zip::ZipWriter<File>,
    base: &Path,
    dir: &Path,
    opts: zip::write::SimpleFileOptions,
) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let rel = p
            .strip_prefix(base)
            .expect("bajo base")
            .to_string_lossy()
            .replace('\\', "/");
        if p.is_dir() {
            add_dir(zip, base, &p, opts)?;
        } else {
            zip.start_file(rel, opts).map_err(io::Error::other)?;
            io::copy(&mut File::open(&p)?, zip)?;
        }
    }
    Ok(())
}

impl CommandSink for SessionDir {
    fn record(&self, rec: &CommandRecord) {
        let _ = self.append_command(rec);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn sanitize_serial_for_wireless() {
        assert_eq!(sanitize_serial("192.168.1.5:37000"), "192.168.1.5_37000");
        assert_eq!(sanitize_serial(""), "_");
        assert_eq!(sanitize_serial("."), "_");
        assert_eq!(sanitize_serial(".."), "_");
    }

    #[test]
    fn session_paths_with_spaces_and_accents() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("José Pérez").join("AppData Local");
        let store = SessionStore::new(root.clone());
        let s = store
            .open_session("192.168.1.5:37000", datetime!(2026-12-13 10:20:30 UTC))
            .unwrap();
        assert!(s
            .path
            .ends_with("sessions/192.168.1.5_37000/20261213-102030"));
        s.append_command(&CommandRecord {
            ts: "2026-12-13T10:20:30Z".into(),
            step: StepId::Backup,
            program: "adb".into(),
            args: vec!["devices".into()],
            exit_code: Some(0),
            stdout: "ok".into(),
            stderr: String::new(),
            duration_ms: 5,
            timed_out: false,
        })
        .unwrap();
        s.write_json("info.json", &serde_json::json!({"a": 1}))
            .unwrap();
        let zip_path = tmp.path().join("salida ñ.zip");
        s.export_zip(&zip_path).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        let mut content = String::new();
        std::io::Read::read_to_string(&mut z.by_name("commands.jsonl").unwrap(), &mut content)
            .unwrap();
        assert_eq!(content.lines().count(), 1);
        assert!(z.by_name("info.json").is_ok());
        assert_eq!(
            store.original_snapshot_path("a:b"),
            root.join("sessions/a_b/original_snapshot.json")
        );
        assert_eq!(store.settings_path(), root.join("settings.json"));
        assert_eq!(store.work_dir(), root.join("tmp"));
        assert_eq!(store.platform_tools_dir(), root.join("platform-tools"));
        let pc = store
            .open_pc_session(datetime!(2026-12-13 10:20:30 UTC))
            .unwrap();
        assert!(pc.path.ends_with("sessions/_pc/20261213-102030"));
    }
}
