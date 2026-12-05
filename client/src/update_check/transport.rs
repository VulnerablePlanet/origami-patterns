//! El transporte de la actualizacion (change `actualizacion-automatica`, lote 1). Solo escritorio.
//!
//! Capas: la politica de saltos es PURA (`endpoints::next_hop`); este archivo la ejecuta con una
//! funcion HTTP INYECTADA (`HttpFn`) y lee el cuerpo por trozos, con tope, progreso y cancelacion.
//! El adaptador real de red vive al final de este mismo archivo.

use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::endpoints::{
    initial_host_allowed, next_hop, validate_url, Hop, HopError, TransportRule, CONNECT_TIMEOUT,
};

/// Por que no se obtuvo el cuerpo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// La URL inicial no es del host del feed: se rechaza SIN hacer ninguna peticion.
    InitialHostNotAllowed,
    /// Un salto no cumple la regla (o la respuesta no es 2xx ni redireccion).
    Hop(HopError),
    /// El cuerpo supera el tope (declarado o real).
    TooLarge,
    /// El usuario cancelo.
    Cancelled,
    /// Se agoto el tiempo total.
    TimedOut,
    /// La peticion no llego a hacerse o fallo (sin red, TLS, tiempo de la red...).
    Network(String),
    /// Se corto la lectura del cuerpo.
    Io(String),
}

/// Tamano del trozo de lectura (y de la granularidad del progreso).
const CHUNK: usize = 16 * 1024;

/// Lee `reader` por trozos hasta `limit` bytes. `content_length` (si lo declaro el servidor) mayor
/// que el tope aborta ANTES de leer. Exceso, cancelacion o error de lectura abortan y descartan
/// lo recibido. `progress(recibidos, total_declarado)` se llama tras cada trozo.
pub fn read_limited(
    reader: &mut dyn Read,
    content_length: Option<u64>,
    limit: u64,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, TransportError> {
    if content_length.is_some_and(|declared| declared > limit) {
        return Err(TransportError::TooLarge);
    }
    let mut body = Vec::new();
    let mut chunk = vec![0u8; CHUNK];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(TransportError::Cancelled);
        }
        let read = match reader.read(&mut chunk) {
            Ok(0) => return Ok(body),
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(TransportError::Io(e.to_string())),
        };
        // Se compara ANTES de guardar: un servidor que miente en `Content-Length` no hace crecer
        // la memoria mas alla del tope.
        if body.len() as u64 + read as u64 > limit {
            return Err(TransportError::TooLarge);
        }
        body.extend_from_slice(&chunk[..read]);
        progress(body.len() as u64, content_length);
    }
}

/// La respuesta de UNA peticion: el cuerpo se deja SIN leer (se lee solo si es la definitiva).
pub struct Resp {
    pub status: u16,
    /// Cabecera `Location`, si vino.
    pub location: Option<String>,
    /// `Content-Length`, si lo declaro el servidor.
    pub content_length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

/// Una peticion GET SIN redirecciones automaticas. El segundo argumento es el tiempo que queda
/// del total (`None` = sin tope total). `Err` es un fallo de red ya como texto.
pub type HttpFn<'a> = dyn Fn(&str, Option<Duration>) -> Result<Resp, String> + Send + Sync + 'a;

/// Que descargar y con que reglas.
pub struct FetchSpec<'a> {
    pub url: &'a str,
    pub rule: TransportRule,
    /// Tope del cuerpo en bytes.
    pub limit: u64,
    /// Tiempo total de la operacion (todos los saltos y la lectura). `None` = sin tope total.
    pub total_timeout: Option<Duration>,
    /// Si la URL INICIAL debe ser del host del feed (la consulta si, la descarga no: decide la
    /// firma, no una lista de hosts).
    pub check_initial_host: bool,
}

