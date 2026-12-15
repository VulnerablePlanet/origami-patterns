//! Tests de «Actualizar ahora»: hilo real, red, ventanas y disco de mentira (todo en `tempfile`).

use super::super::stage::{part_path, NSIS_DIR};
use super::super::test_support::*;
use super::*;
use crate::toasts::ToastAction;
use editor_core::document::EditorDocument;
use project_store::{Fingerprint, IdSource, RandomIdsForTests};
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

const URL: &str = "https://github.com/o/r/releases/download/v0.2.0/paquete";
const TAG: &str = "v0.2.0";
const AVISO: &str = "Hay una versión nueva: v0.2.0.";

type Descarga = dyn Fn(&mut dyn FnMut(u64, Option<u64>), &AtomicBool) -> Result<Vec<u8>, TransportError>
    + Send
    + Sync;

thread_local! {
    /// Cuanto se queda el hilo del intento antes de acabar, DESPUES de entregar y de soltar el
    /// candado del disco. Lo lee `spawn_job` en el hilo que lanza (el del test): los demas tests,
    /// que corren en paralelo, no lo ven.
    pub(super) static RETENCION_AL_ACABAR: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
}

struct Banco {
    dir: tempfile::TempDir,
    descargas: Arc<AtomicUsize>,
    preguntas: Arc<AtomicUsize>,
    /// Lo que contesta la pregunta por otras ventanas (se puede cambiar entre intentos).
    ventanas: Arc<Mutex<Result<usize, Unverifiable>>>,
    toasts: ToastsRes,
    inst: Installer,
    formato: PackageFormat,
}

fn banco_con(formato: PackageFormat, descarga: Box<Descarga>) -> Banco {
    let dir = tempfile::tempdir().unwrap();
    let (descargas, preguntas) = (Arc::<AtomicUsize>::default(), Arc::<AtomicUsize>::default());
    let ventanas = Arc::new(Mutex::new(Ok(0)));
    let appimage = (formato == PackageFormat::AppImage).then(|| {
        let target = dir.path().join("App.AppImage");
        std::fs::write(&target, VIEJO).unwrap();
        target
    });
    let tools = InstallTools {
        download: {
            let descargas = descargas.clone();
            Arc::new(
                move |url: &str,
                      progreso: &mut dyn FnMut(u64, Option<u64>),
                      cancel: &AtomicBool| {
                    assert_eq!(url, URL);
                    descargas.fetch_add(1, Ordering::SeqCst);
                    descarga(progreso, cancel)
                },
            )
        },
        other_instances: {
            let (preguntas, ventanas) = (preguntas.clone(), ventanas.clone());
            Arc::new(move || {
                preguntas.fetch_add(1, Ordering::SeqCst);
                lock(&ventanas).clone()
            })
        },
        temp_root: dir.path().join("temp"),
        appimage,
    };
    std::fs::create_dir(&tools.temp_root).unwrap();
    let inst = Installer::new(tools, UpdateHandoff::default());
    let toasts = ToastsRes::default();
    let mut b = Banco { dir, descargas, preguntas, ventanas, toasts, inst, formato };
    b.ofrece(SIG_020, "0.2.0", Some(PAGE_020));
    b
}

/// El caso normal: la red entrega el paquete bueno.
fn banco(formato: PackageFormat) -> Banco {
    banco_con(formato, Box::new(|_, _| Ok(CARGA.to_vec())))
}

