//! «Continuar con ChatGPT» (ADR-0020): el plan del usuario, sin clave de API.
//!
//! OAuth con PKCE en el navegador del sistema y la vuelta por `127.0.0.1`, como pide OpenAI para
//! aplicaciones de código abierto: <https://developers.openai.com/siwc/token-sharing-open-source>.
//!
//! En el almacén de credenciales queda lo justo para renovar el permiso. El permiso en sí dura una
//! hora y solo está en memoria. Nada de esto va al registro, a las preferencias ni a la ventana.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::CONTENT_TYPE;
use reqwest::Url;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use crate::http::{body, client, send};
use crate::key::{ApiKey, KeyStore};
use crate::problem::{of_status, said, Failure, Kind};

/// El nombre con el que se da de alta; el usuario puede cambiarlo al dar permiso.
const APP: &str = "Origami Patterns";
/// Para darse de alta. No es el identificador que se guarda.
const NEWCOMER: &str = "dynamic_agent_client";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// Sin este permiso se sabe quién es, pero no se puede usar su plan.
const PLAN: &str = "chatgpt.tokens.use.direct";
const CALLBACK: &str = "/auth/callback";
/// Lo que se espera a que termine en el navegador.
const PATIENCE: Duration = Duration::from_secs(600);
/// Se renueva un poco antes de que caduque.
const MARGIN: Duration = Duration::from_secs(300);
/// El reloj del equipo puede ir algo mal.
const SKEW: u64 = 300;

/// Las direcciones de OpenAI. Fijas: si salieran de las preferencias, un archivo tocado podría
/// llevarse el permiso a otro sitio. Las pruebas ponen las suyas.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub keys: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        let at = |path: &str| format!("https://auth.openai.com{path}");
        Endpoints {
            issuer: at(""),
            authorize: at("/api/accounts/authorize"),
            token: at("/api/accounts/oauth/token"),
            revoke: at("/api/accounts/oauth/revoke"),
            keys: at("/.well-known/jwks.json"),
            api: "https://api.openai.com/v1".to_string(),
        }
    }
}

/// Lo que se recuerda. Sin `Debug`: lleva el permiso para renovar.
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    /// Este equipo, para OpenAI. No dice nada del usuario.
    host: String,
    client: Option<String>,
    subject: Option<String>,
    email: Option<String>,
    refresh: Option<String>,
    /// No permitió usar su plan: la próxima vez hay que volver a preguntárselo.
    #[serde(default)]
    declined: bool,
}

impl Record {
    fn new() -> Result<Record, String> {
        Ok(Record {
            host: host_id()?,
            client: None,
            subject: None,
            email: None,
            refresh: None,
            declined: false,
        })
    }

    fn read(kept: &ApiKey) -> Option<Record> {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(kept.expose()).ok()?).ok()
    }

    fn write(&self) -> Option<ApiKey> {
        ApiKey::new(&URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).ok()?))
    }
}

struct Access {
    token: ApiKey,
    until: SystemTime,
}

#[derive(Default)]
struct State {
    access: Option<Access>,
    /// Solo si el almacén no pudo guardarlo: entonces manda esto.
    unsaved: Option<Record>,
}

/// Quién ha entrado.
pub(crate) struct Signed {
    pub email: Option<String>,
    /// Es la primera vez en este equipo.
    pub first: bool,
    /// Por qué no se recordará al cerrar.
    pub unsaved: Option<String>,
}

#[derive(Clone)]
pub(crate) struct ChatGpt(Arc<Inner>);

struct Inner {
    store: Arc<dyn KeyStore>,
    account: String,
    at: Endpoints,
    state: Mutex<State>,
}

impl ChatGpt {
    pub fn new(store: Arc<dyn KeyStore>, account: String, at: Endpoints) -> ChatGpt {
        ChatGpt(Arc::new(Inner { store, account, at, state: Mutex::default() }))
    }

    pub fn api(&self) -> &str {
        &self.0.at.api
    }

    /// El correo de la cuenta si hay sesión. No pregunta a nadie.
    pub async fn signed(&self) -> Option<Option<String>> {
        let record = self.load(&*self.0.state.lock().await).await?;
        record.refresh.is_some().then_some(record.email)
    }

