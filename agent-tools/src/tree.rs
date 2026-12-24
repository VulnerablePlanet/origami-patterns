//! El esqueleto de una figura a partir de DÓNDE está cada articulación en una imagen. No calcula
//! el patrón: el usuario lo corrige antes en la pestaña Árbol.

use std::collections::HashMap;

use editor_core::document::EditorDocument;
use editor_core::tree_sketch::{SketchStatus, TreeSketch};
use nalgebra::Point2;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::compute::MAX_TREE_NODES;
use crate::error::ToolError;

/// Las coordenadas de la imagen van de 0 a esto en cada lado: a los modelos se les da mejor que
/// los píxeles, y no hace falta que sepan el tamaño.
const SPAN: f64 = 1000.0;
/// Lado mayor de la imagen en el árbol, si el usuario no la ha puesto ya en el lienzo.
pub const DEFAULT_SIDE: f64 = 12.0;
/// Un hueso más corto que esto (en tanto por uno del lado mayor) es un despiste.
const SHORTEST: f64 = 0.01;
/// Lo que una articulación puede apartarse del eje y seguir siendo del eje.
const NEAR_AXIS: f64 = 0.04;

/// Dónde está la imagen en el lienzo del árbol, en sus unidades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PictureFrame {
    pub center: [f64; 2],
    /// Ancho y alto.
    pub size: [f64; 2],
}

impl PictureFrame {
    pub fn new(center: [f64; 2], side: f64, aspect: f64) -> PictureFrame {
        let size = if aspect >= 1.0 { [side, side / aspect] } else { [side * aspect, side] };
        PictureFrame { center, size }
    }

    /// De la imagen (0 a 1000, la `y` hacia abajo) al árbol (la `y` hacia arriba).
    fn place(&self, x: f64, y: f64) -> Point2<f64> {
        Point2::new(
            self.center[0] + (x / SPAN - 0.5) * self.size[0],
            self.center[1] + (0.5 - y / SPAN) * self.size[1],
        )
    }
}