impl Banco {
    fn ofrece(&mut self, firma: &str, version: &str, page: Option<&str>) {
        self.inst.offer(Offered {
            tag: TAG.to_string(),
            text: AVISO.to_string(),
            page: page.map(str::to_string),
            version: v(version),
            package: PlatformEntry {
                url: URL.to_string(),
                signature: firma.to_string(),
                format: self.formato,
            },
        });
        self.toasts.remove_updates();
        self.toasts.push_update(AVISO, TAG, page.map(str::to_string), true);
    }
    /// El clic en «Actualizar ahora» (o «Reintentar»): consume el aviso y pide instalar.
    fn clic(&mut self) {
        self.clic_desde("0.1.0");
    }
    fn clic_desde(&mut self, local: &str) {
        let id = self.toasts.items()[0].id;
        self.toasts.press_action(id);
        self.inst.begin(TAG, v(local), &keys(), &mut self.toasts);
    }
    /// Fotogramas hasta que el hilo conteste. Devuelve si pidio cerrar la aplicacion.
    fn hasta_acabar(&mut self, mut session: Option<&mut ProjectSessionRes>) -> bool {
        let tope = Instant::now() + Duration::from_secs(30);
        while matches!(self.inst.attempt, Attempt::Running(_)) {
            assert!(Instant::now() < tope, "el intento no termino");
            if self.inst.step(&mut self.toasts, session.as_deref_mut()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }
    fn descargas(&self) -> usize {
        self.descargas.load(Ordering::SeqCst)
    }
    /// Los archivos de actualizacion que hay en disco (instalador, temporales y `.part`).
    fn restos(&self) -> Vec<String> {
        let mut v = nombres(&self.dir.path().join("temp").join(NSIS_DIR));
        v.extend(nombres(self.dir.path()).into_iter().filter(|n| n.ends_with(".part")));
        v
    }
    fn accion(&self) -> Option<&ToastAction> {
        assert!(self.toasts.items().len() <= 1, "{:?}", self.toasts.items());
        self.toasts.items().first().and_then(|t| t.action.as_ref())
    }
    /// El texto del error visible (con su enlace), o nada.
    fn error(&self) -> Option<(String, Option<String>)> {
        match self.accion() {
            Some(ToastAction::UpdateFailed { page, .. }) => {
                Some((self.toasts.items()[0].text.clone(), page.clone()))
            }
            _ => None,
        }
    }
    fn ofrece_actualizar(&self) -> bool {
        matches!(self.accion(), Some(ToastAction::Update { install: true, .. }))
    }
}

fn espera(que: &str, mut ya: impl FnMut() -> bool) {
    let tope = Instant::now() + Duration::from_secs(30);
    while !ya() {
        assert!(Instant::now() < tope, "no llego a pasar: {que}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn sesion() -> ProjectSessionRes {
    ProjectSessionRes::begin(
        RandomIdsForTests::new(3).new_id(),
        true,
        Fingerprint::of(b"abierto"),
        EditorDocument::default(),
        None,
    )
}

fn destino(s: &ProjectSessionRes) -> Option<AfterLeave> {
    s.leaving().map(Leaving::then)
}

// --- El camino bueno -----------------------------------------------------------------------------

#[test]
fn sin_pulsar_nada_no_se_descarga_ni_se_escribe() {
    let mut b = banco(PackageFormat::Nsis);
    for _ in 0..50 {
        assert!(!b.inst.step(&mut b.toasts, None));
    }
    assert_eq!(b.descargas(), 0);
    assert_eq!(b.restos(), Vec::<String>::new());
    assert!(b.ofrece_actualizar(), "el aviso sigue tal cual");
    // Y con el clic, si: la prueba no es trivial.
    b.clic();
    b.hasta_acabar(None);
    assert_eq!(b.descargas(), 1);
}

#[test]
fn sin_proyecto_abierto_prepara_el_paquete_y_pide_cerrar_ya() {
    for formato in [PackageFormat::Nsis, PackageFormat::AppImage] {
        let mut b = banco(formato);
        b.clic();
        // La pantalla de proyectos tiene una sesion SIN proyecto: no hay de que despedirse.
        let mut vacia = ProjectSessionRes::default();
        assert!(b.hasta_acabar(Some(&mut vacia)), "{formato:?}: cierra ya");
        assert_eq!(b.restos().len(), 1, "{formato:?}: {:?}", b.restos());
        // El plan esta PREPARADO, no comprometido: eso es de quien anuncia la salida.
        assert!(b.inst.handoff().take_committed().is_none());
        b.inst.handoff().commit();
        let plan = b.inst.handoff().take_committed().expect("el plan preparado");
        assert_eq!(plan.staged().version(), v("0.2.0"));
        assert_eq!(plan.page(), Some(PAGE_020));
        assert_eq!(plan.keys(), keys(), "las claves EN USO, no las embebidas");
        assert_eq!(std::fs::read(plan.staged().file()).unwrap(), CARGA);
        assert_eq!(b.toasts.items().len(), 0, "ni progreso ni aviso mientras se cierra");
    }
}

#[test]
fn con_un_proyecto_abierto_empieza_la_despedida_en_vez_de_cerrar() {
    let mut b = banco(PackageFormat::Nsis);
    let mut s = sesion();
    b.clic();
    assert!(!b.hasta_acabar(Some(&mut s)), "cierra la despedida, no nosotros");
    assert_eq!(destino(&s), Some(AfterLeave::ExitForUpdate));
    for _ in 0..5 {
        assert!(!b.inst.step(&mut b.toasts, Some(&mut s)));
    }
    assert!(b.inst.handoff().withdraw().is_some(), "el plan espera en el relevo");
}

#[test]
fn el_progreso_se_ve_y_al_terminar_dice_que_comprueba() {
    let (sigue, espera_a) = mpsc::channel::<()>();
    let espera_a = Mutex::new(espera_a);
    let mut b = banco_con(
        PackageFormat::Nsis,
        Box::new(move |progreso, _| {
            progreso(40, Some(100));
            lock(&espera_a).recv().unwrap();
            Ok(CARGA.to_vec())
        }),
    );
    b.clic();
    assert!(
        matches!(b.accion(), Some(ToastAction::UpdateProgress { .. })),
        "el progreso sale en cuanto se pulsa: {:?}",
        b.accion()
    );
    espera("ver el 40 %", || {
        let _ = b.inst.step(&mut b.toasts, None);
        b.toasts.items()[0].text.contains("40 %")
    });
    // Detenido en la pregunta por otras ventanas: ya no descarga, comprueba.
    let ventanas = b.ventanas.clone();
    let retenida = lock(&ventanas);
    sigue.send(()).unwrap();
    espera("ver «Comprobando»", || {
        let _ = b.inst.step(&mut b.toasts, None);
        b.toasts.items()[0].text.contains("Comprobando")
    });
    assert!(
        matches!(b.accion(), Some(ToastAction::UpdateProgress { .. })),
        "y se sigue pudiendo cancelar"
    );
    drop(retenida);
    assert!(b.hasta_acabar(None));
}

#[test]
fn un_segundo_clic_con_un_intento_en_marcha_no_lanza_otro() {
    let (sigue, espera_a) = mpsc::channel::<()>();
    let espera_a = Mutex::new(espera_a);
    let mut b = banco_con(
        PackageFormat::Nsis,
        Box::new(move |_, _| {
            lock(&espera_a).recv().unwrap();
            Ok(CARGA.to_vec())
        }),
    );
    b.clic();
    espera("que empiece", || b.descargas() == 1);
    for _ in 0..3 {
        b.inst.begin(TAG, v("0.1.0"), &keys(), &mut b.toasts);
    }
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(b.descargas(), 1);
    sigue.send(()).unwrap();
    assert!(b.hasta_acabar(None), "y el primero sigue su curso");
    // Ni cuando ya se esta cerrando.
    b.inst.begin(TAG, v("0.1.0"), &keys(), &mut b.toasts);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(b.descargas(), 1);
}

#[test]
fn pedir_una_version_que_no_es_la_ofrecida_no_hace_nada() {
    let mut b = banco(PackageFormat::Nsis);
    b.inst.begin("v9.9.9", v("0.1.0"), &keys(), &mut b.toasts);
    assert!(!b.inst.is_active());
    assert_eq!(b.descargas(), 0);
}

// --- Fallos: visibles, con reintento, y sin dejar nada ---------------------------------------------

#[test]
fn cada_fallo_se_ve_con_su_enlace_si_lo_hay_y_no_prepara_nada() {
    use TransportError as T;
    type Caso = (&'static str, fn() -> Result<Vec<u8>, TransportError>, &'static str, &'static str);
    let casos: [Caso; 7] = [
        ("sin conexion", || Err(T::Network("dns".into())), SIG_020, "conexión"),
        ("cortada", || Err(T::Io("reset".into())), SIG_020, "conexión"),
        ("tiempo agotado", || Err(T::TimedOut), SIG_020, "tardado demasiado"),
        ("cuerpo excesivo", || Err(T::TooLarge), SIG_020, "más grande"),
        (
            "404",
            || Err(T::Hop(crate::update_check::endpoints::HopError::Status(404))),
            SIG_020,
            "servidor",
        ),
        ("byte alterado", || Ok([CARGA, b"x"].concat()), SIG_020, "firma"),
        ("firma de otra version", || Ok(CARGA.to_vec()), SIG_030, "firma"),
    ];
    for (nombre, descarga, firma, pista) in casos {
        for page in [Some(PAGE_020), None] {
            let mut b = banco_con(PackageFormat::Nsis, Box::new(move |_, _| descarga()));
            b.ofrece(firma, "0.2.0", page);
            let mut s = sesion();
            b.clic();
            assert!(!b.hasta_acabar(Some(&mut s)), "{nombre}: no se cierra");
            let (texto, enlace) = b.error().unwrap_or_else(|| panic!("{nombre}: sin error"));
            assert!(texto.contains(pista), "{nombre}: {texto}");
            assert_eq!(enlace.as_deref(), page, "{nombre}");
            assert!(s.leaving().is_none(), "{nombre}: la app sigue usable");
            assert_eq!(b.restos(), Vec::<String>::new(), "{nombre}");
            assert!(b.inst.handoff().withdraw().is_none(), "{nombre}");
        }
    }
}

/// La version VERIFICADA se vuelve a comparar: igual o menor que la instalada no se prepara.
#[test]
fn un_paquete_autentico_que_no_es_mas_nuevo_se_rechaza() {
    for local in ["0.2.0", "0.3.0"] {
        let mut b = banco(PackageFormat::Nsis);
        b.clic_desde(local);
        assert!(!b.hasta_acabar(None), "{local}");
        let (texto, _) = b.error().expect("error visible");
        assert!(texto.contains("no es más nueva"), "{local}: {texto}");
        assert_eq!(b.preguntas.load(Ordering::SeqCst), 0, "{local}: ni se sigue adelante");
        assert_eq!(b.restos(), Vec::<String>::new(), "{local}: ni se escribe");
    }
    // La misma, con una instalada menor, si.
    let mut b = banco(PackageFormat::Nsis);
    b.clic_desde("0.1.9");
    assert!(b.hasta_acabar(None));
}

#[test]
fn un_fallo_al_escribir_se_ve_y_deja_el_appimage_intacto() {
    let mut b = banco(PackageFormat::AppImage);
    // Donde va el `.part` hay una carpeta con cosas: no se puede escribir.
    let target = b.dir.path().join("App.AppImage");
    let estorbo = part_path(&target);
    std::fs::create_dir(&estorbo).unwrap();
    std::fs::write(estorbo.join("x"), b"x").unwrap();
    b.clic();
    assert!(!b.hasta_acabar(None));
    assert!(b.error().expect("error visible").0.contains("disco"), "{:?}", b.error());
    assert_eq!(std::fs::read(&target).unwrap(), VIEJO);
}

#[test]
fn si_el_hilo_muere_sin_contestar_se_ve_un_error_y_se_puede_reintentar() {
    let primera = AtomicBool::new(true);
    let mut b = banco_con(
        PackageFormat::Nsis,
        Box::new(move |_, _| {
            if primera.swap(false, Ordering::SeqCst) {
                panic!("muerte a proposito (esperada en la prueba)");
            }
            Ok(CARGA.to_vec())
        }),
    );
    b.clic();
    assert!(!b.hasta_acabar(None));
    assert!(b.error().is_some());
    b.clic();
    assert!(b.hasta_acabar(None), "reintentar funciona");
}

// --- Otras ventanas (NSIS) --------------------------------------------------------------------------

#[test]
fn con_otras_ventanas_no_se_sale_y_reintentar_no_vuelve_a_bajar_el_paquete() {
    let mut b = banco(PackageFormat::Nsis);
    *lock(&b.ventanas) = Ok(2);
    let mut s = sesion();
    b.clic();
    assert!(!b.hasta_acabar(Some(&mut s)));
    let (texto, _) = b.error().expect("error visible");
    assert!(texto.contains("Cierra las otras ventanas"), "{texto}");
    assert!(s.leaving().is_none());
    assert!(b.inst.handoff().withdraw().is_none(), "nada en el relevo");
    // Sigue habiendo otra: lo mismo.
    *lock(&b.ventanas) = Ok(1);
    b.clic();
    assert!(!b.hasta_acabar(Some(&mut s)));
    assert!(b.error().is_some());
    // Ya no: sale, con el paquete que ya estaba.
    *lock(&b.ventanas) = Ok(0);
    b.clic();
    b.hasta_acabar(Some(&mut s));
    assert_eq!(destino(&s), Some(AfterLeave::ExitForUpdate));
    assert_eq!(b.descargas(), 1, "se bajo una vez");
    assert_eq!(b.preguntas.load(Ordering::SeqCst), 3, "y se pregunto las tres");
}

#[test]
fn si_no_se_puede_comprobar_tampoco_se_sale_y_no_afirma_que_las_haya() {
    let mut b = banco(PackageFormat::Nsis);
    *lock(&b.ventanas) = Err(Unverifiable("tasklist tardo demasiado".into()));
    b.clic();
    assert!(!b.hasta_acabar(None), "no saberlo NO es que no las haya");
    let (texto, _) = b.error().expect("error visible");
    assert!(texto.contains("No se ha podido comprobar si hay otras ventanas abiertas"), "{texto}");
    *lock(&b.ventanas) = Ok(0);
    b.clic();
    assert!(b.hasta_acabar(None));
    assert_eq!(b.descargas(), 1);
}

#[test]
fn un_paquete_guardado_que_ya_no_vale_se_vuelve_a_bajar() {
    let mut b = banco(PackageFormat::Nsis);
    *lock(&b.ventanas) = Ok(1);
    b.clic();
    b.hasta_acabar(None);
    let restos = b.restos();
    assert_eq!(restos.len(), 1, "{restos:?}");
    let instalador = b.dir.path().join("temp").join(NSIS_DIR).join(&restos[0]);
    std::fs::write(&instalador, b"otra cosa").unwrap();
    *lock(&b.ventanas) = Ok(0);
    b.clic();
    assert!(b.hasta_acabar(None));
    assert_eq!(b.descargas(), 2);
    assert_eq!(std::fs::read(&instalador).unwrap(), CARGA);
}

/// En Linux sustituir el archivo no cierra las otras ventanas: no se pregunta.
#[test]
fn un_appimage_no_pregunta_por_otras_ventanas() {
    let mut b = banco(PackageFormat::AppImage);
    *lock(&b.ventanas) = Ok(3);
    b.clic();
    assert!(b.hasta_acabar(None));
    assert_eq!(b.preguntas.load(Ordering::SeqCst), 0);
}

// --- Cancelar ---------------------------------------------------------------------------------------

#[test]
fn cancelar_a_mitad_de_la_descarga_la_para_y_devuelve_el_aviso() {
    let parada = Arc::new(AtomicBool::new(false));
    let vista = parada.clone();
    let mut b = banco_con(
        PackageFormat::Nsis,
        Box::new(move |_, cancel| {
            while !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            vista.store(true, Ordering::SeqCst);
            Err(TransportError::Cancelled)
        }),
    );
    b.clic();
    espera("que empiece", || b.descargas() == 1);
    b.inst.cancel(TAG, &mut b.toasts);
    assert!(b.ofrece_actualizar(), "se puede volver a pedir: {:?}", b.accion());
    assert_eq!(b.toasts.items()[0].text, AVISO);
    espera("que la descarga pare", || parada.load(Ordering::SeqCst));
    for _ in 0..10 {
        assert!(!b.inst.step(&mut b.toasts, None));
    }
    assert!(b.error().is_none(), "cancelar no es un error");
    assert_eq!(b.restos(), Vec::<String>::new());
}

/// El peor momento: el resultado YA esta en el canal, sin leer, cuando el usuario cancela.
#[test]
fn cancelar_con_el_resultado_ya_listo_no_prepara_ni_cierra_y_borra_lo_escrito() {
    for formato in [PackageFormat::Nsis, PackageFormat::AppImage] {
        let mut b = banco(formato);
        let mut s = sesion();
        b.clic();
        espera("que el paquete este escrito", || {
            let restos = b.restos();
            restos.len() == 1 && !restos[0].ends_with(".tmp")
        });
        // El hilo entrega Y suelta su extremo del canal ANTES de soltar el candado del disco: poder
        // tomarlo es que ya entrego, y que `cancel` tira el plan (y su archivo) ahi mismo, sin que
        // el hilo pueda hacerlo despues (ver `el_hilo_suelta_el_canal_antes_de_soltar_...`).
        espera("que lo entregue", || b.inst.disk.try_lock().is_ok());
        b.inst.cancel(TAG, &mut b.toasts);
        assert_eq!(b.restos(), Vec::<String>::new(), "{formato:?}");
        for _ in 0..10 {
            assert!(!b.inst.step(&mut b.toasts, Some(&mut s)));
        }
        assert!(s.leaving().is_none());
        b.inst.handoff().commit();
        assert!(b.inst.handoff().take_committed().is_none(), "{formato:?}");
        assert!(b.ofrece_actualizar());
    }
}

/// Cancelar tira lo que ya hubiera contestado el hilo, y su archivo con ello, EN ESE MOMENTO. Solo es
/// cierto si el hilo ya no tiene el canal cuando suelta el candado del disco: `std` libera lo que
/// quedo en el canal en quien lo suelte el ULTIMO de los dos extremos, y si el hilo soltaba su
/// extremo al ACABAR (despues del candado), `cancel` podia volver con el archivo aun en disco y
/// borrarse luego desde el hilo, ya sin candado (pisando lo que escribiera un intento nuevo).
#[test]
fn el_hilo_suelta_el_canal_antes_de_soltar_el_candado_del_disco() {
    RETENCION_AL_ACABAR.with(|r| r.set(Some(Duration::from_millis(500))));
    let mut b = banco(PackageFormat::AppImage);
    b.clic();
    RETENCION_AL_ACABAR.with(|r| r.set(None));
    espera("que el paquete este escrito", || !b.restos().is_empty());
    espera("que lo entregue", || b.inst.disk.try_lock().is_ok());
    let Attempt::Running(running) = &b.inst.attempt else { panic!("tenia que seguir en marcha") };
    let rx = lock(&running.rx);
    match rx.try_recv() {
        Ok(Outcome::Ready(plan)) => drop(plan),
        otro => panic!("tenia que haber un plan listo, y hay {:?}", otro.map(|_| ())),
    }
    assert!(
        matches!(rx.try_recv(), Err(TryRecvError::Disconnected)),
        "el hilo sigue teniendo el canal con el candado ya suelto"
    );
}

/// Cancelar mientras pregunta por otras ventanas (puede tardar 15 s) y volver a pedirlo: el intento
/// viejo recoge lo suyo y el nuevo acaba bien, sin pisarse los archivos.
#[test]
fn cancelar_y_volver_a_pedir_no_mezcla_los_dos_intentos() {
    let mut b = banco(PackageFormat::Nsis);
    let ventanas = b.ventanas.clone();
    let retenida = lock(&ventanas); // el primer hilo se queda preguntando
    b.clic();
    espera("que pregunte", || b.preguntas.load(Ordering::SeqCst) == 1);
    b.inst.cancel(TAG, &mut b.toasts);
    b.clic(); // el segundo
    espera("que baje el segundo", || b.descargas() == 2);
    assert!(!b.inst.step(&mut b.toasts, None));
    drop(retenida);
    assert!(b.hasta_acabar(None), "el segundo intento termina bien");
    b.inst.handoff().commit();
    let plan = b.inst.handoff().take_committed().expect("el plan del segundo");
    assert_eq!(std::fs::read(plan.staged().file()).unwrap(), CARGA, "y su archivo esta entero");
}

#[test]
fn cancelar_sin_nada_en_marcha_no_hace_nada() {
    let mut b = banco(PackageFormat::Nsis);
    b.inst.cancel(TAG, &mut b.toasts);
    assert!(b.ofrece_actualizar());
    assert_eq!(b.toasts.items().len(), 1);
    // Ni con una peticion que llega cuando la aplicacion ya se esta cerrando para actualizar.
    b.clic();
    assert!(b.hasta_acabar(None));
    b.inst.cancel(TAG, &mut b.toasts);
    b.inst.handoff().commit();
    assert!(b.inst.handoff().take_committed().is_some());
}

#[test]
fn un_paquete_guardado_no_se_queda_en_disco_si_ya_no_se_va_a_usar() {
    let mut b = banco(PackageFormat::Nsis);
    *lock(&b.ventanas) = Ok(1);
    b.clic();
    b.hasta_acabar(None);
    assert_eq!(b.restos().len(), 1);
    // «No avisar de esta» lo tira...
    b.inst.discard();
    assert_eq!(b.restos(), Vec::<String>::new());
    // ...y soltar la aplicacion, tambien.
    b.clic();
    b.hasta_acabar(None);
    assert_eq!(b.restos().len(), 1);
    let Banco { inst, dir, .. } = b;
    drop(inst);
    assert_eq!(nombres(&dir.path().join("temp").join(NSIS_DIR)), Vec::<String>::new());
}

// --- «Seguir editando» ------------------------------------------------------------------------------

#[test]
fn si_la_despedida_se_abandona_el_plan_sale_del_relevo_y_se_puede_volver_a_pedir() {
    let mut b = banco(PackageFormat::Nsis);
    let mut s = sesion();
    b.clic();
    b.hasta_acabar(Some(&mut s));
    assert!(b.toasts.items().is_empty());
    assert!(!b.inst.step(&mut b.toasts, Some(&mut s)), "con la despedida viva no cambia nada");
    assert!(b.inst.is_active());
    s = sesion(); // «Seguir editando»: el proyecto sigue abierto y sin despedida en marcha
    assert!(!b.inst.step(&mut b.toasts, Some(&mut s)));
    // Aunque algo intentara comprometerlo despues, ya no hay plan que aplicar.
    b.inst.handoff().commit();
    assert!(b.inst.handoff().take_committed().is_none());
    assert!(b.ofrece_actualizar(), "el aviso vuelve: {:?}", b.accion());
    b.clic();
    b.hasta_acabar(Some(&mut s));
    assert_eq!(destino(&s), Some(AfterLeave::ExitForUpdate));
    assert_eq!(b.descargas(), 1, "con el paquete que ya estaba preparado");
    assert_eq!(b.preguntas.load(Ordering::SeqCst), 2, "pero volviendo a mirar las ventanas");
}

#[test]
fn si_el_usuario_ya_estaba_cerrando_no_se_convierte_en_actualizacion() {
    let mut b = banco(PackageFormat::Nsis);
    let mut s = sesion();
    s.begin_leave(AfterLeave::Exit);
    b.clic();
    assert!(!b.hasta_acabar(Some(&mut s)));
    assert_eq!(b.descargas(), 1, "el intento llego a terminar");
    assert!(!b.inst.step(&mut b.toasts, Some(&mut s)));
    assert_eq!(destino(&s), Some(AfterLeave::Exit));
    b.inst.handoff().commit();
    assert!(b.inst.handoff().take_committed().is_none());
}

#[test]
fn una_vez_comprometido_ya_no_se_retira() {
    let mut b = banco(PackageFormat::Nsis);
    b.clic();
    assert!(b.hasta_acabar(None));
    b.inst.handoff().commit();
    for _ in 0..3 {
        assert!(!b.inst.step(&mut b.toasts, None), "y no pide cerrar dos veces");
    }
    assert!(b.inst.handoff().take_committed().is_some());
}

// --- La descarga real sobre una red falsa -------------------------------------------------------------

#[test]
fn la_descarga_lleva_el_tope_del_paquete_el_tiempo_total_y_no_mira_el_host() {
    use crate::update_check::transport::Resp;
    let visto = Arc::new(Mutex::new(Vec::new()));
    let anota = visto.clone();
    let http: Arc<HttpFn<'static>> = Arc::new(move |url: &str, queda: Option<Duration>| {
        lock(&anota).push((url.to_string(), queda));
        let (status, location, declarado) = match url {
            URL => (302, Some("https://cdn.example/paquete".to_string()), 0),
            "https://cdn.example/paquete" => (200, None, CARGA.len() as u64),
            _ => (200, None, PACKAGE_MAX_BYTES + 1),
        };
        let body = Box::new(std::io::Cursor::new(CARGA.to_vec()));
        Ok(Resp { status, location, content_length: Some(declarado), body })
    });
    let baja = package_downloader(http, TransportRule::Https);
    let no = AtomicBool::new(false);
    let mut ultimo = (0, None);
    let r = baja(URL, &mut |d, t| ultimo = (d, t), &no);
    assert_eq!(r, Ok(CARGA.to_vec()), "otro host por https: decide la firma");
    assert_eq!(ultimo, (CARGA.len() as u64, Some(CARGA.len() as u64)));
    let tope = CONNECT_TIMEOUT + PACKAGE_BODY_TIMEOUT;
    let visto = lock(&visto).clone();
    assert_eq!(visto.len(), 2);
    assert!(
        visto.iter().all(|(_, q)| q.is_some_and(|q| q <= tope && q > tope / 2)),
        "con tiempo total: {visto:?}"
    );
    // Mas grande que el tope: se aborta.
    let grande = baja("https://otro.example/enorme", &mut |_, _| {}, &no);
    assert_eq!(grande, Err(TransportError::TooLarge));
    // Un `http` no se llega a pedir.
    let inseguro = baja("http://x.example/p", &mut |_, _| {}, &no);
    assert!(matches!(inseguro, Err(TransportError::Hop(_))), "{inseguro:?}");
}