    /// De quién es lo que conteste: el razonamiento cifrado de una cuenta no le vale a otra.
    pub async fn owner(&self) -> Option<ApiKey> {
        ApiKey::new(&self.load(&*self.0.state.lock().await).await?.client?)
    }

    /// Un permiso que vale ahora, renovado si hace falta.
    pub async fn token(&self) -> Result<ApiKey, Failure> {
        // Aparte: si el usuario detiene la respuesta a mitad de renovar, el permiso viejo ya no
        // vale y el nuevo se perdería.
        let me = self.clone();
        tokio::spawn(async move { me.renewed().await })
            .await
            .unwrap_or_else(|e| Err(Failure::new(Kind::Broken, e.to_string())))
    }

    /// Este permiso ya no vale, diga lo que diga su fecha.
    pub async fn expire(&self, token: &ApiKey) {
        let mut state = self.0.state.lock().await;
        if state.access.as_ref().is_some_and(|a| a.token == *token) {
            state.access = None;
        }
    }

    async fn renewed(&self) -> Result<ApiKey, Failure> {
        let mut state = self.0.state.lock().await;
        if let Some(access) = &state.access {
            if SystemTime::now() + MARGIN < access.until {
                return Ok(access.token.clone());
            }
        }
        let _turn = one_at_a_time().await;
        // Se lee otra vez: puede haberlo renovado otra ventana de la aplicación.
        let mut record = self.load(&state).await.ok_or(Kind::SignIn)?;
        let (Some(client), Some(refresh)) = (&record.client, &record.refresh) else {
            return Err(Kind::SignIn.into());
        };
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh),
            ("resource", &self.0.at.api),
        ];
        match post(&self.0.at.token, &form).await {
            Ok(answer) => {
                let grant = Grant::read(&answer)?;
                // Si no manda otro, sigue valiendo el que había.
                record.refresh = grant.refresh.or(record.refresh);
                self.save(&mut state, record).await;
                let token = grant.access.token.clone();
                state.access = Some(grant.access);
                Ok(token)
            }
            Err(failure) if failure.kind == Kind::SignIn => {
                record.refresh = None;
                state.access = None;
                self.save(&mut state, record).await;
                Err(failure)
            }
            // Un fallo pasajero no cierra la sesión.
            Err(failure) => Err(failure),
        }
    }

    /// Entra con el navegador. `open` recibe la página que hay que abrir. `other` = con una cuenta
    /// distinta de la última. La sesión que hubiera sigue valiendo hasta que esta termine bien.
    pub async fn sign_in(&self, other: bool, open: impl Fn(String)) -> Result<Signed, String> {
        let before = {
            let mut state = self.0.state.lock().await;
            match self.load(&state).await {
                Some(record) => record,
                None => {
                    let record = Record::new()?;
                    self.save(&mut state, record.clone()).await;
                    record
                }
            }
        };
        let known = before.client.clone().filter(|_| !other);
        let listener = TcpListener::bind("127.0.0.1:0").await;
        let listener = listener.map_err(|e| format!("No se puede esperar al navegador: {e}."))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let back = format!("http://127.0.0.1:{port}{CALLBACK}");
        let (state, nonce, verifier) = (secret()?, secret()?, secret()?);
        let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(digest);

        let mut page = Url::parse(&self.0.at.authorize).map_err(|e| e.to_string())?;
        {
            let mut query = page.query_pairs_mut();
            query
                .append_pair("client_id", known.as_deref().unwrap_or(NEWCOMER))
                .append_pair("ext_agent_host_id", &before.host)
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", &back)
                .append_pair("scope", SCOPES)
                .append_pair("resource", &self.0.at.api)
                .append_pair("state", &state)
                .append_pair("nonce", &nonce)
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge);
            if known.is_none() {
                query.append_pair("agent_name_hint", APP);
            } else {
                if let Some(email) = &before.email {
                    query.append_pair("login_hint", email);
                }
                if before.declined {
                    query.append_pair("prompt", "consent");
                }
            }
        }
        open(page.into());

        let answer = tokio::time::timeout(PATIENCE, callback(listener, state))
            .await
            .map_err(|_| "No has terminado de entrar en el navegador. Inténtalo otra vez.")?;
        let get = |name: &str| answer.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        match get("error") {
            None => {}
            Some("access_denied") => {
                return Err("No has dado permiso para usar tu plan de ChatGPT.".into())
            }
            Some(why) => {
                let why: String = why.chars().take(80).collect();
                return Err(format!("ChatGPT no ha dejado entrar ({why})."));
            }
        }
        let client = match (&known, get("client_id")) {
            (Some(known), None) => known.clone(),
            (Some(known), Some(given)) if given == known => given.to_string(),
            (None, Some(given)) if given != NEWCOMER && !given.is_empty() => given.to_string(),
            _ => return Err("ChatGPT no ha completado el alta. Inténtalo otra vez.".into()),
        };
        let code = get("code").ok_or("ChatGPT no ha completado el inicio de sesión.")?;
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", code),
            ("code_verifier", &verifier),
            ("redirect_uri", &back),
            ("resource", &self.0.at.api),
        ];
        let failed = |f: Failure| f.explain("ChatGPT", false, None).text;
        let answer = post(&self.0.at.token, &form).await.map_err(failed)?;
        let grant = Grant::read(&answer).map_err(failed)?;
        let keys = fetch(&self.0.at.keys).await.map_err(failed)?;
        let id = answer["id_token"].as_str().unwrap_or_default();
        let who = identity(id, &keys, &self.0.at.issuer, &client, &nonce)
            .ok_or("No se ha podido comprobar la respuesta de ChatGPT.")?;
        if known.is_some() && before.subject.as_ref().is_some_and(|s| *s != who.subject) {
            return Err("Has entrado con otra cuenta. Pulsa «Usar otra cuenta».".into());
        }

        let allowed = grant.scopes.split_whitespace().any(|s| s == PLAN);
        let usable = allowed && grant.refresh.is_some();
        let record = Record {
            host: before.host.clone(),
            client: Some(client),
            subject: Some(who.subject),
            email: who.email,
            refresh: grant.refresh.filter(|_| usable),
            declined: !allowed,
        };
        let (first, email) = (before.client.is_none(), record.email.clone());
        let unsaved = {
            let mut state = self.0.state.lock().await;
            let _turn = one_at_a_time().await;
            if usable || before.refresh.is_none() {
                state.access = usable.then_some(grant.access);
                self.save(&mut state, record).await
            } else {
                // La sesión que había sigue sirviendo.
                None
            }
        };
        if !allowed {
            return Err("Has entrado, pero sin permitir que se use tu plan de ChatGPT. \
                        Continúa otra vez y acéptalo."
                .into());
        }
        if !usable {
            return Err("ChatGPT no ha completado el inicio de sesión.".into());
        }
        // La sesión que se ha sustituido ya no hace falta.
        if let (Some(client), Some(refresh)) = (&before.client, &before.refresh) {
            let _ = self.revoke(client, refresh).await;
        }
        Ok(Signed { email, first, unsaved })
    }

    /// Cierra la sesión. `erase` = olvida también con qué cuenta se entró. `Ok(false)` = aquí está
    /// cerrada, pero OpenAI no lo ha confirmado.
    pub async fn sign_out(&self, erase: bool) -> Result<bool, String> {
        let mut state = self.0.state.lock().await;
        let _turn = one_at_a_time().await;
        state.access = None;
        let Some(mut record) = self.load(&state).await else { return Ok(true) };
        let mut told = true;
        if let (Some(client), Some(refresh)) = (&record.client, record.refresh.take()) {
            told = self.revoke(client, &refresh).await || self.revoke(client, &refresh).await;
        }
        if erase {
            record = Record { host: record.host, ..Record::new()? };
        }
        match self.save(&mut state, record).await {
            None => Ok(told),
            Some(why) => Err(why),
        }
    }

    async fn revoke(&self, client: &str, refresh: &str) -> bool {
        let form =
            [("token", refresh), ("token_type_hint", "refresh_token"), ("client_id", client)];
        let wait = Duration::from_secs(10);
        tokio::time::timeout(wait, post(&self.0.at.revoke, &form)).await.is_ok_and(|r| r.is_ok())
    }

    async fn load(&self, state: &State) -> Option<Record> {
        if let Some(record) = &state.unsaved {
            return Some(record.clone());
        }
        let me = self.0.clone();
        let kept = tokio::task::spawn_blocking(move || me.store.load(&me.account)).await;
        Record::read(&kept.ok()?.ok()??)
    }

    /// Devuelve por qué no se ha podido guardar. Entonces vale hasta que se cierre la aplicación.
    async fn save(&self, state: &mut State, record: Record) -> Option<String> {
        let kept = record.write();
        let me = self.0.clone();
        let saved = tokio::task::spawn_blocking(move || {
            let kept = kept.ok_or("la sesión no se puede guardar")?;
            me.store.save(&me.account, &kept)
        });
        let why = match saved.await {
            Ok(Ok(())) => None,
            Ok(Err(why)) => Some(why),
            Err(_) => Some("el almacén de credenciales ha fallado".to_string()),
        };
        state.unsaved = why.is_some().then_some(record);
        why
    }
}

