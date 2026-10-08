//! La SESIÓN del proyecto abierto: a qué proyecto del almacén pertenece el
//! documento que hay en memoria y si lo que hay en disco está al día.
//!
//! Es el albarán que une el editor con el almacén: sin él, «guardar» no sabe
//! ADÓNDE escribir. Mientras no hay proyecto del almacén (el arranque actual,
//! `AppScreen::Editor(None)`), la sesión está VACÍA y nada de este módulo actúa:
//! el autoguardado global de siempre sigue siendo el único.
//!
//! Regla de oro: el autoguardado escribe SIEMPRE al proyecto de la sesión y con
//! la huella que se leyó al abrirlo (`expected`), de modo que si otra ventana
//! guardó antes recibimos `Conflict` en vez de pisarla (INV-3).

use bevy::prelude::*;
use editor_core::document::EditorDocument;
use formats::project::ViewPrefs;
use project_store::{Fingerprint, ProjectId, StoreError, ThumbPolicy};

use crate::editor_ui::{EditorDocumentRes, EditorViewRes};
use crate::project_store::{
    poll_store_replies, ReqId, StoreClientRes, StoreEnvelope, StoreReply, StoreReplyMsg,
    StoreRequest,
};

/// Cada cuánto se mira si hay algo que guardar.
pub const AUTOSAVE_PERIOD_SECS: f32 = 20.0;

/// Un guardado enviado y aún sin respuesta, con LO QUE se envió: al llegar la
/// respuesta, «lo guardado» es esto, no lo que haya en pantalla ya (el usuario
/// pudo seguir dibujando mientras tanto).
#[derive(Debug, Clone)]
struct InFlight {
    req: Option<ReqId>,
    document: EditorDocument,
    view: Option<ViewPrefs>,
}

/// Por qué el último guardado no se completó. El documento SIGUE en memoria
/// (INV-3): esto solo decide qué le dice la interfaz al usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveProblem {
    /// Otra ventana guardó antes: la huella del disco no es la que teníamos.
    Conflict { current: Fingerprint },
    /// El proyecto se movió a la papelera desde otra ventana.
    InTrash,
    /// Fallo de disco, cuota u otro: se reintenta en el siguiente periodo.
    Failed(String),
}

/// El proyecto abierto en el editor. Vacío (`id == None`) = sin proyecto.
#[derive(Resource, Debug, Default)]
pub struct ProjectSessionRes {
    id: Option<ProjectId>,
    writable: bool,
    fingerprint: Option<Fingerprint>,
    last_saved: Option<EditorDocument>,
    last_view: Option<ViewPrefs>,
    in_flight: Option<InFlight>,
    problem: Option<SaveProblem>,
    elapsed: f32,
}

