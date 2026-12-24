//! AGARRAR EL PAPEL en la vista 3D: qué se mueve cuando el ratón arrastra.
//!
//! El giro y el paneo se miden sobre el papel QUE SE VE (los triángulos de su malla en este
//! instante: modelo rígido, física o pista), no sobre la caja que lo envolvía al cargarlo. Al
//! plegarse, el papel se encoge y se va hacia su cara fija: un pivote antiguo quedaba en el aire y
//! el papel giraba como metido en una caja invisible.
//!
//! Puro: sin ECS ni ventana.

use bevy::math::Vec3;
use bevy::mesh::{Indices, Mesh, VertexAttributeValues};

use crate::picking::{moller_trumbore, PickRay};

/// Tope del giro por píxel: una figura diminuta en pantalla no debe girar a saltos.
const MAX_RADIANS_PER_PX: f32 = 0.012;
/// Suelo: con mucho aumento se sigue pudiendo dar la vuelta al papel sin cien arrastres.
const MIN_RADIANS_PER_PX: f32 = 0.0015;

/// Los triángulos del papel visible.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaperShape {
    triangles: Vec<[Vec3; 3]>,
}

impl PaperShape {
    pub fn new(triangles: Vec<[Vec3; 3]>) -> Self {
        PaperShape { triangles }
    }

    /// Los de la malla tal como está ahora mismo.
    pub fn of_mesh(mesh: &Mesh) -> Self {
        let Some(VertexAttributeValues::Float32x3(points)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return PaperShape::default();
        };
        let at = |i: usize| points.get(i).map(|p| Vec3::from_array(*p));
        let index: Vec<usize> = match mesh.indices() {
            Some(Indices::U32(v)) => v.iter().map(|&i| i as usize).collect(),
            Some(Indices::U16(v)) => v.iter().map(|&i| i as usize).collect(),
            None => (0..points.len()).collect(),
        };
        let triangles =
            index.chunks_exact(3).filter_map(|t| Some([at(t[0])?, at(t[1])?, at(t[2])?])).collect();
        PaperShape { triangles }
    }

    /// Centro de masa del papel (cada triángulo pesa su área) y distancia a su punto más lejano.
    /// `None` sin papel.
    pub fn center_and_radius(&self) -> Option<(Vec3, f32)> {
        let (mut sum, mut area) = (Vec3::ZERO, 0.0);
        for [a, b, c] in &self.triangles {
            let weight = (*b - *a).cross(*c - *a).length();
            sum += (*a + *b + *c) / 3.0 * weight;
            area += weight;
        }
        if area <= f32::EPSILON {
            return None;
        }
        let center = sum / area;
        let far = self.triangles.iter().flatten().map(|p| p.distance(center)).fold(0.0, f32::max);
        Some((center, far))
    }

    /// Sus puntos (repetidos en cada triángulo que los usa).
    pub fn points(&self) -> Vec<Vec3> {
        self.triangles.iter().flatten().copied().collect()
    }

    /// Dónde toca el rayo el papel, si lo toca.
    pub fn hit(&self, ray: &PickRay) -> Option<Vec3> {
        self.triangles
            .iter()
            .filter_map(|[a, b, c]| moller_trumbore(ray, *a, *b, *c))
            .map(|hit| hit.t)
            .min_by(f32::total_cmp)
            .map(|t| ray.origin + ray.dir * t)
    }
}

/// Lo que se agarró al pulsar. Se fija al empezar el arrastre: si el papel sigue plegándose
/// mientras se gira, el pivote no baila.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grab {
    /// Centro del papel: el giro no lo mueve de su sitio en la pantalla.
    pub center: Vec3,
    /// Del centro a su punto más lejano.
    pub radius: f32,
    /// El punto del papel bajo el cursor (o el centro, si se pulsó fuera).
    pub point: Vec3,
}

impl Grab {
    pub fn new(shape: &PaperShape, ray: Option<&PickRay>) -> Option<Grab> {
        let (center, radius) = shape.center_and_radius()?;
        let point = ray.and_then(|r| shape.hit(r)).unwrap_or(center);
        Some(Grab { center, radius, point })
    }

