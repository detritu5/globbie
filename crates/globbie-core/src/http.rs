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
    #[error("la descarga pesa más de lo anunciado ({0} bytes)")]
    TooLarge(u64),
}

/// Tope de una petición de texto cuando quien llama no pide otro.
pub const TEXT_TIMEOUT: Duration = Duration::from_secs(60);

/// Respuesta de un GET que puede ser condicional (`If-None-Match`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalText {
    /// `true` si el servidor respondió 304: el cuerpo no viene y hay que usar el guardado.
    pub not_modified: bool,
    pub body: String,
    pub etag: Option<String>,
}

pub trait Http: Send + Sync {
    /// Texto de `url`, esperando como mucho `limit` (conexión incluida).
    fn get_text_within(&self, url: &str, limit: Duration) -> Result<String, HttpError>;

    fn get_text(&self, url: &str) -> Result<String, HttpError> {
        self.get_text_within(url, TEXT_TIMEOUT)
    }

    /// GET que envía `If-None-Match` si hay ETag. Por defecto ignora el ETag y pide el cuerpo.
    fn get_conditional(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        limit: Duration,
    ) -> Result<ConditionalText, HttpError> {
        let _ = if_none_match;
        Ok(ConditionalText {
            not_modified: false,
            body: self.get_text_within(url, limit)?,
            etag: None,
        })
    }

