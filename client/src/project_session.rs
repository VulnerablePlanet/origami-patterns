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
use project_store::{Fingerprint, ProjectId, ThumbPolicy};

use crate::editor_ui::{EditorDocumentRes, EditorViewRes};
use crate::project_store::{ReqId, StoreClientRes, StoreRequest};

/// Cada cuánto se mira si hay algo que guardar.
pub const AUTOSAVE_PERIOD_SECS: f32 = 20.0;

/// Un guardado enviado y aún sin respuesta.
#[derive(Debug, Clone)]
struct InFlight {
    req: Option<ReqId>,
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
        if !self.writable || self.in_flight.is_some() || !self.is_dirty(document, view) {
            return None;
        }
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
        self.in_flight = Some(InFlight { req: None });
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

/// Cablea la sesión del proyecto en la app.
pub struct ProjectSessionPlugin;

impl Plugin for ProjectSessionPlugin {
    fn build(&self, app: &mut App) {
        use crate::app_screen::ScreenSet;
        app.init_resource::<ProjectSessionRes>()
            .add_systems(Update, project_autosave_tick.in_set(ScreenSet::Editor));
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