    /// Radianes por píxel: cruzar la figura de lado a lado le da MEDIA VUELTA, sea grande o
    /// pequeña, plana o plegada. `world_per_px` es lo que mide un píxel a la altura del centro.
    pub fn radians_per_px(&self, world_per_px: f32) -> f32 {
        let across_px = 2.0 * self.radius / world_per_px.max(f32::MIN_POSITIVE);
        (std::f32::consts::PI / across_px.max(1.0)).clamp(MIN_RADIANS_PER_PX, MAX_RADIANS_PER_PX)
    }
}

/// Vuelca posiciones y normales en la malla del papel, y quita las coordenadas de textura que
/// dejara otro dueño con otro número de vértices: Bevy recorta la malla al atributo más corto, y
/// se perdía papel.
pub fn write_paper(
    mesh: &mut Mesh,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
) {
    if mesh.attribute(Mesh::ATTRIBUTE_UV_0).is_some_and(|uv| uv.len() != positions.len()) {
        mesh.remove_attribute(Mesh::ATTRIBUTE_UV_0);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_indices(Indices::U32(indices));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;

    fn quad(min: Vec3, side: f32) -> Vec<[Vec3; 3]> {
        let [a, b, c, d] =
            [min, min + Vec3::X * side, min + Vec3::new(side, 0.0, side), min + Vec3::Z * side];
        vec![[a, b, c], [a, c, d]]
    }

    /// GARANTIZA: el centro es el del PAPEL, no el de la caja que lo envuelve. Con casi todo el
    /// papel en un lado y una punta larga hacia el otro, los dos no coinciden.
    #[test]
    fn the_center_is_where_the_paper_is_not_the_middle_of_its_box() {
        let mut t = quad(Vec3::ZERO, 1.0);
        t.push([Vec3::new(1.0, 0.0, 0.0), Vec3::new(9.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.05)]);
        let (center, radius) = PaperShape::new(t).center_and_radius().unwrap();
        assert!(center.x < 1.6, "el centro sigue junto al grueso del papel: {center}");
        assert!((radius - center.distance(Vec3::new(9.0, 0.0, 0.0))).abs() < 1e-4);
        assert_eq!(PaperShape::default().center_and_radius(), None);
    }

    #[test]
    fn it_grabs_the_paper_under_the_cursor_or_its_center() {
        let shape = PaperShape::new(quad(Vec3::ZERO, 2.0));
        let down = |x, z| PickRay { origin: Vec3::new(x, 5.0, z), dir: Vec3::NEG_Y };
        let on = Grab::new(&shape, Some(&down(0.5, 1.5))).unwrap();
        assert!(on.point.distance(Vec3::new(0.5, 0.0, 1.5)) < 1e-5);
        let off = Grab::new(&shape, Some(&down(7.0, 7.0))).unwrap();
        assert_eq!(off.point, off.center);
    }

    /// GARANTIZA: cruzar la figura la gira media vuelta, midan lo que midan figura y zoom, sin
    /// pasarse de los topes.
    #[test]
    fn dragging_across_the_figure_turns_it_half_way() {
        for (radius, world_per_px) in [(1.0, 0.004), (7.0, 0.02), (0.3, 0.002)] {
            let grab = Grab { center: Vec3::ZERO, radius, point: Vec3::ZERO };
            let across = 2.0 * radius / world_per_px;
            let turned = grab.radians_per_px(world_per_px) * across;
            assert!((turned - std::f32::consts::PI).abs() < 1e-3, "{turned}");
        }
        let dot = Grab { center: Vec3::ZERO, radius: 1e-6, point: Vec3::ZERO };
        assert_eq!(dot.radians_per_px(0.01), MAX_RADIANS_PER_PX);
    }

    /// GARANTIZA: cambiar de dueño la malla no deja coordenadas de textura de otro tamaño, que
    /// harían a Bevy recortar el papel.
    #[test]
    fn stale_texture_coordinates_never_cut_the_paper() {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0_f32, 0.0]; 3]);
        write_paper(&mut mesh, vec![[0.0; 3]; 6], vec![[0.0; 3]; 6], (0..6).collect());
        assert!(mesh.attribute(Mesh::ATTRIBUTE_UV_0).is_none());
        assert_eq!(mesh.count_vertices(), 6);
        assert_eq!(PaperShape::of_mesh(&mesh).triangles.len(), 2);
    }
}
