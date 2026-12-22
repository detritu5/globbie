//! Acceso a la red detrás de un trait, para sustituirlo por un falso en las pruebas.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    #[error("error de red: {0}")]
    Network(String),
    #[error("el servidor respondió con el código {0}")]
    Status(u16),
    #[error("error de disco: {0}")]
    Io(String),
}

/// Tope de una petición de texto cuando quien llama no pide otro.
pub const TEXT_TIMEOUT: Duration = Duration::from_secs(60);

pub trait Http: Send + Sync {
    /// Texto de `url`, esperando como mucho `limit` (conexión incluida).
    fn get_text_within(&self, url: &str, limit: Duration) -> Result<String, HttpError>;

    fn get_text(&self, url: &str) -> Result<String, HttpError> {
        self.get_text_within(url, TEXT_TIMEOUT)
    }

    /// Descarga `url` en `dest`; `progress(descargado, total)` tras cada trozo.
    /// Devuelve los bytes escritos.
    fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError>;
}

pub struct ReqwestHttp {
    client: reqwest::blocking::Client,
}

impl ReqwestHttp {
    pub fn new() -> Self {
        let client = reqwest::blocking::Client::builder()
            .user_agent(format!("Globbie/{}", crate::VERSION))
            .connect_timeout(Duration::from_secs(20))
            // reqwest 0.12 blocking no tiene `read_timeout`: tope total para que una descarga
            // atascada no cuelgue la app para siempre (platform-tools pesa unos 7 MB).
            .timeout(Duration::from_secs(600))
            .build()
            .expect("cliente HTTP");
        Self { client }
    }
}

impl Default for ReqwestHttp {
    fn default() -> Self {
        Self::new()
    }
}

fn net(e: reqwest::Error) -> HttpError {
    HttpError::Network(e.to_string())
}

impl Http for ReqwestHttp {
    fn get_text_within(&self, url: &str, limit: Duration) -> Result<String, HttpError> {
        let resp = self.client.get(url).timeout(limit).send().map_err(net)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(HttpError::Status(status.as_u16()));
        }
        resp.text().map_err(net)
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError> {
        let mut resp = self.client.get(url).send().map_err(net)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(HttpError::Status(status.as_u16()));
        }
        let total = resp.content_length();
        let mut file = std::fs::File::create(dest).map_err(|e| HttpError::Io(e.to_string()))?;
        let mut buf = [0u8; 64 * 1024];
        let mut done: u64 = 0;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| HttpError::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])
                .map_err(|e| HttpError::Io(e.to_string()))?;
            done += n as u64;
            progress(done, total);
        }
        file.flush().map_err(|e| HttpError::Io(e.to_string()))?;
        Ok(done)
    }
}

enum Canned {
    Body(Vec<u8>),
    Fail(HttpError),
}

/// Falso para pruebas: respuestas por URL.
#[derive(Default)]
pub struct FakeHttp {
    responses: Mutex<HashMap<String, Canned>>,
    requests: Mutex<Vec<String>>,
    limits: Mutex<Vec<Duration>>,
}

impl FakeHttp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(self, url: &str, body: &str) -> Self {
        self.bytes(url, body.as_bytes().to_vec())
    }

    pub fn bytes(self, url: &str, body: Vec<u8>) -> Self {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Canned::Body(body));
        self
    }

    pub fn fail(self, url: &str, err: HttpError) -> Self {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Canned::Fail(err));
        self
    }

    /// URLs pedidas, en orden.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    /// Tope de espera de cada petición de texto, en orden.
    pub fn limits(&self) -> Vec<Duration> {
        self.limits.lock().unwrap().clone()
    }

    fn lookup(&self, url: &str) -> Result<Vec<u8>, HttpError> {
        self.requests.lock().unwrap().push(url.to_string());
        match self.responses.lock().unwrap().get(url) {
            Some(Canned::Body(b)) => Ok(b.clone()),
            Some(Canned::Fail(e)) => Err(e.clone()),
            None => Err(HttpError::Status(404)),
        }
    }
}

impl Http for FakeHttp {
    fn get_text_within(&self, url: &str, limit: Duration) -> Result<String, HttpError> {
        self.limits.lock().unwrap().push(limit);
        let body = self.lookup(url)?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError> {
        let body = self.lookup(url)?;
        std::fs::write(dest, &body).map_err(|e| HttpError::Io(e.to_string()))?;
        let len = body.len() as u64;
        progress(len, Some(len));
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_serves_text_and_unknown_is_404() {
        let h = FakeHttp::new().text("http://a/x", "hola");
        assert_eq!(h.get_text("http://a/x").unwrap(), "hola");
        assert_eq!(h.get_text("http://a/y"), Err(HttpError::Status(404)));
    }

    #[test]
    fn fake_download_writes_file_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("f.bin");
        let h = FakeHttp::new().bytes("http://a/f", vec![1, 2, 3]);
        let mut seen = vec![];
        let n = h
            .download("http://a/f", &dest, &mut |d, t| seen.push((d, t)))
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!(std::fs::read(&dest).unwrap(), vec![1, 2, 3]);
        assert_eq!(seen, vec![(3, Some(3))]);
    }
}
