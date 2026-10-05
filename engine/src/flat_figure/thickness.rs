//! Grosor de la figura final (2B.2).
//!
//! # Qué longitud `l` alimenta `contact_thickness_for`
//!
//! La figura y el contacto de la física tienen que compartir grosor (decisión #2347-3: «ε = el
//! grosor del contacto, para que figura y contacto coincidan»). La física no mide el papel por
//! su lado mayor: su longitud característica es la BARRA MEDIA de su modelo (la triangulación
//! en abanico de cada cara: perímetro y diagonales), y es la que pasa a
//! `contact_thickness_for` (`PhysicsSession::from_pattern`). El doc de `contact_thickness_for`
//! dice lo mismo: «papel cuya barra media mide `l`».
//!
//! F2-A usó el lado mayor del papel, que coincide con la barra media solo por casualidad: un
//! patrón muy subdividido (Bookman, GenericMan16: aristas mucho más cortas que el papel) da una
//! barra media varias veces menor, y el ancla de F4 pediría a la física separar las capas a un
//! grosor distinto del que la propia física usa. Se adopta la barra media, calculada con el
//! estado de reposo de la física (`PhysicsState::rest_from_pattern`, solo lectura: la física no
//! cambia), de modo que el grosor de la figura es EXACTAMENTE el de una sesión de física sobre
//! el mismo patrón.
//!
//! Si el modelo de la física no se puede construir (una cara degenerada) o no tiene barras, se
//! recurre al lado mayor del papel; y sin vértices, al papel canónico que `contact_thickness_for`
//! ya sabe tratar. Nunca pánico ni un grosor no finito.

use crate::cp::CreasePattern;
use crate::physics::{contact_thickness_for, PhysicsParams, PhysicsState};

/// Grosor del papel de la figura: `contact_thickness_for(barra media)`.
pub fn paper_thickness(cp: &CreasePattern) -> f64 {
    if let Ok(state) = PhysicsState::rest_from_pattern(cp, &PhysicsParams::default()) {
        if !state.bars.is_empty() {
            let sum: f64 = state.bars.iter().map(|b| b.rest_length).sum();
            let mean = sum / state.bars.len() as f64;
            if mean.is_finite() && mean > 0.0 {
                return contact_thickness_for(mean);
            }
        }
    }
    contact_thickness_for(longest_side(cp))
}

/// Lado mayor de la caja del papel (0 si no hay vértices finitos).
fn longest_side(cp: &CreasePattern) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for v in &cp.vertices {
        let p = [v.position.x, v.position.y];
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let side = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if side.is_finite() {
        side
    } else {
        0.0
    }
}