/// One joint or tip of the skeleton, located on the picture.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct JointSpec {
    /// Unique name, e.g. "left ear tip".
    pub name: String,
    /// The joint it is attached to; must come earlier in the list. Omit it only for the first
    /// joint, the centre of the body.
    pub from: Option<String>,
    /// 0 = left edge of the picture, 1000 = right edge.
    pub x: Option<f64>,
    /// 0 = top edge of the picture, 1000 = bottom edge.
    pub y: Option<f64>,
    /// Makes this joint the exact left-right mirror image of an earlier one. Give only name and
    /// mirror_of. Use it for figures seen from the front or from above.
    pub mirror_of: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct SkeletonRequest {
    /// First the centre of the body, then every other joint after the one it is attached to.
    pub joints: Vec<JointSpec>,
    /// Width divided by height of the picture. Ignored when the user has the picture on the
    /// canvas (see session.tree_picture in get_document).
    pub picture_aspect: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkeletonSummary {
    pub tips: usize,
    pub bones: Vec<Bone>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bone {
    pub name: String,
    pub length: f64,
}

/// El documento con ese esqueleto en vez del que hubiera. Los pliegues no se tocan.
pub fn draw_tree(
    doc: &EditorDocument,
    req: &SkeletonRequest,
    picture: Option<PictureFrame>,
) -> Result<(EditorDocument, SkeletonSummary), ToolError> {
    let frame = match (picture, req.picture_aspect.unwrap_or(1.0)) {
        (Some(frame), _) => frame,
        (None, a) if (0.05..=20.0).contains(&a) => PictureFrame::new([0.0; 2], DEFAULT_SIDE, a),
        _ => return Err(ToolError::invalid("picture_aspect debe estar entre 0,05 y 20")),
    };
    let joints = read(&req.joints, &frame)?;
    let side = frame.size[0].max(frame.size[1]);
    let mut sketch = TreeSketch::new();
    for joint in &joints {
        sketch.add_node(joint.at);
    }
    let mut bones = Vec::new();
    for (i, (spec, joint)) in req.joints.iter().zip(&joints).enumerate().skip(1) {
        let length = (joint.at - joints[joint.from].at).norm();
        if length < SHORTEST * side {
            let base = &req.joints[joint.from].name;
            return Err(ToolError::invalid(format!(
                "«{}» cae encima de «{base}»: sepáralas o quita una",
                spec.name
            )));
        }
        sketch.connect(joint.from, i).map_err(|e| ToolError::invalid(e.to_string()))?;
        bones.push(Bone { name: spec.name.clone(), length: (100.0 * length).round() / 100.0 });
    }
    let SketchStatus::Ready { leaves } = sketch.status() else {
        return Err(ToolError::invalid("hacen falta el cuerpo y al menos otra articulación"));
    };
    let mut next = doc.clone();
    next.set_tree(sketch);
    Ok((next, SkeletonSummary { tips: leaves, bones }))
}

struct Joint {
    from: usize,
    at: Point2<f64>,
    twin: Option<usize>,
}

fn read(specs: &[JointSpec], frame: &PictureFrame) -> Result<Vec<Joint>, ToolError> {
    if specs.len() > MAX_TREE_NODES {
        return Err(ToolError::invalid(format!("una figura admite hasta {MAX_TREE_NODES} nodos")));
    }
    let mut named: HashMap<&str, usize> = HashMap::new();
    let mut joints: Vec<Joint> = Vec::new();
    for (i, spec) in specs.iter().enumerate() {
        let name = &spec.name;
        let wrong = |why: String| ToolError::invalid(format!("«{name}»: {why}"));
        let earlier = |other: &str| {
            named
                .get(other)
                .copied()
                .ok_or_else(|| wrong(format!("«{other}» no está antes en la lista")))
        };
        let joint = if let Some(other) = &spec.mirror_of {
            let k = earlier(other)?;
            if k == 0 || joints[k].twin.is_some() {
                return Err(wrong(format!("«{other}» no admite otra pareja")));
            }
            if spec.x.is_some() || spec.y.is_some() || spec.from.is_some() {
                return Err(wrong("con mirror_of sobran from, x e y".into()));
            }
            joints[k].twin = Some(i);
            Joint { from: joints[k].from, at: joints[k].at, twin: Some(k) }
        } else {
            let from = match &spec.from {
                Some(other) => earlier(other)?,
                None if i == 0 => 0,
                None => return Err(wrong("falta from; solo la primera no lo lleva".into())),
            };
            let (Some(x), Some(y)) = (spec.x, spec.y) else {
                return Err(wrong("faltan x e y".into()));
            };
            if ![x, y].iter().all(|v| (0.0..=SPAN).contains(v)) {
                return Err(wrong("x e y van de 0 a 1000".into()));
            }
            Joint { from, at: frame.place(x, y), twin: None }
        };
        if named.insert(name, i).is_some() {
            return Err(wrong("está repetida: cada una necesita su nombre".into()));
        }
        joints.push(joint);
    }
    if joints.iter().any(|j| j.twin.is_some()) {
        straighten(&mut joints, frame);
    }
    Ok(joints)
}

/// Con parejas, el eje pasa por el cuerpo: lo que no tiene pareja y está casi en él, o sostiene
/// una pareja, va justo encima; y cada reflejo, en su sitio exacto y colgado de la pareja de su
/// base. Así la figura es simétrica de verdad y el patrón puede serlo.
fn straighten(joints: &mut [Joint], frame: &PictureFrame) {
    let axis = joints[0].at.x;
    for i in 0..joints.len() {
        if joints[i].twin.is_some_and(|k| k < i) {
            let base = joints[i].from;
            joints[i].from = joints[base].twin.unwrap_or(base);
        }
    }
    let holds: Vec<usize> = joints.iter().filter(|j| j.twin.is_some()).map(|j| j.from).collect();
    for (i, j) in joints.iter_mut().enumerate() {
        let near = (j.at.x - axis).abs() <= NEAR_AXIS * frame.size[0];
        if j.twin.is_none() && (near || holds.contains(&i)) {
            j.at.x = axis;
        }
    }
    for i in 0..joints.len() {
        if let Some(k) = joints[i].twin.filter(|&k| k < i) {
            joints[i].at = Point2::new(2.0 * axis - joints[k].at.x, joints[k].at.y);
        }
    }
}