/// Sigue los saltos a mano (`next_hop`) y lee el cuerpo de la respuesta definitiva con tope.
pub fn fetch(
    spec: &FetchSpec<'_>,
    http: &HttpFn<'_>,
    progress: &mut dyn FnMut(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<Vec<u8>, TransportError> {
    if spec.check_initial_host && !initial_host_allowed(spec.url) {
        return Err(TransportError::InitialHostNotAllowed);
    }
    validate_url(spec.url, spec.rule).map_err(TransportError::Hop)?;
    let started = Instant::now();
    let mut current = spec.url.to_string();
    let mut hops = 0;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(TransportError::Cancelled);
        }
        let remaining = match spec.total_timeout {
            Some(total) => match total.checked_sub(started.elapsed()) {
                Some(left) if !left.is_zero() => Some(left),
                _ => return Err(TransportError::TimedOut),
            },
            None => None,
        };
        let mut response = http(&current, remaining).map_err(TransportError::Network)?;
        match next_hop(&current, response.status, response.location.as_deref(), spec.rule, hops) {
            // El cuerpo solo se lee de la respuesta definitiva: el de un salto se descarta
            // al soltar `response`, sin leerlo.
            Ok(Hop::Final) => {
                return read_limited(
                    &mut response.body,
                    response.content_length,
                    spec.limit,
                    progress,
                    cancel,
                );
            }
            Ok(Hop::Follow(next)) => {
                current = next;
                hops += 1;
            }
            Err(error) => return Err(TransportError::Hop(error)),
        }
    }
}

// --- El adaptador de red: UNICO sitio que nombra `ureq` ---------------------------------------