impl ProjectSessionRes {
    /// Abre la sesión de un proyecto recién cargado: lo que hay en disco ES el
    /// documento recibido, así que nada está «sin guardar».
    pub fn begin(
        id: ProjectId,
        writable: bool,
        fingerprint: Fingerprint,
        document: EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Self {
        ProjectSessionRes {
            id: Some(id),
            writable,
            fingerprint: Some(fingerprint),
            last_saved: Some(document),
            last_view: view,
            in_flight: None,
            problem: None,
            elapsed: 0.0,
        }
    }

    pub fn id(&self) -> Option<ProjectId> {
        self.id
    }

    pub fn is_active(&self) -> bool {
        self.id.is_some()
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn fingerprint(&self) -> Option<Fingerprint> {
        self.fingerprint
    }

    pub fn has_in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Un conflicto o una papelera NO se arreglan reintentando: hace falta que el
    /// usuario decida. Un fallo de disco sí puede ser transitorio.
    fn blocks_autosave(&self) -> bool {
        matches!(self.problem, Some(SaveProblem::Conflict { .. } | SaveProblem::InTrash))
    }

    pub fn problem(&self) -> Option<&SaveProblem> {
        self.problem.as_ref()
    }

    /// Aplica la respuesta del almacén a un guardado. Las que no son de nuestro
    /// guardado en vuelo se ignoran (devuelve `false`).
    pub fn on_reply(&mut self, reply: &StoreEnvelope) -> bool {
        let Some(flight) = &self.in_flight else { return false };
        if flight.req != Some(reply.id) {
            return false;
        }
        let flight = self.in_flight.take().expect("comprobado arriba");
        match &reply.result {
            Ok(StoreReply::Saved(saved)) => {
                self.fingerprint = Some(saved.fingerprint);
                self.last_saved = Some(flight.document);
                self.last_view = flight.view;
                self.problem = None;
            }
            Err(StoreError::Conflict { current }) => {
                self.problem = Some(SaveProblem::Conflict { current: *current });
            }
            Err(StoreError::InTrash) => self.problem = Some(SaveProblem::InTrash),
            Err(other) => self.problem = Some(SaveProblem::Failed(other.to_string())),
            // Una respuesta de otro tipo a un Save no existe; se deja como error.
            Ok(_) => self.problem = Some(SaveProblem::Failed("respuesta inesperada".into())),
        }
        true
    }

    /// El id del guardado en vuelo, si ya se envió.
    pub fn in_flight_req(&self) -> Option<ReqId> {
        self.in_flight.as_ref().and_then(|f| f.req)
    }

    /// ¿Difiere lo que hay en pantalla de lo último guardado?
    pub fn is_dirty(&self, document: &EditorDocument, view: Option<ViewPrefs>) -> bool {
        self.last_saved.as_ref() != Some(document) || self.last_view != view
    }

    /// Avanza el reloj del autoguardado `dt` segundos. Si toca guardar (pasó el
    /// periodo, hay proyecto, se puede escribir, no hay otro guardado en vuelo y
    /// el documento cambió) devuelve la petición `Save` y anota su instantánea
    /// como «en vuelo»; quien la envíe debe llamar a [`Self::attach`] con su id.
    pub fn tick(
        &mut self,
        dt: f32,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        self.elapsed += dt;
        if self.elapsed < AUTOSAVE_PERIOD_SECS {
            return None;
        }
        self.elapsed = 0.0;
        if !self.writable
            || self.in_flight.is_some()
            || self.blocks_autosave()
            || !self.is_dirty(document, view)
        {
            return None;
        }
        self.save_request(document, view, ThumbPolicy::Skip)
    }

    /// «Sobrescribir» tras un conflicto: guarda YA lo que hay en pantalla sin
    /// exigir la huella (la decisión es del usuario). No hace nada si no se puede.
    pub fn overwrite(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
    ) -> Option<StoreRequest> {
        if !self.writable || self.in_flight.is_some() {
            return None;
        }
        self.problem = None;
        self.fingerprint = None;
        self.save_request(document, view, ThumbPolicy::Skip)
    }

    /// Anota el id con el que se envió el guardado en vuelo.
    pub fn attach(&mut self, req: ReqId) {
        if let Some(flight) = &mut self.in_flight {
            flight.req = Some(req);
        }
    }

    fn save_request(
        &mut self,
        document: &EditorDocument,
        view: Option<ViewPrefs>,
        thumb: ThumbPolicy,
    ) -> Option<StoreRequest> {
        let id = self.id?;
        self.in_flight = Some(InFlight { req: None, document: document.clone(), view });
        Some(StoreRequest::Save {
            id,
            document: Box::new(document.clone()),
            view,
            expected: self.fingerprint,
            thumb,
        })
    }
}

/// La vista del editor tal como viaja en el `.origami`.
pub fn view_prefs(view: &EditorViewRes) -> Option<ViewPrefs> {
    view.0.map(|v| ViewPrefs { center: v.center, half_extent: v.half_extent })
}

/// Autoguardado por proyecto: cada [`AUTOSAVE_PERIOD_SECS`], si el documento
/// cambió, lo escribe en SU proyecto. Sin proyecto del almacén no hace nada.
pub fn project_autosave_tick(
    time: Res<Time>,
    document: Res<EditorDocumentRes>,
    view: Res<EditorViewRes>,
    mut session: ResMut<ProjectSessionRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    if let Some(request) = session.tick(time.delta_secs(), &document.0, view_prefs(&view)) {
        let req = client.submit(request);
        session.attach(req);
    }
}

/// Aplica a la sesión las respuestas del almacén. Corre en CUALQUIER pantalla,
/// como `poll_store_replies`: una respuesta tardía no debe perderse.
pub fn project_session_replies(
    mut messages: MessageReader<StoreReplyMsg>,
    mut session: ResMut<ProjectSessionRes>,
) {
    for message in messages.read() {
        session.on_reply(&message.0);
    }
}

/// Cablea la sesión del proyecto en la app.
pub struct ProjectSessionPlugin;

impl Plugin for ProjectSessionPlugin {
    fn build(&self, app: &mut App) {
        use crate::app_screen::ScreenSet;
        app.init_resource::<ProjectSessionRes>()
            .add_systems(Update, project_autosave_tick.in_set(ScreenSet::Editor))
            .add_systems(Update, project_session_replies.after(poll_store_replies));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;
    use project_store::{IdSource, RandomIdsForTests};

    fn id() -> ProjectId {
        RandomIdsForTests::new(9).new_id()
    }

    fn fp() -> Fingerprint {
        Fingerprint::of(b"abierto")
    }

    fn with_crease() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn open_session(doc: &EditorDocument) -> ProjectSessionRes {
        ProjectSessionRes::begin(id(), true, fp(), doc.clone(), None)
    }

    #[test]
    fn sin_cambios_no_escribe_aunque_pase_el_periodo() {
        let doc = with_crease();
        let mut s = open_session(&doc);
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None), None);
        assert!(!s.has_in_flight());
    }

    #[test]
    fn con_cambios_escribe_a_ese_proyecto_con_la_huella_esperada() {
        let abierto = EditorDocument::default();
        let mut s = open_session(&abierto);
        let editado = with_crease();
        // Antes del periodo, nada.
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS - 0.1, &editado, None), None);
        // Al cumplirse, UN guardado a ESE proyecto, con la huella de apertura.
        let Some(StoreRequest::Save { id: to, document, view, expected, thumb }) =
            s.tick(0.2, &editado, None)
        else {
            panic!("debio pedir un Save")
        };
        assert_eq!(Some(to), s.id());
        assert_eq!(*document, editado);
        assert_eq!(view, None);
        assert_eq!(expected, Some(fp()));
        assert_eq!(thumb, ThumbPolicy::Skip, "la miniatura solo se regenera al salir");
        assert!(s.has_in_flight());
    }

    #[test]
    fn con_uno_en_vuelo_omite_el_segundo() {
        let abierto = EditorDocument::default();
        let mut s = open_session(&abierto);
        let editado = with_crease();
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(7));
        assert_eq!(s.in_flight_req(), Some(ReqId(7)));
        // Pasa otro periodo y el documento sigue cambiando: no se solapa.
        let mut mas = editado.clone();
        mas.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS, &mas, None), None);
    }

    #[test]
    fn solo_lectura_no_guarda() {
        let abierto = EditorDocument::default();
        let mut s = ProjectSessionRes::begin(id(), false, fp(), abierto, None);
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &with_crease(), None), None);
        assert!(!s.has_in_flight());
    }

    #[test]
    fn sin_proyecto_no_guarda_nunca() {
        let mut s = ProjectSessionRes::default();
        assert!(!s.is_active());
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &with_crease(), None), None);
    }

    #[test]
    fn un_cambio_solo_de_vista_tambien_cuenta() {
        let doc = with_crease();
        let mut s = open_session(&doc);
        let vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 0.7 });
        let Some(StoreRequest::Save { view, .. }) = s.tick(AUTOSAVE_PERIOD_SECS, &doc, vista)
        else {
            panic!("la vista cambio")
        };
        assert_eq!(view, vista);
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;
    use crate::project_store::StoreReply;
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use std::time::Duration;

    /// App sin ventana con el almacén en memoria y UN proyecto ya abierto.
    fn app_with_open_project() -> (App, ProjectId) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .init_resource::<ProjectSessionRes>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_systems(Update, project_autosave_tick);
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        (app, id)
    }

    /// Un frame que dura `secs`.
    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    }

    fn drain(app: &mut App) -> Vec<crate::project_store::StoreEnvelope> {
        app.world_mut().non_send_resource_mut::<StoreClientRes>().drain()
    }

    #[test]
    fn el_sistema_escribe_en_el_proyecto_de_la_sesion_cuando_hay_cambios() {
        let (mut app, id) = app_with_open_project();
        let mut editado = EditorDocument::default();
        editado.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado.clone();

        frame(&mut app, AUTOSAVE_PERIOD_SECS - 1.0);
        assert!(drain(&mut app).is_empty(), "aun no toca");
        frame(&mut app, 2.0);
        let respuestas = drain(&mut app);
        assert_eq!(respuestas.len(), 1);
        assert!(matches!(respuestas[0].result, Ok(StoreReply::Saved(_))));

        let client = app.world().non_send_resource::<StoreClientRes>();
        let en_disco = block_on(client.inline_store().unwrap().open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, editado, "se guardo en ESE proyecto");
    }

    #[test]
    fn el_sistema_no_pide_nada_al_almacen_si_no_hay_cambios() {
        let (mut app, _) = app_with_open_project();
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        assert!(drain(&mut app).is_empty());
    }

    #[test]
    fn el_sistema_sin_proyecto_no_toca_el_almacen_aunque_el_documento_tenga_trazos() {
        let (mut app, _) = app_with_open_project();
        *app.world_mut().resource_mut::<ProjectSessionRes>() = ProjectSessionRes::default();
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc;
        frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
        assert!(drain(&mut app).is_empty());
    }
}

