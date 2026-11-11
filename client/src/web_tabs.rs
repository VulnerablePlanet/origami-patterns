//! Varias pestañas del mismo origen y una página que puede morir (T21.2, T21.3).
//!
//! La LÓGICA pura de dos decisiones del navegador, probada en nativo; los
//! manejadores del DOM (`BroadcastChannel`, `visibilitychange`, `pagehide`) viven en
//! `project_store::web_events` (solo wasm32) y no deciden nada.
//!
//! - [`RefreshPolicy`]: cuándo refrescar la lista de proyectos. Una pestaña que
//!   crea, guarda, renombra o elimina avisa por `BroadcastChannel`; las demás, si
//!   están mirando la lista, la refrescan. Al volver el foco a la pestaña se
//!   refresca si hace ≥ 2 s del último refresco. NUNCA se re-entra en la pantalla:
//!   solo se pide al almacén una lista nueva (el arreglo H1/M2 de L19c).
//! - [`HideSlot`]: el guardado de emergencia al ocultarse la página. Cuando la
//!   pestaña se oculta el navegador PAUSA `requestAnimationFrame`: no habrá más
//!   fotogramas de Bevy. Por eso la petición se prepara ANTES (en cada fotograma
//!   con cambios) y el manejador del DOM solo tiene que enviarla.
//!
//! Analogía de obra: `RefreshPolicy` es el aviso por megafonía entre cuadrillas;
//! `HideSlot` es la maleta lista junto a la puerta por si hay que salir corriendo.

/// Cuánto tiene que haber pasado desde el último refresco para refrescar al
/// recuperar el foco.
pub const FOCUS_REFRESH_MS: i64 = 2_000;

/// Dos avisos de otras pestañas seguidos se funden en un refresco: una ráfaga de
/// guardados no debe provocar una ráfaga de listados.
pub const NOTICE_COALESCE_MS: i64 = 300;

/// Lo que pasó en la página desde el último fotograma.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageEvents {
    /// Otra pestaña avisó de que cambió algún proyecto.
    pub remote_change: bool,
    /// Esta pestaña volvió a ser visible o recuperó el foco.
    pub became_visible: bool,
}

/// Cuándo refrescar la lista de proyectos.
#[derive(Debug, Clone, Copy, Default)]
pub struct RefreshPolicy {
    last_refresh_ms: Option<i64>,
    pending_notice: bool,
}

impl RefreshPolicy {
    pub fn new() -> Self {
        RefreshPolicy::default()
    }

    /// ¿Hay que pedir ahora una lista nueva? Se llama en cada fotograma (con
    /// `PageEvents::default()` si no pasó nada) para que un aviso retenido por la
    /// fusión de ráfagas acabe saliendo.
    pub fn plan(&mut self, events: PageEvents, now_ms: i64, on_projects: bool) -> bool {
        if !on_projects {
            self.pending_notice = false;
            return false;
        }
        if events.remote_change {
            self.pending_notice = true;
        }
        let elapsed_since = |last: i64| if now_ms < last { i64::MAX } else { now_ms - last };
        let window_open =
            self.last_refresh_ms.is_none_or(|last| elapsed_since(last) >= NOTICE_COALESCE_MS);
        let focus_due = events.became_visible
            && self.last_refresh_ms.is_none_or(|last| elapsed_since(last) >= FOCUS_REFRESH_MS);
        if (self.pending_notice && window_open) || focus_due {
            self.last_refresh_ms = Some(now_ms);
            self.pending_notice = false;
            return true;
        }
        false
    }
}

/// La petición de guardado preparada para el momento de ocultarse la página.
///
/// `armed` es lo que SE ENVIARÍA ahora mismo (o nada si no hay cambios); `fire`
/// lo envía UNA vez y lo aparca como «enviado» hasta que el siguiente fotograma
/// lo adopte (`take_fired`), porque la sesión necesita saber que hay un guardado en
/// vuelo para poner al día su huella con la respuesta.
#[derive(Debug)]
pub struct HideSlot<T> {
    armed: Option<T>,
    fired: Option<T>,
}

impl<T> Default for HideSlot<T> {
    fn default() -> Self {
        HideSlot { armed: None, fired: None }
    }
}

