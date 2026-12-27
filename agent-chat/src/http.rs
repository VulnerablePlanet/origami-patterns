//! Lo que comparten los servicios a los que se habla sin SDK.

use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, RETRY_AFTER};
use reqwest::{Client, RequestBuilder, Response};

use crate::key::ApiKey;
use crate::problem::{Failure, Kind};

const CONNECT: Duration = Duration::from_secs(15);
/// Sin que llegue nada. Un modelo local puede tardar minutos en cargarse.
const SILENCE: Duration = Duration::from_secs(180);
const SILENCE_LOCAL: Duration = Duration::from_secs(600);
/// La dirección puede escribirla el usuario: puede contestar cualquier cosa.
pub(crate) const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_STREAM: usize = 64 * 1024 * 1024;

/// Traduce un código HTTP de error, con lo que venía dentro.
pub(crate) type Explain = fn(u16, &str, Option<Duration>) -> Failure;

pub(crate) fn client(local: bool) -> Result<Client, Failure> {
    // Sin seguir redirecciones: la clave solo va a la dirección que puso el usuario.
    let mut client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT)
        .read_timeout(if local { SILENCE_LOCAL } else { SILENCE });
    if local {
        client = client.no_proxy();
    }
    client.build().map_err(|e| Failure::new(Kind::Broken, e.to_string()))
}

pub(crate) fn signed(request: RequestBuilder, key: Option<&ApiKey>) -> RequestBuilder {
    let Some(key) = key else { return request };
    match HeaderValue::from_str(&format!("Bearer {}", key.expose())) {
        Ok(mut value) => {
            value.set_sensitive(true);
            request.header(AUTHORIZATION, value)
        }
        Err(_) => request,
    }
}

pub(crate) async fn send(request: RequestBuilder, explain: Explain) -> Result<Response, Failure> {
    let response = request.send().await.map_err(lost)?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let after = retry_after(response.headers());
    if status.is_redirection() {
        return Err(Failure::new(Kind::Broken, format!("HTTP {status}")));
    }
    let body = body(response).await.unwrap_or_default();
    Err(explain(status.as_u16(), &String::from_utf8_lossy(&body), after))
}

fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let seconds: f64 = headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

fn lost(e: reqwest::Error) -> Failure {
    // Sin la dirección: ya se sabe cuál es.
    let kind = if e.is_timeout() { Kind::Timeout } else { Kind::Network };
    let mut why = e.without_url().to_string();
    if why.len() > 200 {
        why.truncate((0..=200).rev().find(|i| why.is_char_boundary(*i)).unwrap_or(0));
    }
    Failure::new(kind, why)
}

pub(crate) async fn body(mut response: Response) -> Result<Vec<u8>, Failure> {
    let mut all = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(lost)? {
        if all.len() + chunk.len() > MAX_BODY {
            return Err(Failure::new(Kind::Broken, "la respuesta es enorme"));
        }
        all.extend_from_slice(&chunk);
    }
    Ok(all)
}

/// Lo que va llegando, línea a línea, hasta que se acaba o `each` contesta que ya está.
pub(crate) async fn lines(
    mut response: Response,
    mut each: impl FnMut(&str) -> Result<bool, Failure>,
) -> Result<(), Failure> {
    let (mut line, mut total) = (Vec::new(), 0);
    while let Some(chunk) = response.chunk().await.map_err(lost)? {
        total += chunk.len();
        if total > MAX_STREAM {
            return Err(Failure::new(Kind::Broken, "la respuesta es enorme"));
        }
        for &b in chunk.iter() {
            if b != b'\n' {
                line.push(b);
            } else if each(&String::from_utf8_lossy(&std::mem::take(&mut line)))? {
                return Ok(());
            }
        }
    }
    each(&String::from_utf8_lossy(&line)).map(drop)
}
