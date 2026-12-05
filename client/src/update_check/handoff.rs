//! El relevo entre la aplicacion en marcha y lo que se hace cuando ya se cerro (change
//! `actualizacion-automatica`, lote 4).
//!
//! Aplicar la actualizacion (lanzar el instalador, sustituir el AppImage) ocurre en `main`, despues
//! de que `app.run()` vuelva: el `World` ya se solto y con el los bloqueos del almacen. Lo que hay
//! que hacer se deja aqui en DOS tiempos, y la separacion es la garantia:
//!
//! 1. `prepare`: el paquete esta verificado y escrito. Todavia no se va a instalar nada.
//! 2. `commit`: la despedida TERMINO (proyecto guardado y suelto). Solo entonces se aplicara.
//!
//! Un cierre normal despues de «Seguir editando» tiene un plan preparado pero sin comprometer, y
//! `take_committed` no lo entrega: no se instala nada que el usuario no este pidiendo AHORA.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bevy::prelude::Resource;
use minisign_verify::PublicKey;

use super::endpoints::is_allowed_notice_url;
use super::stage::{StagedAppImage, StagedNsis};
use super::version::Version;

/// El paquete ya escrito en disco, segun como esta instalada la app.
#[derive(Debug, Clone)]
pub enum Staged {
    Nsis(StagedNsis),
    AppImage(StagedAppImage),
}

impl Staged {
    /// El archivo preparado (el instalador, o el `.part` del AppImage).
    pub fn file(&self) -> &Path {
        match self {
            Staged::Nsis(nsis) => &nsis.path,
            Staged::AppImage(appimage) => &appimage.part,
        }
    }

    /// La version VERIFICADA del paquete.
    pub fn version(&self) -> Version {
        match self {
            Staged::Nsis(nsis) => nsis.proof().version(),
            Staged::AppImage(appimage) => appimage.proof().version(),
        }
    }
}

/// Todo lo que hace falta para aplicar la actualizacion FUERA de Bevy.
///
/// Es el DUENO del archivo preparado: si el plan se suelta sin aplicarse (cancelar, «No avisar de
/// esta», cerrar sin mas), el archivo se borra con el. Asi ningun camino puede dejar un instalador
/// verificado por ahi, ni siquiera el de un resultado que llega cuando ya nadie lo espera.
#[derive(Debug)]
pub struct UpdatePlan {
    staged: Staged,
    keys: Vec<PublicKey>,
    page: Option<String>,
    owns_file: bool,
}

impl UpdatePlan {
    /// `keys` son las claves EN USO (en una build de depuracion, la de prueba): re-verificar con
    /// otras rechazaria el paquete. `page` se vuelve a validar aqui: despues de esto se puede abrir.
    pub fn new(staged: Staged, keys: Vec<PublicKey>, page: Option<String>) -> Self {
        let number = staged.version().number();
        let page = page.filter(|url| is_allowed_notice_url(url, &number));
        UpdatePlan { staged, keys, page, owns_file: true }
    }

    pub fn staged(&self) -> &Staged {
        &self.staged
    }

    pub fn keys(&self) -> &[PublicKey] {
        &self.keys
    }

    /// La pagina de la version, ya validada, o ninguna.
    pub fn page(&self) -> Option<&str> {
        self.page.as_deref()
    }

    /// El archivo ya no es nuestro (el instalador esta en marcha, o el `.part` es ya el AppImage):
    /// soltar el plan no debe borrar nada.
    pub fn disown_file(&mut self) {
        self.owns_file = false;
    }
}

impl Drop for UpdatePlan {
    fn drop(&mut self) {
        if self.owns_file {
            // Mejor esfuerzo: si no se puede borrar, lo recoge la limpieza del arranque.
            let _ = std::fs::remove_file(self.staged.file());
        }
    }
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Empty,
    Prepared(UpdatePlan),
    Committed(UpdatePlan),
}