/// La configuracion del agente HTTP. Sin redirecciones automaticas (el bucle es nuestro), con
/// el estado HTTP como respuesta (no como error) y `https_only` DERIVADO de la regla: `true` con
/// `Https`; `false` SOLO con `LoopbackHttp`, que si no haria fallar el E2E contra
/// `http://127.0.0.1`.
pub fn agent_config(rule: TransportRule, body_timeout: Option<Duration>) -> ureq::config::Config {
    ureq::config::Config::builder()
        .http_status_as_error(false)
        .https_only(rule == TransportRule::Https)
        .max_redirects(0)
        .user_agent(format!("origami-patterns/{}", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_body(body_timeout)
        .build()
}

/// `HttpFn` real. `body_timeout` es el tiempo maximo para recibir el cuerpo (el del paquete;
/// el feed va acotado por el tiempo total que reparte `fetch`).
pub fn ureq_http(
    rule: TransportRule,
    body_timeout: Option<Duration>,
) -> impl Fn(&str, Option<Duration>) -> Result<Resp, String> + Send + Sync + 'static {
    let agent = agent_config(rule, body_timeout).new_agent();
    move |url: &str, remaining: Option<Duration>| {
        let request = agent.get(url);
        // El tiempo que le queda a TODA la operacion acota esta llamada (conexion y cuerpo).
        let request = match remaining {
            Some(left) => request.config().timeout_global(Some(left)).build(),
            None => request,
        };
        let response = request.call().map_err(|e| e.to_string())?;
        let header = |name: &str| {
            response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string)
        };
        let location = header("location");
        let status = response.status().as_u16();
        let content_length = response.body().content_length();
        let body = response.into_body().into_reader();
        Ok(Resp { status, location, content_length, body: Box::new(body) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::Ordering;

    fn datos(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    fn lee(cuerpo: &[u8], declarado: Option<u64>, tope: u64) -> Result<Vec<u8>, TransportError> {
        read_limited(
            &mut Cursor::new(cuerpo.to_vec()),
            declarado,
            tope,
            &mut |_, _| {},
            &AtomicBool::new(false),
        )
    }

    /// Un lector que cuenta lo que se le pide leer y puede levantar la cancelacion.
    struct Espia<'a> {
        resto: Cursor<Vec<u8>>,
        lecturas: usize,
        cancelar_en: Option<(usize, &'a AtomicBool)>,
    }

    impl Read for Espia<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.lecturas += 1;
            if let Some((n, flag)) = self.cancelar_en {
                if self.lecturas == n {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            self.resto.read(buf)
        }
    }

    #[test]
    fn un_cuerpo_dentro_del_tope_se_entrega_entero() {
        let cuerpo = datos(1000);
        assert_eq!(lee(&cuerpo, Some(1000), 2000), Ok(cuerpo.clone()));
        // Justo en el tope tambien.
        assert_eq!(lee(&cuerpo, None, 1000), Ok(cuerpo));
    }

    #[test]
    fn un_exceso_de_un_solo_byte_aborta_y_no_entrega_nada() {
        assert_eq!(lee(&datos(1001), None, 1000), Err(TransportError::TooLarge));
        // Aunque el servidor declare menos de lo que manda.
        assert_eq!(lee(&datos(50_000), Some(10), 1000), Err(TransportError::TooLarge));
    }

    #[test]
    fn un_content_length_mayor_que_el_tope_aborta_antes_de_leer() {
        let cancel = AtomicBool::new(false);
        let mut espia = Espia { resto: Cursor::new(datos(10)), lecturas: 0, cancelar_en: None };
        let r = read_limited(&mut espia, Some(1001), 1000, &mut |_, _| {}, &cancel);
        assert_eq!(r, Err(TransportError::TooLarge));
        assert_eq!(espia.lecturas, 0, "no se leyo ni un byte");
        // Con el mismo lector y un tope suficiente SI se lee: la prueba no es trivial.
        let mut espia = Espia { resto: Cursor::new(datos(10)), lecturas: 0, cancelar_en: None };
        let r = read_limited(&mut espia, Some(10), 1000, &mut |_, _| {}, &cancel);
        assert_eq!(r, Ok(datos(10)));
        assert!(espia.lecturas > 0);
    }

    #[test]
    fn cancelar_a_mitad_aborta_y_descarta_lo_recibido() {
        let cancel = AtomicBool::new(false);
        let mut espia = Espia {
            resto: Cursor::new(datos(1_000_000)),
            lecturas: 0,
            cancelar_en: Some((3, &cancel)),
        };
        let r = read_limited(&mut espia, Some(1_000_000), 2_000_000, &mut |_, _| {}, &cancel);
        assert_eq!(r, Err(TransportError::Cancelled));
        assert!(espia.lecturas < 10, "paro pronto: {} lecturas", espia.lecturas);
    }

    #[test]
    fn una_cancelacion_previa_no_lee_nada() {
        let cancel = AtomicBool::new(true);
        let mut espia = Espia { resto: Cursor::new(datos(10)), lecturas: 0, cancelar_en: None };
        let r = read_limited(&mut espia, None, 1000, &mut |_, _| {}, &cancel);
        assert_eq!(r, Err(TransportError::Cancelled));
        assert_eq!(espia.lecturas, 0);
    }

    #[test]
    fn el_progreso_llega_por_trozos_hasta_el_total() {
        let cuerpo = datos(100 * 1024);
        let mut visto: Vec<(u64, Option<u64>)> = Vec::new();
        let r = read_limited(
            &mut Cursor::new(cuerpo.clone()),
            Some(cuerpo.len() as u64),
            1_000_000,
            &mut |hecho, total| visto.push((hecho, total)),
            &AtomicBool::new(false),
        );
        assert_eq!(r, Ok(cuerpo.clone()));
        assert!(visto.len() > 1, "por trozos, no de golpe: {visto:?}");
        assert!(visto.windows(2).all(|w| w[0].0 < w[1].0), "estrictamente creciente: {visto:?}");
        assert_eq!(visto.last(), Some(&(cuerpo.len() as u64, Some(cuerpo.len() as u64))));
    }

    #[test]
    fn un_error_de_lectura_es_un_error_y_no_un_cuerpo_a_medias() {
        struct Roto;
        impl Read for Roto {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("conexion cortada"))
            }
        }
        let r = read_limited(&mut Roto, None, 1000, &mut |_, _| {}, &AtomicBool::new(false));
        assert!(
            matches!(r, Err(TransportError::Io(ref m)) if m.contains("conexion cortada")),
            "{r:?}"
        );
    }

    // --- El bucle de saltos, con una red FALSA ---------------------------------------------

    use super::super::endpoints::{MAX_REDIRECTS, UPDATE_FEED_URL};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Guion {
        status: u16,
        location: Option<String>,
        content_length: Option<u64>,
        cuerpo: Vec<u8>,
    }

    fn guion(status: u16, location: Option<&str>, cuerpo: &[u8]) -> Guion {
        Guion {
            status,
            location: location.map(str::to_string),
            content_length: Some(cuerpo.len() as u64),
            cuerpo: cuerpo.to_vec(),
        }
    }

    /// Lector que anota que alguien leyo el cuerpo.
    struct Marca {
        datos: Cursor<Vec<u8>>,
        leido: Arc<AtomicBool>,
    }
    impl Read for Marca {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.leido.store(true, Ordering::SeqCst);
            self.datos.read(buf)
        }
    }

    /// Una red falsa: responde por URL, anota las llamadas y si se leyo algun cuerpo.
    struct Red {
        rutas: HashMap<String, Guion>,
        llamadas: Mutex<Vec<String>>,
        restos: Mutex<Vec<Option<Duration>>>,
        leido: Arc<AtomicBool>,
        peticiones: AtomicUsize,
    }

    impl Red {
        fn new(rutas: &[(&str, Guion)]) -> Red {
            Red {
                rutas: rutas.iter().map(|(u, g)| (u.to_string(), g.clone())).collect(),
                llamadas: Mutex::new(Vec::new()),
                restos: Mutex::new(Vec::new()),
                leido: Arc::new(AtomicBool::new(false)),
                peticiones: AtomicUsize::new(0),
            }
        }
        fn http(&self, url: &str, resto: Option<Duration>) -> Result<Resp, String> {
            self.peticiones.fetch_add(1, Ordering::SeqCst);
            self.llamadas.lock().unwrap().push(url.to_string());
            self.restos.lock().unwrap().push(resto);
            let g = self.rutas.get(url).ok_or_else(|| format!("sin conexion a {url}"))?;
            Ok(Resp {
                status: g.status,
                location: g.location.clone(),
                content_length: g.content_length,
                body: Box::new(Marca {
                    datos: Cursor::new(g.cuerpo.clone()),
                    leido: self.leido.clone(),
                }),
            })
        }
        fn llamadas(&self) -> Vec<String> {
            self.llamadas.lock().unwrap().clone()
        }
    }

    fn feed(red: &Red, spec: &FetchSpec<'_>) -> Result<Vec<u8>, TransportError> {
        fetch(spec, &|u, r| red.http(u, r), &mut |_, _| {}, &AtomicBool::new(false))
    }

    fn spec(url: &str) -> FetchSpec<'_> {
        FetchSpec {
            url,
            rule: TransportRule::Https,
            limit: 1000,
            total_timeout: None,
            check_initial_host: true,
        }
    }

    #[test]
    fn una_cadena_de_302_llega_al_200_y_entrega_su_cuerpo() {
        let red = Red::new(&[
            (UPDATE_FEED_URL, guion(302, Some("/b/latest.json"), b"no se lee")),
            (
                "https://vulnerableplanet.github.io/b/latest.json",
                guion(301, Some("https://otro.example/c.json"), b"tampoco"),
            ),
            ("https://otro.example/c.json", guion(200, None, b"{\"version\":\"0.2.0\"}")),
        ]);
        assert_eq!(feed(&red, &spec(UPDATE_FEED_URL)), Ok(b"{\"version\":\"0.2.0\"}".to_vec()));
        assert_eq!(
            red.llamadas(),
            [
                UPDATE_FEED_URL,
                "https://vulnerableplanet.github.io/b/latest.json",
                "https://otro.example/c.json"
            ]
        );
    }

    #[test]
    fn un_salto_a_http_no_se_pide_ni_se_lee_ningun_cuerpo() {
        let red = Red::new(&[
            (UPDATE_FEED_URL, guion(302, Some("http://defunkt.io/"), b"cuerpo del 302")),
            ("http://defunkt.io/", guion(200, None, b"servido por http")),
        ]);
        assert_eq!(
            feed(&red, &spec(UPDATE_FEED_URL)),
            Err(TransportError::Hop(HopError::Insecure))
        );
        assert_eq!(red.llamadas(), [UPDATE_FEED_URL], "no se pidio el destino http");
        assert!(!red.leido.load(Ordering::SeqCst), "no se leyo ningun cuerpo");
    }

    #[test]
    fn el_tope_de_saltos_aborta_una_cadena_infinita() {
        let red = Red::new(&[(UPDATE_FEED_URL, guion(302, Some(UPDATE_FEED_URL), b""))]);
        assert_eq!(
            feed(&red, &spec(UPDATE_FEED_URL)),
            Err(TransportError::Hop(HopError::TooManyHops))
        );
        assert_eq!(
            red.llamadas().len() as u32,
            MAX_REDIRECTS + 1,
            "la inicial y {MAX_REDIRECTS} saltos"
        );
    }

    #[test]
    fn un_404_o_un_429_es_un_error_sin_reintento_ni_lectura_del_cuerpo() {
        for status in [404u16, 429, 500] {
            let red = Red::new(&[(UPDATE_FEED_URL, guion(status, None, b"{\"message\":\"x\"}"))]);
            assert_eq!(
                feed(&red, &spec(UPDATE_FEED_URL)),
                Err(TransportError::Hop(HopError::Status(status))),
                "{status}"
            );
            assert_eq!(red.llamadas().len(), 1, "{status}: una sola peticion");
            assert!(!red.leido.load(Ordering::SeqCst), "{status}");
        }
    }

    #[test]
    fn un_host_inicial_no_permitido_no_hace_ninguna_peticion() {
        let ajena = "https://evil.example/updates/origami-patterns/latest.json";
        let red = Red::new(&[(ajena, guion(200, None, b"{}"))]);
        assert_eq!(feed(&red, &spec(ajena)), Err(TransportError::InitialHostNotAllowed));
        assert_eq!(red.peticiones.load(Ordering::SeqCst), 0);
        // Una descarga (sin comprobar el host inicial) SI llega: decide la firma, no una lista.
        let descarga = FetchSpec { check_initial_host: false, ..spec(ajena) };
        assert_eq!(feed(&red, &descarga), Ok(b"{}".to_vec()));
        assert_eq!(red.peticiones.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn una_url_inicial_que_incumple_la_regla_no_hace_ninguna_peticion() {
        let red = Red::new(&[]);
        for url in [
            "http://vulnerableplanet.github.io/latest.json",
            "https://u@vulnerableplanet.github.io/latest.json",
            "https://vulnerableplanet.github.io:8443/latest.json",
        ] {
            let descarga = FetchSpec { check_initial_host: false, ..spec(url) };
            assert!(matches!(feed(&red, &descarga), Err(TransportError::Hop(_))), "{url}");
        }
        assert_eq!(red.peticiones.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn el_cuerpo_definitivo_pasa_por_el_tope() {
        let grande = vec![7u8; 1500];
        // Sin `Content-Length`: se lee por trozos y se aborta al pasar el tope.
        let sin_longitud = Guion { content_length: None, ..guion(200, None, &grande) };
        let red = Red::new(&[(UPDATE_FEED_URL, sin_longitud)]);
        assert_eq!(feed(&red, &spec(UPDATE_FEED_URL)), Err(TransportError::TooLarge));
        assert!(red.leido.load(Ordering::SeqCst), "aqui SI se leyo hasta pasar el tope");
        // Con `Content-Length` mayor que el tope no se lee ni un byte.
        let red = Red::new(&[(UPDATE_FEED_URL, guion(200, None, &grande))]);
        assert_eq!(feed(&red, &spec(UPDATE_FEED_URL)), Err(TransportError::TooLarge));
        assert!(!red.leido.load(Ordering::SeqCst), "Content-Length mayor: no se leyo el cuerpo");
    }

    #[test]
    fn un_fallo_de_red_es_un_error_de_red() {
        let red = Red::new(&[]);
        let r = feed(&red, &spec(UPDATE_FEED_URL));
        assert!(
            matches!(r, Err(TransportError::Network(ref m)) if m.contains("sin conexion")),
            "{r:?}"
        );
        assert_eq!(red.llamadas().len(), 1);
    }

    #[test]
    fn cancelar_antes_de_empezar_no_hace_peticiones() {
        let red = Red::new(&[(UPDATE_FEED_URL, guion(200, None, b"{}"))]);
        let r = fetch(
            &spec(UPDATE_FEED_URL),
            &|u, r| red.http(u, r),
            &mut |_, _| {},
            &AtomicBool::new(true),
        );
        assert_eq!(r, Err(TransportError::Cancelled));
        assert_eq!(red.peticiones.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn el_tiempo_total_se_reparte_entre_los_saltos_y_vencido_aborta() {
        let red = Red::new(&[(UPDATE_FEED_URL, guion(200, None, b"{}"))]);
        let con_tiempo =
            FetchSpec { total_timeout: Some(Duration::from_secs(10)), ..spec(UPDATE_FEED_URL) };
        assert_eq!(feed(&red, &con_tiempo), Ok(b"{}".to_vec()));
        let restos = red.restos.lock().unwrap().clone();
        assert_eq!(restos.len(), 1);
        let resto = restos[0].expect("se pasa el tiempo que queda");
        assert!(resto > Duration::ZERO && resto <= Duration::from_secs(10), "{resto:?}");
        // Sin tope total no se pasa nada.
        let red = Red::new(&[(UPDATE_FEED_URL, guion(200, None, b"{}"))]);
        assert_eq!(feed(&red, &spec(UPDATE_FEED_URL)), Ok(b"{}".to_vec()));
        assert_eq!(red.restos.lock().unwrap().clone(), [None]);
        // Tiempo ya agotado: ni una peticion.
        let red = Red::new(&[(UPDATE_FEED_URL, guion(200, None, b"{}"))]);
        let vencido = FetchSpec { total_timeout: Some(Duration::ZERO), ..spec(UPDATE_FEED_URL) };
        assert_eq!(feed(&red, &vencido), Err(TransportError::TimedOut));
        assert_eq!(red.peticiones.load(Ordering::SeqCst), 0);
    }

    // --- El adaptador real ------------------------------------------------------------------

    #[test]
    fn la_configuracion_del_agente_sigue_la_politica() {
        let produccion = agent_config(TransportRule::Https, Some(Duration::from_secs(900)));
        assert_eq!(produccion.max_redirects(), 0, "los saltos los sigue el bucle, no ureq");
        assert!(!produccion.http_status_as_error(), "un 404 es una respuesta, no un error");
        assert!(produccion.https_only(), "Https: https_only activo");
        let t = produccion.timeouts();
        assert_eq!(t.connect, Some(Duration::from_secs(10)));
        assert_eq!(t.recv_body, Some(Duration::from_secs(900)));
        assert_eq!(t.global, None, "el tiempo total lo reparte `fetch`, llamada a llamada");
        // SOLO la regla de depuracion lo apaga.
        let depuracion = agent_config(TransportRule::LoopbackHttp, None);
        assert!(!depuracion.https_only());
        assert_eq!(depuracion.max_redirects(), 0);
        assert_eq!(depuracion.timeouts().recv_body, None);
    }

    /// Un servidor HTTP minimo en loopback: contesta `respuestas[i]` a la i-esima conexion y
    /// cuenta las conexiones. Termina cuando ya no quedan respuestas.
    fn servidor(respuestas: Vec<String>) -> (u16, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let puerto = listener.local_addr().unwrap().port();
        let conexiones = Arc::new(AtomicUsize::new(0));
        let cuenta = conexiones.clone();
        let hilo = std::thread::spawn(move || {
            for respuesta in respuestas {
                let Ok((mut socket, _)) = listener.accept() else { return };
                cuenta.fetch_add(1, Ordering::SeqCst);
                let mut peticion = [0u8; 2048];
                let _ = socket.read(&mut peticion);
                let _ = socket.write_all(respuesta.as_bytes());
            }
        });
        (puerto, conexiones, hilo)
    }

    fn http_con(estado: &str, cabeceras: &str, cuerpo: &str) -> String {
        format!(
            "HTTP/1.1 {estado}\r\nContent-Length: {}\r\nConnection: close\r\n{cabeceras}\r\n{cuerpo}",
            cuerpo.len()
        )
    }

    #[test]
    fn el_adaptador_real_sigue_un_salto_y_lee_el_cuerpo_con_la_regla_de_depuracion() {
        let (puerto, conexiones, hilo) = servidor(vec![
            http_con("302 Found", "Location: /final.json\r\n", "salto"),
            http_con("200 OK", "", "{\"version\":\"0.2.0\"}"),
        ]);
        let inicial = format!("http://127.0.0.1:{puerto}/updates/origami-patterns/latest.json");
        let spec = FetchSpec {
            url: &inicial,
            rule: TransportRule::LoopbackHttp,
            limit: 1000,
            total_timeout: Some(Duration::from_secs(10)),
            check_initial_host: false,
        };
        let http = ureq_http(TransportRule::LoopbackHttp, None);
        let r = fetch(&spec, &http, &mut |_, _| {}, &AtomicBool::new(false));
        assert_eq!(r, Ok(b"{\"version\":\"0.2.0\"}".to_vec()));
        assert_eq!(conexiones.load(Ordering::SeqCst), 2, "el salto lo siguio nuestro bucle");
        hilo.join().unwrap();
    }

    #[test]
    fn el_adaptador_real_devuelve_un_404_como_respuesta_no_como_error_de_red() {
        let (puerto, _, hilo) =
            servidor(vec![http_con("404 Not Found", "", "{\"message\":\"x\"}")]);
        let url = format!("http://127.0.0.1:{puerto}/x");
        let http = ureq_http(TransportRule::LoopbackHttp, None);
        let spec = FetchSpec {
            url: &url,
            rule: TransportRule::LoopbackHttp,
            limit: 1000,
            total_timeout: None,
            check_initial_host: false,
        };
        let r = fetch(&spec, &http, &mut |_, _| {}, &AtomicBool::new(false));
        assert_eq!(r, Err(TransportError::Hop(HopError::Status(404))));
        hilo.join().unwrap();
    }

    #[test]
    fn con_la_regla_de_produccion_el_agente_no_se_conecta_ni_a_loopback_por_http() {
        let (puerto, conexiones, hilo) = servidor(vec![http_con("200 OK", "", "x")]);
        let url = format!("http://127.0.0.1:{puerto}/x");
        // Defensa en profundidad: aunque `fetch` no la hubiera validado, `https_only` la corta.
        let http = ureq_http(TransportRule::Https, None);
        assert!(http(&url, None).is_err());
        assert_eq!(conexiones.load(Ordering::SeqCst), 0, "no llego a conectar");
        // Cierra el servidor (espera una conexion): una peticion cualquiera la consume.
        let _ = std::net::TcpStream::connect(("127.0.0.1", puerto));
        hilo.join().unwrap();
    }

    // --- A mano, contra la red real: `cargo test -p client --lib -- --ignored transporte_real` ---

    fn real(url: &str, limite: u64, comprobar_host: bool) -> Result<Vec<u8>, TransportError> {
        let spec = FetchSpec {
            url,
            rule: TransportRule::Https,
            limit: limite,
            total_timeout: Some(Duration::from_secs(30)),
            check_initial_host: comprobar_host,
        };
        let http = ureq_http(TransportRule::Https, Some(Duration::from_secs(60)));
        fetch(&spec, &http, &mut |_, _| {}, &AtomicBool::new(false))
    }

    /// Un activo de Release de GitHub: 302 de `github.com` a `release-assets.githubusercontent.com`.
    const ACTIVO_REAL: &str =
        "https://github.com/jedisct1/minisign/releases/download/0.11/minisign-0.11-win64.zip.minisig";

    #[test]
    #[ignore = "usa la red: ejecutar a mano"]
    fn transporte_real_sigue_el_302_de_un_activo_de_release() {
        let cuerpo = real(ACTIVO_REAL, 64 * 1024, false).expect("descarga");
        assert!(
            cuerpo.starts_with(b"untrusted comment:"),
            "{:?}",
            String::from_utf8_lossy(&cuerpo)
        );
    }

    #[test]
    #[ignore = "usa la red: ejecutar a mano"]
    fn transporte_real_corta_un_cuerpo_que_pasa_el_tope() {
        assert_eq!(real(ACTIVO_REAL, 100, false), Err(TransportError::TooLarge));
    }

    #[test]
    #[ignore = "usa la red: ejecutar a mano"]
    fn transporte_real_rechaza_la_bajada_a_http_de_una_redireccion() {
        // `defunkt.github.io` contesta 301 a `http://defunkt.io/` (medido en el diseno).
        assert_eq!(
            real("https://defunkt.github.io/", 64 * 1024, false),
            Err(TransportError::Hop(HopError::Insecure))
        );
    }

    #[test]
    #[ignore = "usa la red: ejecutar a mano"]
    fn transporte_real_el_feed_responde_con_un_manifiesto_o_un_404() {
        // Antes de la primera publicacion `latest.json` da 404; despues, un JSON con `version`.
        match real(UPDATE_FEED_URL, super::super::endpoints::FEED_MAX_BYTES, true) {
            Ok(cuerpo) => {
                let json = String::from_utf8(cuerpo).expect("UTF-8");
                assert!(json.contains("\"version\""), "{json}");
            }
            Err(e) => assert_eq!(e, TransportError::Hop(HopError::Status(404))),
        }
    }
}