impl<T> HideSlot<T> {
    /// Deja preparado lo que habría que enviar (o `None` si no hay nada que guardar).
    pub fn arm(&mut self, request: Option<T>) {
        self.armed = request;
    }

    pub fn is_armed(&self) -> bool {
        self.armed.is_some()
    }

    /// Lo preparado ahora mismo, sin enviarlo.
    pub fn armed(&self) -> Option<&T> {
        self.armed.as_ref()
    }

    /// La página se oculta o se cierra: entrega lo preparado a `send` UNA vez y lo
    /// aparca. Una segunda llamada (`visibilitychange` y luego `pagehide`) no
    /// vuelve a enviar lo mismo.
    pub fn fire(&mut self, send: impl FnOnce(&T)) -> bool {
        match self.armed.take() {
            Some(request) => {
                send(&request);
                self.fired = Some(request);
                true
            }
            None => false,
        }
    }

    /// Lo que ya se envió y aún no se ha adoptado.
    pub fn take_fired(&mut self) -> Option<T> {
        self.fired.take()
    }
}

/// Decide cuándo hay que RECALCULAR la petición de emergencia (la que clona el
/// documento entero). `K` resume lo de la sesión que afecta a la petición.
///
/// Antes se recalculaba cada fotograma con la sesión «cambiada» (y casi siempre lo
/// está: el autoguardado la toma mutable): 60 copias del documento por segundo.
/// Ahora solo se recalcula si cambió la clave, el documento o la vista, o si lo
/// preparado ya salió (la maleta se llevó) y toca preparar otra.
#[derive(Debug)]
pub struct HideArming<K> {
    key: Option<K>,
    armed: bool,
}

impl<K> Default for HideArming<K> {
    fn default() -> Self {
        HideArming { key: None, armed: false }
    }
}

impl<K: PartialEq + Clone> HideArming<K> {
    /// ¿Hay que recalcular ahora? `slot_armed`: lo que hay preparado en este
    /// momento. `armed_is_current` solo se evalúa cuando lo único que avisa es el
    /// documento o la vista (un aviso espurio de Bevy): si lo preparado ya coincide,
    /// no se copia nada. Quien recalcule debe llamar luego a [`Self::record`].
    pub fn plan(
        &mut self,
        key: &K,
        doc_or_view_changed: bool,
        slot_armed: bool,
        armed_is_current: impl FnOnce() -> bool,
    ) -> bool {
        let key_changed = self.key.as_ref() != Some(key);
        let departed = self.armed && !slot_armed;
        if !(key_changed || departed || doc_or_view_changed) {
            return false;
        }
        if !key_changed && !departed && self.armed && armed_is_current() {
            return false;
        }
        self.key = Some(key.clone());
        true
    }

