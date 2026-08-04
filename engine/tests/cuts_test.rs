//! Tests de la Fase 6.2: cortes kirigami como cirugía topológica en
//! `planar::apply_cuts` + defensas de `bar_hinge` + integración con
//! `validate_crease_pattern`.
//!
//! El modelo (ADR-0003): un corte es una frontera LIBRE — el papel se separa.
//! La cirugía duplica los vértices a lo largo del corte (una copia por
//! componente de caras alrededor de cada vértice) y emite DOS labios `Cut`
//! (uno por cara), de modo que el solver de aguas abajo no necesita ningún
//! caso especial: los vértices del corte son de frontera (sin cierre de
//! lazos) y cada labio tiene una sola cara (el BFS de reconstrucción no
//! cruza el corte).

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig, RigidFoldError};
use engine::cp::CreaseAssignment;
use engine::planar::{planarize, PlanarError, Segment, SegmentAssignment};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};

fn cut(p1: (f64, f64), p2: (f64, f64)) -> Segment {
    Segment { p1, p2, assignment: SegmentAssignment::Cut }
}

/// Fixture "libro con ranura": papel [0,2]², montaña vertical x=1 completa y
/// corte horizontal desde el borde izquierdo (0,1) hasta la montaña (1,1).
/// Es el corte kirigami mínimo con física interesante: separa la mitad
/// izquierda en dos solapas independientes.
fn slit_book() -> Vec<Segment> {
    vec![
        Segment::mountain((1.0, 0.0), (1.0, 2.0)),
        cut((0.0, 1.0), (1.0, 1.0)),
    ]
}

/// GARANTIZA la cirugía en el fixture libro-ranura: la boca del corte en el
/// borde se DUPLICA (el papel se abre ahí), la punta sobre la montaña se
/// COMPARTE (el papel sigue unido alrededor de la punta), cada labio es una
/// crease `Cut` con UNA sola cara adyacente, y todos los vértices del corte
/// son de frontera.
#[test]
fn slit_surgery_duplicates_mouth_and_shares_tip() {
    let cp = planarize(2.0, &slit_book()).expect("el libro con ranura planariza");

    // 3 caras: solapa izquierda-arriba, izquierda-abajo, y la hoja derecha.
    assert_eq!(cp.faces.len(), 3);

    // Dos labios Cut, cada uno con exactamente UNA cara adyacente.
    let lips: Vec<usize> = cp
        .creases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.assignment == CreaseAssignment::Cut)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(lips.len(), 2, "un corte = dos labios");
    for &li in &lips {
        let c = &cp.creases[li];
        let adjacent = cp
            .faces
            .iter()
            .filter(|f| f.vertices.contains(&c.v0) && f.vertices.contains(&c.v1))
            .count();
        assert_eq!(adjacent, 1, "cada labio pertenece a UNA cara (frontera libre)");
        assert!(cp.vertices[c.v0].is_boundary && cp.vertices[c.v1].is_boundary);
    }
    // Los dos labios NO comparten los dos extremos (la boca está duplicada)…
    let (a, b) = (&cp.creases[lips[0]], &cp.creases[lips[1]]);
    assert_ne!((a.v0, a.v1), (b.v0, b.v1));
    // …pero sí la posición geométrica: son coincidentes en el papel plano.
    let pos = |v: usize| (cp.vertices[v].position.x, cp.vertices[v].position.y);
    let mut ga = [pos(a.v0), pos(a.v1)];
    let mut gb = [pos(b.v0), pos(b.v1)];
    ga.sort_by(|p, q| p.partial_cmp(q).unwrap());
    gb.sort_by(|p, q| p.partial_cmp(q).unwrap());
    assert_eq!(ga, gb, "labios geométricamente coincidentes en plano");

    // Boca duplicada: DOS vértices en (0,1). Punta compartida: UNO en (1,1).
    let at = |x: f64, y: f64| {
        cp.vertices
            .iter()
            .filter(|v| (v.position.x - x).abs() < 1e-12 && (v.position.y - y).abs() < 1e-12)
            .count()
    };
    assert_eq!(at(0.0, 1.0), 2, "la boca del corte se abre: vértice duplicado");
    assert_eq!(at(1.0, 1.0), 1, "la punta del corte se comparte: el papel sigue unido");
}