/// Entre ventanas de la aplicación: el permiso para renovar solo se puede usar una vez. Si el
/// sistema no deja bloquear, se sigue sin ello.
async fn one_at_a_time() -> Option<File> {
    let locked = tokio::task::spawn_blocking(|| {
        let file = File::create(std::env::temp_dir().join("origami-patterns-chatgpt.lock")).ok()?;
        file.lock().ok()?;
        Some(file)
    });
    tokio::time::timeout(Duration::from_secs(30), locked).await.ok()?.ok()?
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    let filled = SystemRandom::new().fill(&mut bytes);
    filled.map_err(|_| "El sistema no da números aleatorios.".to_string())?;
    Ok(bytes)
}

fn secret() -> Result<String, String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// Un UUID versión 4.
fn host_id() -> Result<String, String> {
    let mut b = random::<16>()?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
    let parts = [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]];
    Ok(format!("urn:uuid:{}", parts.join("-")))
}

/// Lo que da la dirección de permisos.
struct Grant {
    access: Access,
    refresh: Option<String>,
    scopes: String,
}

impl Grant {
    fn read(answer: &Value) -> Result<Grant, Failure> {
        let token = answer["access_token"].as_str().and_then(ApiKey::new);
        let token = token.ok_or_else(|| Failure::new(Kind::Broken, "falta el permiso"))?;
        let seconds = answer["expires_in"].as_u64().unwrap_or(3600).min(86_400);
        Ok(Grant {
            access: Access { token, until: SystemTime::now() + Duration::from_secs(seconds) },
            refresh: answer["refresh_token"].as_str().map(str::to_string),
            scopes: answer["scope"].as_str().unwrap_or_default().to_string(),
        })
    }
}