    /// Descarga `url` en `dest`; `progress(descargado, total)` tras cada trozo.
    /// Devuelve los bytes escritos. Si pasa de `max_bytes` se corta con `TooLarge` y en `dest`
    /// queda como mucho ese tamaño.
    fn download(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: Option<u64>,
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
            // También en las redirecciones.
            .https_only(true)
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

fn etag_of(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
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

    fn get_conditional(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        limit: Duration,
    ) -> Result<ConditionalText, HttpError> {
        let mut req = self.client.get(url).timeout(limit);
        if let Some(etag) = if_none_match.filter(|e| !e.is_empty()) {
            req = req.header(reqwest::header::IF_NONE_MATCH, etag);
        }
        let resp = req.send().map_err(net)?;
        let status = resp.status();
        let etag = etag_of(resp.headers());
        if status.as_u16() == 304 {
            return Ok(ConditionalText {
                not_modified: true,
                body: String::new(),
                etag,
            });
        }
        if !status.is_success() {
            return Err(HttpError::Status(status.as_u16()));
        }
        Ok(ConditionalText {
            not_modified: false,
            body: resp.text().map_err(net)?,
            etag,
        })
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: Option<u64>,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError> {
        let mut resp = self.client.get(url).send().map_err(net)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(HttpError::Status(status.as_u16()));
        }
        let total = resp.content_length();
        let mut file = std::fs::File::create(dest).map_err(|e| HttpError::Io(e.to_string()))?;
        copy_limited(&mut resp, &mut file, max_bytes, total, progress)
    }
}

/// Copia `from` en `to` por trozos sin pasar nunca de `max` bytes.
fn copy_limited(
    from: &mut dyn Read,
    to: &mut dyn Write,
    max: Option<u64>,
    total: Option<u64>,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, HttpError> {
    let io = |e: std::io::Error| HttpError::Io(e.to_string());
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    loop {
        let n = from
            .read(&mut buf)
            .map_err(|e| HttpError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        if let Some(max) = max.filter(|max| done + n as u64 > *max) {
            to.write_all(&buf[..(max - done) as usize]).map_err(io)?;
            to.flush().map_err(io)?;
            return Err(HttpError::TooLarge(max));
        }
        to.write_all(&buf[..n]).map_err(io)?;
        done += n as u64;
        progress(done, total);
    }
    to.flush().map_err(io)?;
    Ok(done)
}

enum Canned {
    Body(Vec<u8>),
    Fail(HttpError),
}

/// Falso para pruebas: respuestas por URL.
#[derive(Default)]
pub struct FakeHttp {
    responses: Mutex<HashMap<String, Canned>>,
    etags: Mutex<HashMap<String, String>>,
    requests: Mutex<Vec<String>>,
    conditionals: Mutex<Vec<Option<String>>>,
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

    /// Como [`Self::text`], y además publica un ETag para las peticiones condicionales.
    pub fn text_etag(self, url: &str, body: &str, etag: &str) -> Self {
        self.etags
            .lock()
            .unwrap()
            .insert(url.to_string(), etag.to_string());
        self.text(url, body)
    }

    /// Cambia el cuerpo (y el ETag) de una URL ya preparada, para simular una versión nueva.
    pub fn replace_text(&self, url: &str, body: &str, etag: Option<&str>) {
        self.responses
            .lock()
            .unwrap()
            .insert(url.to_string(), Canned::Body(body.as_bytes().to_vec()));
        let mut etags = self.etags.lock().unwrap();
        match etag {
            Some(e) => {
                etags.insert(url.to_string(), e.to_string());
            }
            None => {
                etags.remove(url);
            }
        }
    }

    /// URLs pedidas, en orden.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    /// Tope de espera de cada petición de texto, en orden.
    pub fn limits(&self) -> Vec<Duration> {
        self.limits.lock().unwrap().clone()
    }

    /// `If-None-Match` de cada GET condicional, en orden.
    pub fn conditionals(&self) -> Vec<Option<String>> {
        self.conditionals.lock().unwrap().clone()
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

    fn get_conditional(
        &self,
        url: &str,
        if_none_match: Option<&str>,
        limit: Duration,
    ) -> Result<ConditionalText, HttpError> {
        self.limits.lock().unwrap().push(limit);
        self.conditionals
            .lock()
            .unwrap()
            .push(if_none_match.map(str::to_string));
        // El límite y el 404 mandan: un 304 solo vale si la URL sigue respondiendo.
        let canned_fail = matches!(
            self.responses.lock().unwrap().get(url),
            Some(Canned::Fail(_))
        );
        if !canned_fail {
            if let (Some(want), Some(have)) = (
                if_none_match.filter(|e| !e.is_empty()),
                self.etags.lock().unwrap().get(url).cloned(),
            ) {
                if want == have {
                    self.requests.lock().unwrap().push(url.to_string());
                    return Ok(ConditionalText {
                        not_modified: true,
                        body: String::new(),
                        etag: Some(have),
                    });
                }
            }
        }
        let body = self.lookup(url)?;
        Ok(ConditionalText {
            not_modified: false,
            body: String::from_utf8_lossy(&body).into_owned(),
            etag: self.etags.lock().unwrap().get(url).cloned(),
        })
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        max_bytes: Option<u64>,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<u64, HttpError> {
        let body = self.lookup(url)?;
        let mut file = std::fs::File::create(dest).map_err(|e| HttpError::Io(e.to_string()))?;
        let total = Some(body.len() as u64);
        copy_limited(&mut body.as_slice(), &mut file, max_bytes, total, progress)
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
    fn fake_conditional_returns_304_when_etag_matches() {
        let h = FakeHttp::new().text_etag("http://a/x", "hola", "\"v1\"");
        let first = h.get_conditional("http://a/x", None, TEXT_TIMEOUT).unwrap();
        assert!(!first.not_modified);
        assert_eq!(first.body, "hola");
        assert_eq!(first.etag.as_deref(), Some("\"v1\""));
        let second = h
            .get_conditional("http://a/x", Some("\"v1\""), TEXT_TIMEOUT)
            .unwrap();
        assert!(second.not_modified);
        assert!(second.body.is_empty());
        assert_eq!(h.conditionals(), vec![None, Some("\"v1\"".into())]);
    }

    #[test]
    fn fake_download_writes_file_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("f.bin");
        let h = FakeHttp::new().bytes("http://a/f", vec![1, 2, 3]);
        let mut seen = vec![];
        let n = h
            .download("http://a/f", &dest, None, &mut |d, t| seen.push((d, t)))
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!(std::fs::read(&dest).unwrap(), vec![1, 2, 3]);
        assert_eq!(seen, vec![(3, Some(3))]);
    }

    #[test]
    fn download_stops_at_the_announced_size() {
        // Un cuerpo que no se acaba nunca.
        let mut out = Vec::new();
        let max = 100 * 1024;
        let err = copy_limited(
            &mut std::io::repeat(7),
            &mut out,
            Some(max),
            None,
            &mut |_, _| {},
        );
        assert_eq!(err, Err(HttpError::TooLarge(max)));
        assert_eq!(out.len() as u64, max);

        let mut out = Vec::new();
        let exact = copy_limited(
            &mut &[1u8, 2, 3][..],
            &mut out,
            Some(3),
            None,
            &mut |_, _| {},
        );
        assert_eq!(exact, Ok(3));
        assert_eq!(out, [1, 2, 3]);
    }

    #[test]
    fn plain_http_is_never_contacted() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let url = format!("http://{}/x", server.local_addr().unwrap());
        let got = ReqwestHttp::new().get_text_within(&url, Duration::from_secs(2));
        assert!(matches!(got, Err(HttpError::Network(_))), "{got:?}");
        assert!(server.accept().is_err(), "no debe llegar a conectar");
    }
}