/// GARANTIZA la física honesta del corte: las dos solapas izquierdas quedan
/// con bisagras INDEPENDIENTES (2 GDL) y `bar_hinge_solve` LO DICE — no
/// presenta su trayectoria como si fuera la única que existe.
///
/// Antes esto se comprobaba exigiendo el error `NotSingleDof`, porque el solver
/// se negaba a plegar nada que no fuera 1-GDL. Desde que sabe conducir varios
/// (`multi_dof_trajectory`) devuelve un recorrido válido y el número de grados
/// de libertad en el mismo sitio de siempre. La garantía no cambia: lo que
/// importa es que el 2 se DIGA, no que se devuelva envuelto en un error.
///
/// Quien decide qué hacer con ese 2 es cada llamador: `validate_crease_pattern`
/// lo trata como fallo duro —un patrón con varios GDL no tiene «una» forma
/// plegada— y el visor lo usa para elegir camino.
#[test]
fn slit_book_has_two_dof_and_the_solver_says_so() {
    let cp = planarize(2.0, &slit_book()).expect("planariza");
    let t = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect("el solver ya sabe conducir mecanismos de varios grados de libertad");
    assert_eq!(t.dof, 2, "dos solapas independientes = 2 GDL");
    assert!(t.frames.len() > 1, "y devuelve un recorrido de verdad");
}

/// GARANTIZA la integración con el pipeline completo: el CP con corte pasa
/// Kawasaki (los vértices del corte son frontera y no se evalúan) pero
/// `rigid_foldability` FALLA (2 GDL) y el patrón NO es válido — el corte
/// jamás llega al visor 3D con una trayectoria mentirosa.
#[test]
fn validation_pipeline_reports_cut_pattern_honestly() {
    let cp = planarize(2.0, &slit_book()).expect("planariza");
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_eq!(report.kawasaki, StageStatus::Passed, "el corte no inventa vértices interiores");
    assert_eq!(report.rigid_foldability, StageStatus::Failed);
    assert!(!report.is_valid);
}

/// GARANTIZA que un corte NO rompe un patrón que sigue siendo 1-GDL: el
/// libro simple (montaña x=1) con un corte que NO añade solapas — corte a lo
/// largo del borde de la montaña no existe, así que aquí el criterio es el
/// inverso: el libro SIN corte resuelve 1-GDL (control del fixture).
#[test]
fn control_book_without_cut_is_single_dof() {
    let cp = planarize(2.0, &[Segment::mountain((1.0, 0.0), (1.0, 2.0))]).expect("planariza");
    let trajectory = bar_hinge_solve(&cp, &BarHingeConfig::default()).expect("el libro es 1-GDL");
    assert_eq!(trajectory.dof, 1);
}

/// GARANTIZA la frontera de tipo `CutDisconnectsPaper`: un corte de borde a
/// borde parte el papel en dos piezas y se rechaza con el error tipado, no
/// con una pieza flotando en silencio.
#[test]
fn border_to_border_cut_disconnects_and_is_typed() {
    let segments = [cut((0.0, 1.0), (2.0, 1.0))];
    match planarize(2.0, &segments) {
        Err(PlanarError::CutDisconnectsPaper) => {}
        other => panic!("se esperaba CutDisconnectsPaper, salió {other:?}"),
    }
}