async fn post(url: &str, form: &[(&str, &str)]) -> Result<Value, Failure> {
    let mut coded =
        Url::parse("http://x/").map_err(|e| Failure::new(Kind::Broken, e.to_string()))?;
    coded.query_pairs_mut().extend_pairs(form);
    let request = client(false)?
        .post(url)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(coded.query().unwrap_or_default().to_string());
    let body = body(send(request, of_token).await?).await?;
    // Al cerrar la sesión contesta en blanco.
    Ok(serde_json::from_slice(&body).unwrap_or_default())
}

async fn fetch(url: &str) -> Result<Value, Failure> {
    let body = body(send(client(false)?.get(url), of_status).await?).await?;
    Ok(serde_json::from_slice(&body).unwrap_or_default())
}

/// Un fallo al pedir o renovar el permiso. Solo estos obligan a entrar otra vez.
fn of_token(status: u16, body: &str, after: Option<Duration>) -> Failure {
    const DEAD: [&str; 6] = [
        "invalid_grant",
        "invalid_refresh_token",
        "token_expired",
        "refresh_token_expired",
        "refresh_token_invalidated",
        "refresh_token_reused",
    ];
    let json: Value = serde_json::from_str(body).unwrap_or_default();
    let code = json["error"]["code"].as_str().or(json["error"].as_str()).unwrap_or_default();
    if DEAD.contains(&code) {
        return Failure::new(Kind::SignIn, said(body));
    }
    of_status(status, body, after)
}

struct Identity {
    subject: String,
    email: Option<String>,
}

