//! La figura vista por sus dos caras (`figure_protocol::sides`).

use engine::cp::CreasePattern;
use engine::planar::{planarize, Segment};
use figure_protocol::sides::{sides, Sides};
use figure_protocol::{run_job, FigureMesh, FigureRequest, FigureVerdict, PROTOCOL};

fn mesh_of(segments: &[Segment]) -> FigureMesh {
    let cp: CreasePattern = planarize(4.0, segments).unwrap();
    let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, thickness: None, work_cap: None };
    match run_job(&req, |_, _| {}, || true).unwrap().verdict {
        FigureVerdict::Figure(m) => *m,
        other => panic!("{other:?}"),
    }
}

/// Área vista por `(anverso, reverso)`.
fn areas(mesh: &FigureMesh, view: &figure_protocol::sides::SideView) -> (f64, f64) {
    view.patches.iter().fold((0.0, 0.0), |(front, back), p| {
        let [a, b, c] = p.points.map(|i| mesh.points[i as usize]);
        let area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0;
        if p.back {
            (front, back + area)
        } else {
            (front + area, back)
        }
    })
}

fn close(a: (f64, f64), b: (f64, f64)) {
    assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} frente a {b:?}");
}

/// GARANTIZA: un valle esconde el anverso por los dos lados y un monte lo deja fuera por los dos.
#[test]
fn doblar_por_la_mitad_ensena_una_sola_cara_del_papel() {
    let valley = mesh_of(&[Segment::valley((2.0, 0.0), (2.0, 4.0))]);
    let Sides { front, rear, most_layers, .. } = sides(&valley);
    close(areas(&valley, &front), (0.0, 8.0));
    close(areas(&valley, &rear), (0.0, 8.0));
    assert_eq!(most_layers, 2);
    let mountain = mesh_of(&[Segment::mountain((2.0, 0.0), (2.0, 4.0))]);
    let s = sides(&mountain);
    close(areas(&mountain, &s.front), (8.0, 0.0));
    close(areas(&mountain, &s.rear), (8.0, 0.0));
}

/// GARANTIZA: una solapa de 1 (de 4) asoma por UN lado y por el otro no se ve; las líneas son las
/// del contorno y el borde de la solapa, sin las de la triangulación.
#[test]
fn una_solapa_asoma_solo_por_su_lado() {
    let mesh = mesh_of(&[Segment::valley((3.0, 0.0), (3.0, 4.0))]);
    let s = sides(&mesh);
    // de frente, el papel y encima la solapa (su reverso); por detrás, la hoja entera del revés
    close(areas(&mesh, &s.front), (8.0, 4.0));
    close(areas(&mesh, &s.rear), (0.0, 12.0));
    let length = |view: &figure_protocol::sides::SideView| -> f64 {
        let p = |i: u32| mesh.points[i as usize];
        view.lines.iter().map(|&[a, b]| (p(a)[0] - p(b)[0]).hypot(p(a)[1] - p(b)[1])).sum()
    };
    // contorno 3x4 = 14; por el lado de la solapa, además, su borde de 4
    let lengths = [length(&s.front), length(&s.rear)];
    assert!((lengths[0] - 18.0).abs() < 1e-9 && (lengths[1] - 14.0).abs() < 1e-9, "{lengths:?}");
}