/// GARANTIZA la frontera de tipo `CutTooShort`: un corte de UN solo tramo
/// entre dos uniones interiores (ambos extremos sin duplicar) actuaría como
/// bisagra libre, no como corte — error explicable con la posición.
#[test]
fn single_edge_interior_cut_is_too_short() {
    // Dos montañas verticales x=0.5 y x=1.5 y un corte de una arista entre
    // sus cruces con y=1: ambos extremos del corte quedan anclados en
    // uniones (grado ≥ 3) y ninguno se duplica.
    let segments = [
        Segment::mountain((0.5, 0.0), (0.5, 2.0)),
        Segment::mountain((1.5, 0.0), (1.5, 2.0)),
        Segment::valley((0.0, 1.0), (0.5, 1.0)),
        cut((0.5, 1.0), (1.5, 1.0)),
        Segment::valley((1.5, 1.0), (2.0, 1.0)),
    ];
    match planarize(2.0, &segments) {
        Err(PlanarError::CutTooShort { x, y }) => {
            assert!((x - 1.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
        }
        other => panic!("se esperaba CutTooShort, salió {other:?}"),
    }
}

/// GARANTIZA: un corte colgante (extremo en papel virgen) sigue rechazándose
/// con `DanglingCrease` — la regla existente ES la correcta también para
/// cortes (una punta libre en papel liso crea caras no simples; soporte
/// futuro documentado en el ADR).
#[test]
fn dangling_cut_is_rejected_like_any_dangling_stroke() {
    let segments = [cut((0.0, 1.0), (0.7, 1.0))];
    assert!(matches!(
        planarize(2.0, &segments),
        Err(PlanarError::DanglingCrease { .. })
    ));
}

/// GARANTIZA el determinismo de la cirugía: permutar la entrada produce el
/// MISMO CreasePattern (mismos vértices, creases y caras, bit a bit).
#[test]
fn cut_surgery_is_deterministic_under_permutation() {
    let a = planarize(2.0, &slit_book()).expect("planariza");
    let mut permuted = slit_book();
    permuted.reverse();
    let b = planarize(2.0, &permuted).expect("planariza permutado");
    assert_eq!(a.vertices.len(), b.vertices.len());
    assert_eq!(a.faces.len(), b.faces.len());
    for (ca, cb) in a.creases.iter().zip(&b.creases) {
        assert_eq!((ca.v0, ca.v1, ca.assignment), (cb.v0, cb.v1, cb.assignment));
    }
    for (va, vb) in a.vertices.iter().zip(&b.vertices) {
        assert_eq!(va.position.x.to_bits(), vb.position.x.to_bits());
        assert_eq!(va.position.y.to_bits(), vb.position.y.to_bits());
        assert_eq!(va.is_boundary, vb.is_boundary);
    }
}

/// GARANTIZA la defensa de `bar_hinge` ante CPs externos sin cirugía: un
/// corte con vértice interior (JSON a mano) se rechaza tipado, nunca actúa
/// como conector rígido silencioso.
#[test]
fn bar_hinge_rejects_unsurged_external_cut() {
    let json = r#"{
        "vertices": [
            {"position": [0.0, 0.0], "is_boundary": true},
            {"position": [2.0, 0.0], "is_boundary": true},
            {"position": [2.0, 2.0], "is_boundary": true},
            {"position": [0.0, 2.0], "is_boundary": true},
            {"position": [1.0, 1.0], "is_boundary": false}
        ],
        "creases": [
            {"v0": 0, "v1": 1, "assignment": "Border"},
            {"v0": 1, "v1": 2, "assignment": "Border"},
            {"v0": 2, "v1": 3, "assignment": "Border"},
            {"v0": 3, "v1": 0, "assignment": "Border"},
            {"v0": 0, "v1": 4, "assignment": "Cut"},
            {"v0": 4, "v1": 2, "assignment": "Mountain"}
        ],
        "faces": [
            {"vertices": [0, 1, 2, 4]},
            {"vertices": [0, 4, 2, 3]}
        ]
    }"#;
    let cp = engine::cp::CreasePattern::from_json_str(json).expect("estructura válida");
    match bar_hinge_solve(&cp, &BarHingeConfig::default()) {
        Err(RigidFoldError::CutAtInteriorVertex { crease }) => assert_eq!(crease, 4),
        other => panic!("se esperaba CutAtInteriorVertex, salió {other:?}"),
    }
}