/// El estado compartido entre el plugin y `main`. Clonarlo comparte el mismo estado.
#[derive(Resource, Debug, Clone, Default)]
pub struct UpdateHandoff(Arc<Mutex<State>>);

impl UpdateHandoff {
    fn state(&self) -> MutexGuard<'_, State> {
        // Nadie lo deja a medias: un candado envenenado conserva un estado valido.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Deja un plan preparado. Sustituye al que hubiera sin comprometer; uno ya comprometido no se
    /// cambia (la aplicacion se esta cerrando para aplicarlo).
    pub fn prepare(&self, plan: UpdatePlan) {
        let mut state = self.state();
        match &mut *state {
            State::Committed(_) => {}
            State::Prepared(previous) => {
                // El mismo archivo reescrito: soltar el plan viejo no debe llevarse el nuevo.
                if previous.staged.file() == plan.staged.file() {
                    previous.disown_file();
                }
                *state = State::Prepared(plan);
            }
            State::Empty => *state = State::Prepared(plan),
        }
    }

    /// Compromete el plan preparado: se aplicara al salir. Sin plan no hace nada.
    pub fn commit(&self) {
        let mut state = self.state();
        *state = match std::mem::take(&mut *state) {
            State::Prepared(plan) => State::Committed(plan),
            other => other,
        };
    }

    /// Retira el plan si AUN no esta comprometido (el usuario eligio «Seguir editando»).
    pub fn withdraw(&self) -> Option<UpdatePlan> {
        let mut state = self.state();
        match std::mem::take(&mut *state) {
            State::Prepared(plan) => Some(plan),
            other => {
                *state = other;
                None
            }
        }
    }