#[cfg(test)]
mod reply_tests {
    use super::*;
    use crate::project_store::StoreReplyMsg;
    use engine::planar::SegmentAssignment;
    use project_store::block_on::block_on;
    use project_store::{Fault, IdSource, Op, RandomIdsForTests, StoreError};
    use std::time::Duration;

    fn pid() -> ProjectId {
        RandomIdsForTests::new(4).new_id()
    }

    fn crease(doc: &mut EditorDocument, a: (f64, f64), b: (f64, f64)) {
        doc.add_crease(a, b, SegmentAssignment::Mountain).unwrap().unwrap();
    }

    /// Una sesion con un guardado ya enviado (id 3) de `editado`.
    fn session_with_save_in_flight() -> (ProjectSessionRes, EditorDocument) {
        let mut s = ProjectSessionRes::begin(
            pid(),
            true,
            Fingerprint::of(b"abierto"),
            EditorDocument::default(),
            None,
        );
        let mut editado = EditorDocument::default();
        crease(&mut editado, (0.1, 0.1), (0.9, 0.9));
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(3));
        (s, editado)
    }

    fn envelope(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
        StoreEnvelope { id: ReqId(id), result }
    }

    fn saved(fp: Fingerprint, s: &ProjectSessionRes) -> StoreReply {
        let meta = project_store::ProjectMeta {
            id: s.id().unwrap(),
            name: project_store::ProjectName::parse("X").unwrap(),
            created_at: project_store::UtcMillis(0),
            modified_at: project_store::UtcMillis(0),
            trashed_at: None,
            format_version: 1,
            revision: 1,
        };
        StoreReply::Saved(project_store::Saved { fingerprint: fp, meta, cache_stale: false })
    }

    #[test]
    fn saved_actualiza_la_huella_y_lo_enviado_pasa_a_ser_lo_guardado() {
        let (mut s, editado) = session_with_save_in_flight();
        let nueva = Fingerprint::of(b"guardado");
        let reply = envelope(3, Ok(saved(nueva, &s)));
        assert!(s.on_reply(&reply));
        assert_eq!(s.fingerprint(), Some(nueva));
        assert!(!s.has_in_flight());
        assert_eq!(s.problem(), None);
        assert!(!s.is_dirty(&editado, None), "lo enviado ya esta guardado");
        // Lo dibujado MIENTRAS volaba el guardado sigue pendiente.
        let mut mas = editado.clone();
        crease(&mut mas, (0.2, 0.8), (0.8, 0.2));
        assert!(s.is_dirty(&mas, None));
    }

    #[test]
    fn una_respuesta_ajena_se_ignora() {
        let (mut s, editado) = session_with_save_in_flight();
        let ajena = envelope(99, Ok(saved(Fingerprint::of(b"otra"), &s)));
        assert!(!s.on_reply(&ajena));
        assert!(!s.on_reply(&envelope(ReqId::BACKGROUND.0, Ok(StoreReply::Released))));
        assert!(s.has_in_flight());
        assert!(s.is_dirty(&editado, None));
        assert_eq!(s.fingerprint(), Some(Fingerprint::of(b"abierto")));
    }

    #[test]
    fn conflicto_deja_el_aviso_no_reintenta_y_conserva_el_documento() {
        let (mut s, editado) = session_with_save_in_flight();
        let otra = Fingerprint::of(b"otra ventana");
        assert!(s.on_reply(&envelope(3, Err(StoreError::Conflict { current: otra }))));
        assert_eq!(s.problem(), Some(&SaveProblem::Conflict { current: otra }));
        assert!(!s.has_in_flight());
        assert!(s.is_dirty(&editado, None), "el documento sigue sin guardar, en memoria");
        // Reintentar a ciegas pisaria a la otra ventana: no se hace.
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 5.0, &editado, None), None);
    }

    #[test]
    fn papelera_deja_el_aviso_y_no_reintenta() {
        let (mut s, editado) = session_with_save_in_flight();
        assert!(s.on_reply(&envelope(3, Err(StoreError::InTrash))));
        assert_eq!(s.problem(), Some(&SaveProblem::InTrash));
        assert_eq!(s.tick(AUTOSAVE_PERIOD_SECS * 5.0, &editado, None), None);
    }

    #[test]
    fn un_fallo_de_disco_es_error_y_se_reintenta_en_el_siguiente_periodo() {
        for fallo in [StoreError::Io("disco".into()), StoreError::QuotaExceeded] {
            let (mut s, editado) = session_with_save_in_flight();
            assert!(s.on_reply(&envelope(3, Err(fallo.clone()))));
            assert_eq!(s.problem(), Some(&SaveProblem::Failed(fallo.to_string())));
            assert!(!s.has_in_flight());
            assert!(s.is_dirty(&editado, None));
            assert!(
                matches!(
                    s.tick(AUTOSAVE_PERIOD_SECS, &editado, None),
                    Some(StoreRequest::Save { .. })
                ),
                "un fallo transitorio se reintenta"
            );
        }
    }

    #[test]
    fn un_guardado_correcto_borra_el_error_anterior() {
        let (mut s, editado) = session_with_save_in_flight();
        s.on_reply(&envelope(3, Err(StoreError::Io("x".into()))));
        assert!(s.tick(AUTOSAVE_PERIOD_SECS, &editado, None).is_some());
        s.attach(ReqId(4));
        let ok = saved(Fingerprint::of(b"ok"), &s);
        s.on_reply(&envelope(4, Ok(ok)));
        assert_eq!(s.problem(), None);
    }

    #[test]
    fn sobrescribir_tras_un_conflicto_guarda_sin_huella_esperada() {
        let (mut s, editado) = session_with_save_in_flight();
        s.on_reply(&envelope(
            3,
            Err(StoreError::Conflict { current: Fingerprint::of(b"otra ventana") }),
        ));
        let Some(StoreRequest::Save { expected, thumb, .. }) = s.overwrite(&editado, None) else {
            panic!("debio pedir un Save")
        };
        assert_eq!(expected, None, "sobrescribir = sin huella esperada");
        assert_eq!(thumb, ThumbPolicy::Skip);
        assert_eq!(s.problem(), None);
        assert!(s.has_in_flight());
    }

    // ---- De extremo a extremo, con MemVfs y fallos inyectados ----

    fn app_with_project() -> (App, ProjectId) {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<EditorDocumentRes>()
            .init_resource::<EditorViewRes>()
            .add_message::<StoreReplyMsg>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_systems(Update, poll_store_replies)
            .add_plugins(ProjectSessionPlugin);
        let (id, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
            (meta.id, opened.fingerprint)
        };
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None);
        (app, id)
    }

    fn frame(app: &mut App, secs: f32) {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    }

    /// Dibuja algo en el editor (el documento de la ECS).
    fn draw(app: &mut App) -> EditorDocument {
        let mut doc = EditorDocument::default();
        crease(&mut doc, (0.1, 0.1), (0.9, 0.9));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
        doc
    }

    fn session(app: &App) -> &ProjectSessionRes {
        app.world().resource::<ProjectSessionRes>()
    }

    type MemStore = project_store::DirStore<
        project_store::MemVfs,
        crate::project_store::env::SystemClock,
        crate::project_store::env::UuidIds,
    >;

    fn store_of(app: &App) -> &MemStore {
        app.world().non_send_resource::<StoreClientRes>().inline_store().unwrap()
    }

    /// Un periodo de autoguardado y los frames necesarios para que la
    /// respuesta llegue y se aplique.
    fn autosave_round(app: &mut App) {
        frame(app, AUTOSAVE_PERIOD_SECS + 1.0);
        frame(app, 0.0);
    }

    #[test]
    fn de_extremo_a_extremo_el_guardado_correcto_actualiza_la_huella() {
        let (mut app, id) = app_with_project();
        let antes = session(&app).fingerprint();
        let doc = draw(&mut app);
        autosave_round(&mut app);
        assert!(!session(&app).has_in_flight(), "la respuesta debio aplicarse");
        assert_eq!(session(&app).problem(), None);
        assert_ne!(session(&app).fingerprint(), antes);
        assert!(!session(&app).is_dirty(&doc, None));
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(Some(en_disco.fingerprint), session(&app).fingerprint());
    }

    #[test]
    fn de_extremo_a_extremo_un_disco_lleno_da_error_y_el_documento_sigue_en_memoria() {
        let (mut app, id) = app_with_project();
        let doc = draw(&mut app);
        store_of(&app).vfs().inject(Op::Write, "project.origami", Fault::Quota, None);
        autosave_round(&mut app);
        assert_eq!(
            session(&app).problem(),
            Some(&SaveProblem::Failed(StoreError::QuotaExceeded.to_string()))
        );
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, doc, "documento intacto");
        // Se libera espacio: el siguiente periodo lo guarda solo.
        store_of(&app).vfs().clear_faults();
        autosave_round(&mut app);
        assert_eq!(session(&app).problem(), None);
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, doc);
    }

    #[test]
    fn de_extremo_a_extremo_otra_ventana_que_guardo_antes_da_conflicto_sin_pisarla() {
        let (mut app, id) = app_with_project();
        draw(&mut app);
        // Otra ventana guarda su version antes que nosotros.
        let mut ajeno = EditorDocument::default();
        crease(&mut ajeno, (0.3, 0.3), (0.7, 0.7));
        block_on(store_of(&app).save(id, &ajeno, None, None, ThumbPolicy::Skip)).unwrap().unwrap();
        autosave_round(&mut app);
        assert!(matches!(session(&app).problem(), Some(SaveProblem::Conflict { .. })));
        let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, ajeno, "NO se piso lo de la otra ventana");
    }

    #[test]
    fn de_extremo_a_extremo_un_proyecto_en_la_papelera_avisa_sin_guardar() {
        let (mut app, id) = app_with_project();
        draw(&mut app);
        block_on(store_of(&app).trash(id)).unwrap().unwrap();
        autosave_round(&mut app);
        assert_eq!(session(&app).problem(), Some(&SaveProblem::InTrash));
    }
}