    /// Anota si el último recálculo dejó algo preparado.
    pub fn record(&mut self, armed: bool) {
        self.armed = armed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eventos(remote: bool, visible: bool) -> PageEvents {
        PageEvents { remote_change: remote, became_visible: visible }
    }

    // --- RefreshPolicy -------------------------------------------------------

    #[test]
    fn un_aviso_de_otra_pestana_refresca_la_lista_si_se_mira() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, false), 10_000, true));
    }

    #[test]
    fn sin_eventos_no_se_refresca() {
        let mut p = RefreshPolicy::new();
        assert!(!p.plan(PageEvents::default(), 10_000, true));
        assert!(!p.plan(PageEvents::default(), 99_000, true));
    }

    #[test]
    fn una_rafaga_de_avisos_se_funde_y_el_retenido_sale_despues() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, false), 1_000, true));
        assert!(!p.plan(eventos(true, false), 1_100, true), "dentro de la ventana");
        assert!(!p.plan(eventos(true, false), 1_200, true));
        assert!(!p.plan(PageEvents::default(), 1_000 + NOTICE_COALESCE_MS - 1, true));
        assert!(
            p.plan(PageEvents::default(), 1_000 + NOTICE_COALESCE_MS, true),
            "el aviso retenido sale al cerrarse la ventana"
        );
        assert!(!p.plan(PageEvents::default(), 5_000, true), "y solo una vez");
    }

    #[test]
    fn un_aviso_en_el_editor_no_se_arrastra_a_la_lista() {
        let mut p = RefreshPolicy::new();
        assert!(!p.plan(eventos(true, false), 1_000, false));
        // Al volver a la lista se carga sola: no hace falta un refresco extra.
        assert!(!p.plan(PageEvents::default(), 9_000, true));
    }

    #[test]
    fn recuperar_el_foco_refresca_si_pasaron_dos_segundos() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(false, true), 10_000, true), "nunca se había refrescado");
        assert!(!p.plan(eventos(false, true), 10_000 + FOCUS_REFRESH_MS - 1, true));
        assert!(p.plan(eventos(false, true), 10_000 + FOCUS_REFRESH_MS, true));
    }

    #[test]
    fn el_foco_en_el_editor_no_refresca_la_lista() {
        let mut p = RefreshPolicy::new();
        assert!(!p.plan(eventos(false, true), 10_000, false));
        // Y no cuenta como refresco: al volver a la lista, el siguiente foco sí.
        assert!(p.plan(eventos(false, true), 10_001, true));
    }

    #[test]
    fn un_refresco_por_aviso_cuenta_para_la_ventana_del_foco() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, false), 10_000, true));
        assert!(!p.plan(eventos(false, true), 10_500, true), "se acaba de refrescar");
    }

    #[test]
    fn aviso_y_foco_a_la_vez_dan_un_solo_refresco() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, true), 10_000, true));
        assert!(!p.plan(PageEvents::default(), 10_001, true));
    }

    #[test]
    fn un_reloj_que_retrocede_cuenta_como_toca() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(false, true), 50_000, true));
        assert!(p.plan(eventos(false, true), 10_000, true));
    }

    // --- HideSlot ------------------------------------------------------------

    #[test]
    fn sin_nada_preparado_no_se_envia() {
        let mut slot: HideSlot<u32> = HideSlot::default();
        let mut enviado = None;
        assert!(!slot.fire(|t| enviado = Some(*t)));
        assert_eq!(enviado, None);
        assert_eq!(slot.take_fired(), None);
    }

    #[test]
    fn lo_preparado_se_envia_una_vez_y_se_aparca() {
        let mut slot = HideSlot::default();
        slot.arm(Some(7u32));
        assert!(slot.is_armed());
        let mut enviado = Vec::new();
        assert!(slot.fire(|t| enviado.push(*t)));
        assert!(!slot.fire(|t| enviado.push(*t)), "pagehide tras visibilitychange: nada nuevo");
        assert_eq!(enviado, vec![7]);
        assert!(!slot.is_armed());
        assert_eq!(slot.take_fired(), Some(7));
        assert_eq!(slot.take_fired(), None, "se adopta una vez");
    }

    #[test]
    fn rearmar_sustituye_y_armar_con_nada_lo_vacia() {
        let mut slot = HideSlot::default();
        slot.arm(Some(1u32));
        slot.arm(Some(2));
        slot.arm(None); // el guardado normal se llevó los cambios
        let mut enviado = false;
        assert!(!slot.fire(|_| enviado = true));
        assert!(!enviado);
        slot.arm(Some(3));
        let mut v = 0;
        slot.fire(|t| v = *t);
        assert_eq!(v, 3);
    }

    #[test]
    fn se_puede_mirar_lo_preparado_sin_enviarlo() {
        let mut slot = HideSlot::default();
        assert_eq!(slot.armed(), None);
        slot.arm(Some(4u32));
        assert_eq!(slot.armed(), Some(&4));
        assert!(slot.is_armed(), "mirar no lo consume");
    }

    #[test]
    fn un_nuevo_ciclo_envia_de_nuevo() {
        let mut slot = HideSlot::default();
        slot.arm(Some(1u32));
        slot.fire(|_| {});
        slot.take_fired();
        slot.arm(Some(2));
        let mut v = 0;
        assert!(slot.fire(|t| v = *t));
        assert_eq!(v, 2);
    }

    // Los umbrales con su valor LITERAL: los tests de arriba los derivan de la
    // constante y no notarían que alguien la cambia (mutación L21b).
    #[test]
    fn los_umbrales_son_dos_segundos_y_trescientos_milisegundos() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(false, true), 10_000, true));
        assert!(!p.plan(eventos(false, true), 11_999, true));
        assert!(p.plan(eventos(false, true), 12_000, true));
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, false), 1_000, true));
        assert!(!p.plan(eventos(true, false), 1_299, true));
        assert!(p.plan(PageEvents::default(), 1_300, true));
    }

    #[test]
    fn dos_refrescos_en_el_mismo_milisegundo_no_se_repiten() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(false, true), 10_000, true));
        assert!(!p.plan(eventos(false, true), 10_000, true), "el reloj no retrocedió");
    }

    #[test]
    fn un_aviso_retenido_se_descarta_al_irse_al_editor() {
        let mut p = RefreshPolicy::new();
        assert!(p.plan(eventos(true, false), 1_000, true));
        assert!(!p.plan(eventos(true, false), 1_100, true), "retenido por la ventana");
        assert!(!p.plan(PageEvents::default(), 1_150, false), "en el editor no refresca");
        assert!(
            !p.plan(PageEvents::default(), 9_000, true),
            "al volver la lista se carga sola: el retenido ya no cuenta"
        );
    }

    // --- HideArming ----------------------------------------------------------

    /// Simula `n` fotogramas y cuenta cuántas veces habría que copiar el documento.
    fn recalculos(
        arming: &mut HideArming<u32>,
        key: u32,
        changed: bool,
        slot_armed: bool,
        frames: usize,
        outcome: bool,
    ) -> usize {
        let mut copies = 0;
        for _ in 0..frames {
            if arming.plan(&key, changed, slot_armed, || false) {
                copies += 1;
                arming.record(outcome);
            }
        }
        copies
    }

    #[test]
    fn sin_cambios_no_se_vuelve_a_copiar_el_documento() {
        let mut a = HideArming::default();
        assert_eq!(recalculos(&mut a, 1, false, false, 1, true), 1, "la primera vez prepara");
        assert_eq!(
            recalculos(&mut a, 1, false, true, 600, true),
            0,
            "10 s a 60 fps: ninguna copia"
        );
    }

    #[test]
    fn un_cambio_del_documento_recalcula_con_el_documento_nuevo() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        assert_eq!(recalculos(&mut a, 1, true, true, 1, true), 1);
        assert_eq!(recalculos(&mut a, 1, false, true, 30, true), 0, "y vuelve a quedarse quieto");
    }

    #[test]
    fn un_aviso_espurio_con_lo_preparado_al_dia_no_copia() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        assert!(!a.plan(&1, true, true, || true), "Bevy avisa, pero el documento es el mismo");
        assert!(a.plan(&1, true, true, || false), "avisa y de verdad cambió");
    }

    #[test]
    fn un_cambio_de_clave_recalcula_aunque_lo_preparado_parezca_al_dia() {
        // Un guardado en vuelo cambia la clave y exige DESARMAR, aunque el documento
        // preparado siga siendo el de pantalla.
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        assert!(a.plan(&2, true, true, || true));
    }

    #[test]
    fn sin_nada_preparado_un_cambio_del_documento_siempre_recalcula() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, false);
        assert!(a.plan(&1, true, false, || true), "no hay maleta que comparar");
    }

    #[test]
    fn tras_guardar_sin_cambios_se_desarma() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        // El guardado confirmado cambia la clave (huella, en vuelo): se recalcula y
        // `hide_save` devuelve None, que se anota como «nada preparado».
        assert_eq!(recalculos(&mut a, 2, false, true, 1, false), 1);
        assert_eq!(recalculos(&mut a, 2, false, false, 120, false), 0, "ya sin nada: quieto");
    }

    #[test]
    fn un_cambio_de_clave_recalcula() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        assert_eq!(recalculos(&mut a, 7, false, true, 1, true), 1);
    }

    #[test]
    fn si_lo_preparado_salio_se_vuelve_a_preparar() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, true);
        // La maleta se envió (el slot ya no está armado) y la clave no cambió.
        assert_eq!(recalculos(&mut a, 1, false, false, 1, true), 1);
    }

    #[test]
    fn sin_nada_preparado_y_sin_cambios_no_recalcula_en_bucle() {
        let mut a = HideArming::default();
        recalculos(&mut a, 1, false, false, 1, false);
        assert_eq!(recalculos(&mut a, 1, false, false, 300, false), 0);
    }
}