    /// El plan comprometido, UNA vez. Uno solo preparado no se entrega.
    pub fn take_committed(&self) -> Option<UpdatePlan> {
        let mut state = self.state();
        match std::mem::take(&mut *state) {
            State::Committed(plan) => Some(plan),
            other => {
                *state = other;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn page(plan: &Option<UpdatePlan>) -> Option<&str> {
        plan.as_ref().and_then(UpdatePlan::page)
    }

    #[test]
    fn comprometer_sin_plan_no_hace_nada() {
        let h = UpdateHandoff::default();
        h.commit();
        assert!(h.take_committed().is_none());
        // Y no deja «armado» el relevo: un plan que llega despues sigue sin comprometer.
        let dir = tempfile::tempdir().unwrap();
        h.prepare(plan_nsis(dir.path(), None).0);
        assert!(h.take_committed().is_none());
        // (El plan sigue ahi: el `None` no es por haberlo perdido.)
        assert!(h.withdraw().is_some());
    }

    #[test]
    fn un_plan_comprometido_se_entrega_una_sola_vez() {
        let dir = tempfile::tempdir().unwrap();
        let h = UpdateHandoff::default();
        let (plan, file) = plan_nsis(dir.path(), Some(PAGE_020));
        h.prepare(plan);
        h.commit();
        let entregado = h.take_committed();
        assert_eq!(page(&entregado), Some(PAGE_020));
        assert_eq!(entregado.as_ref().map(|p| p.staged().file().to_path_buf()), Some(file));
        assert_eq!(entregado.map(|p| p.staged().version()), Some(v("0.2.0")));
        assert!(h.take_committed().is_none(), "una vez");
    }

    #[test]
    fn un_plan_solo_preparado_no_se_entrega_nunca() {
        let dir = tempfile::tempdir().unwrap();
        let h = UpdateHandoff::default();
        let (plan, file) = plan_nsis(dir.path(), None);
        h.prepare(plan);
        assert!(h.take_committed().is_none());
        assert!(file.exists(), "y preguntar no lo consume ni lo borra");
        h.commit();
        assert!(h.take_committed().is_some());
    }

    #[test]
    fn los_clones_comparten_el_estado() {
        let dir = tempfile::tempdir().unwrap();
        let en_main = UpdateHandoff::default();
        let en_el_plugin = en_main.clone();
        en_el_plugin.prepare(plan_nsis(dir.path(), None).0);
        en_el_plugin.commit();
        drop(en_el_plugin); // el `World` se suelta antes de que `main` mire
        assert!(en_main.take_committed().is_some());
    }

    #[test]
    fn retirar_devuelve_el_plan_sin_comprometer_y_nunca_el_comprometido() {
        let dir = tempfile::tempdir().unwrap();
        let h = UpdateHandoff::default();
        assert!(h.withdraw().is_none(), "sin plan");
        let (plan, file) = plan_nsis(dir.path(), Some(PAGE_020));
        h.prepare(plan);
        let retirado = h.withdraw();
        assert_eq!(page(&retirado), Some(PAGE_020));
        assert!(file.exists(), "retirarlo no borra el paquete: sirve para reintentar");
        h.commit();
        assert!(h.take_committed().is_none(), "comprometer despues de retirar no aplica nada");
        h.prepare(retirado.unwrap());
        h.commit();
        assert!(h.withdraw().is_none(), "lo comprometido ya no se retira");
        assert!(h.take_committed().is_some());
    }

    #[test]
    fn soltar_un_plan_sin_aplicar_borra_su_archivo() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, file) = plan_nsis(dir.path(), None);
        assert!(file.exists());
        drop(plan);
        assert!(!file.exists(), "nadie mas se va a encargar de el");
        // Tambien si se queda en el relevo (cerrar la app con un plan sin comprometer).
        let (plan, file) = plan_nsis(dir.path(), None);
        let h = UpdateHandoff::default();
        h.prepare(plan);
        assert!(file.exists());
        drop(h);
        assert!(!file.exists());
        // El AppImage instalado NUNCA se toca: solo el `.part`.
        let (plan, target, part) = plan_appimage(dir.path(), None);
        assert!(part.exists());
        drop(plan);
        assert!(!part.exists());
        assert_eq!(std::fs::read(target).unwrap(), VIEJO);
    }

    #[test]
    fn sustituir_un_plan_por_otro_del_mismo_archivo_no_borra_el_nuevo() {
        let dir = tempfile::tempdir().unwrap();
        let h = UpdateHandoff::default();
        h.prepare(plan_nsis(dir.path(), None).0);
        let (nuevo, file) = plan_nsis(dir.path(), None);
        h.prepare(nuevo);
        assert!(file.exists(), "el plan viejo no se lleva el archivo del nuevo");
        h.commit();
        // Con uno comprometido, otro plan no lo cambia.
        let otra = tempfile::tempdir().unwrap();
        let (tardio, su_archivo) = plan_nsis(otra.path(), None);
        h.prepare(tardio);
        assert!(!su_archivo.exists());
        assert_eq!(h.take_committed().unwrap().staged().file(), file);
    }

    #[test]
    fn un_plan_cuyo_archivo_ya_no_es_suyo_no_borra_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (mut plan, file) = plan_nsis(dir.path(), None);
        plan.disown_file();
        drop(plan);
        assert!(file.exists(), "el instalador esta en marcha");
    }

    #[test]
    fn el_enlace_solo_se_conserva_si_es_la_pagina_de_la_version_verificada() {
        let dir = tempfile::tempdir().unwrap();
        let guarda = |page| plan_nsis(dir.path(), page).0.page().map(str::to_string);
        assert_eq!(guarda(Some(PAGE_020)), Some(PAGE_020.to_string()));
        for malo in [
            "https://github.com/o/r/releases/tag/v0.3.0", // la pagina de OTRA version
            "https://evil.example/o/r/releases/tag/v0.2.0",
            "http://github.com/o/r/releases/tag/v0.2.0",
            "file:///C:/Windows/notepad.exe",
            "",
        ] {
            assert_eq!(guarda(Some(malo)), None, "{malo}");
        }
        assert_eq!(guarda(None), None);
    }
}