/// Comprueba la firma de OpenAI y que la respuesta es para nosotros y para este intento.
fn identity(
    token: &str,
    keys: &Value,
    issuer: &str,
    client: &str,
    nonce: &str,
) -> Option<Identity> {
    let (signed, signature) = token.rsplit_once('.')?;
    let (head, claims) = signed.split_once('.')?;
    let open = |part: &str| URL_SAFE_NO_PAD.decode(part).ok();
    let head: Value = serde_json::from_slice(&open(head)?).ok()?;
    if head["alg"] != "RS256" {
        return None;
    }
    let key = keys["keys"].as_array()?.iter().find(|k| k["kid"] == head["kid"])?;
    let (n, e) = (open(key["n"].as_str()?)?, open(key["e"].as_str()?)?);
    RsaPublicKeyComponents { n: &n, e: &e }
        .verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &open(signature)?)
        .ok()?;
    let claims: Value = serde_json::from_slice(&open(claims)?).ok()?;
    let for_us = match &claims["aud"] {
        Value::Array(all) => all.iter().any(|a| a == client),
        one => one == client,
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let live = claims["exp"].as_u64()? + SKEW > now;
    if !for_us || !live || claims["iss"] != issuer || claims["nonce"] != nonce {
        return None;
    }
    Some(Identity {
        subject: claims["sub"].as_str().filter(|s| !s.is_empty())?.to_string(),
        email: claims["email"].as_str().map(str::to_string),
    })
}

type Query = Vec<(String, String)>;

/// Espera la vuelta del navegador. Lo que no lleve nuestro `state` no es suyo y se ignora.
async fn callback(listener: TcpListener, state: String) -> Query {
    let (found, mut inbox) = mpsc::channel(1);
    loop {
        tokio::select! {
            Some(query) = inbox.recv() => return query,
            Ok((stream, _)) = listener.accept() => {
                // Cada una aparte: el navegador abre conexiones que no llega a usar.
                let (found, state) = (found.clone(), state.clone());
                tokio::spawn(async move {
                    let heard = visit(stream, &state);
                    if let Ok(Some(q)) = tokio::time::timeout(Duration::from_secs(20), heard).await {
                        let _ = found.send(q).await;
                    }
                });
            }
        }
    }
}

async fn visit(mut stream: TcpStream, state: &str) -> Option<Query> {
    let (mut head, mut chunk) = (Vec::new(), [0; 2048]);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 || head.len() + n > 32 * 1024 {
            return None;
        }
        head.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&head);
    let query = (|| {
        let path = head.strip_prefix("GET ")?.split(' ').next()?;
        let url = Url::parse("http://127.0.0.1").ok()?.join(path).ok()?;
        let query: Query = url.query_pairs().into_owned().collect();
        let ours = url.path() == CALLBACK && query.iter().any(|(k, v)| k == "state" && v == state);
        ours.then_some(query)
    })();
    let (status, text) = match query {
        Some(_) => ("200 OK", "Ya puedes cerrar esta página y volver a Origami Patterns."),
        None => ("404 Not Found", "Aquí no hay nada."),
    };
    let page = format!(
        "<!doctype html><html lang=\"es\"><meta charset=\"utf-8\"><title>{APP}</title>\
         <body style=\"font:18px system-ui;margin:4em auto;max-width:30em\"><p>{text}</p></body></html>"
    );
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\n\
         cache-control: no-store\r\nreferrer-policy: no-referrer\r\nconnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
    let _ = stream.shutdown().await;
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que el identificador del equipo tiene la forma que pide OpenAI y no se repite.
    #[test]
    fn el_equipo_tiene_un_identificador_valido() {
        let id = host_id().unwrap();
        let uuid = id.strip_prefix("urn:uuid:").unwrap();
        assert_eq!(uuid.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(uuid[14..].starts_with('4') && "89ab".contains(&uuid[19..20]), "{uuid}");
        assert_ne!(id, host_id().unwrap());
    }

    /// GARANTIZA que un fallo pasajero no cierra la sesión.
    #[test]
    fn solo_un_permiso_muerto_obliga_a_entrar_otra_vez() {
        let kind = |status, body| of_token(status, body, None).kind;
        assert_eq!(kind(400, r#"{"error":"invalid_grant"}"#), Kind::SignIn);
        assert_eq!(kind(401, r#"{"error":{"code":"refresh_token_reused"}}"#), Kind::SignIn);
        assert_eq!(kind(503, "<html>"), Kind::Busy);
        assert_ne!(kind(400, r#"{"error":"invalid_client"}"#), Kind::SignIn);
    }
}
