//! Tests de las variables y restricciones de `engine::flat_layers` (lote F1-B, tareas
//! 1B.1-1B.4): variables por par de caras solapadas, tablas de tuplas válidas en base 3,
//! restricciones taco-taco / taco-tortilla / tortilla-tortilla en arrays planos con CSR y
//! transitividad al vuelo.
//!
//! Las cifras de Flat-Folder sobre patrones generados (waterbomb 5 = 4950 / 3230 / 161700…)
//! viven en `formats/tests/flat_layers_oracle_test.rs`, donde existen los generadores.

use engine::box_pleating::{accordion_strip, pleat_clause, pleat_crossover, pleat_split};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::flat_frame;
use engine::flat_layers::constraints::{
    build_constraints, constraint_pairs, count_transitivity, for_each_transitivity, table,
    taco_tortilla_components, ConstraintCounts, ConstraintType, Implied, TransitivityScratch,
    CONSTRAINT_TYPES,
};
use engine::flat_layers::math::{pair_key, unpair_key};
use engine::flat_layers::variables::{check_overlap, variable_index, variables_of};
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph};
use nalgebra::Point2;
use std::collections::BTreeSet;

use ConstraintType::{TacoTaco, TacoTortilla, TortillaTortilla, Transitivity};
use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

/// Cuadrado 2x2 plegado en cuatro (x = 1 e y = 1): cuatro capas sobre una celda.
fn quarter_fold() -> CreasePattern {
    let mut vertices = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            let boundary = i == 0 || i == 2 || j == 0 || j == 2;
            vertices.push(vertex(i as f64, j as f64, boundary));
        }
    }
    let id = |i: usize, j: usize| 3 * j + i;
    let mut creases = Vec::new();
    for j in 0..3 {
        for i in 0..2 {
            let a = if j == 0 || j == 2 {
                Border
            } else if i == 0 {
                Mountain
            } else {
                Valley
            };
            creases.push(crease(id(i, j), id(i + 1, j), a));
        }
    }
    for i in 0..3 {
        for j in 0..2 {
            let a = if i == 0 || i == 2 { Border } else { Mountain };
            creases.push(crease(id(i, j), id(i, j + 1), a));
        }
    }
    let faces = vec![
        Face { vertices: vec![id(0, 0), id(1, 0), id(1, 1), id(0, 1)] },
        Face { vertices: vec![id(1, 0), id(2, 0), id(2, 1), id(1, 1)] },
        Face { vertices: vec![id(1, 1), id(2, 1), id(2, 2), id(1, 2)] },
        Face { vertices: vec![id(0, 1), id(1, 1), id(1, 2), id(0, 2)] },
    ];
    CreasePattern { vertices, creases, faces }
}

/// Libro: dos caras, una variable.
fn book() -> CreasePattern {
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(0.5, 0.0, true),
        vertex(1.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(0.5, 1.0, true),
        vertex(0.0, 1.0, true),
    ];
    let creases = vec![
        crease(0, 1, Border),
        crease(1, 2, Border),
        crease(2, 3, Border),
        crease(3, 4, Border),
        crease(4, 5, Border),
        crease(5, 0, Border),
        crease(1, 4, Valley),
    ];
    let faces = vec![Face { vertices: vec![0, 1, 4, 5] }, Face { vertices: vec![1, 2, 3, 4] }];
    CreasePattern { vertices, creases, faces }
}

fn overlay_of(cp: &CreasePattern) -> (FlatInput, OverlayGraph) {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    (input, graph)
}

/// Todos los patrones de prueba con más de una cara.
fn fixtures() -> Vec<(&'static str, CreasePattern)> {
    let (acc, _) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
    let (cross, _) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("construye");
    let (split, _) = pleat_split(1, 0.5).expect("construye");
    let (clause, _) = pleat_clause(1, 1.0).expect("construye");
    vec![
        ("libro", book()),
        ("cuadrado en cuatro", quarter_fold()),
        ("acordeón", acc),
        ("crossover", cross),
        ("split", split),
        ("clause", clause),
    ]
}

// ------------------------------------------------------------------------- tablas (1B.2)

#[test]
fn las_tablas_tienen_los_conteos_de_tuplas_validas_de_flat_folder() {
    // TUPLAS válidas por restricción (no «estados»): FF codifica con una variable por PAR.
    assert_eq!(table(TacoTaco).valid_tuple_count(), (16, 64));
    assert_eq!(table(TortillaTortilla).valid_tuple_count(), (2, 4));
    assert_eq!(table(Transitivity).valid_tuple_count(), (6, 8));
    assert_eq!(table(TacoTortilla).valid_tuple_count(), (2, 4));
    assert_eq!(table(TacoTaco).arity(), 6);
    assert_eq!(table(TacoTortilla).arity(), 2);
    assert_eq!(table(TortillaTortilla).arity(), 2);
    assert_eq!(table(Transitivity).arity(), 3);
}

#[test]
fn la_tabla_de_layer_order_es_la_de_flat_folder_con_un_par_libre() {
    // layer_order codifica el taco-tortilla con TRES pares (el tercero libre): 4 de 8,
    // el doble de tuplas válidas y el doble de tuplas posibles que las 2 de 4 de FF.
    let (valid, total) = table(TacoTortilla).valid_tuple_count();
    assert_eq!((valid * 2, total * 2), (4, 8));
}

/// Las tuplas VÁLIDAS escritas como en `constraints.js`, solo para el contraste (el test
/// no usa la tabla del port para calcular lo esperado).
fn valid_strings(ty: ConstraintType) -> Vec<&'static str> {
    match ty {
        TacoTaco => vec![
            "111112", "111121", "111222", "112111", "121112", "121222", "122111", "122212",
            "211121", "211222", "212111", "212221", "221222", "222111", "222212", "222221",
        ],
        TacoTortilla => vec!["12", "21"],
        TortillaTortilla => vec!["11", "22"],
        Transitivity => vec!["112", "121", "122", "211", "212", "221"],
    }
}

/// Qué se deduce de una tupla parcial, calculado por fuerza bruta sobre las completaciones.
fn brute_force_implied(ty: ConstraintType, tuple: &[u8]) -> Implied {
    let valid = valid_strings(ty);
    let zeros: Vec<usize> = (0..tuple.len()).filter(|&j| tuple[j] == 0).collect();
    let mut completions = 0usize;
    let mut valid_completions = 0usize;
    let mut seen = vec![[false; 2]; tuple.len()];
    for bits in 0..(1usize << zeros.len()) {
        let mut t = tuple.to_vec();
        for (b, &j) in zeros.iter().enumerate() {
            t[j] = 1 + ((bits >> b) & 1) as u8;
        }
        completions += 1;
        let s: String = t.iter().map(|d| char::from(b'0' + d)).collect();
        if valid.contains(&s.as_str()) {
            valid_completions += 1;
            for &j in &zeros {
                seen[j][(t[j] - 1) as usize] = true;
            }
        }
    }
    if valid_completions == 0 {
        return Implied::Conflict;
    }
    let forced: Vec<(u8, u8)> = zeros
        .iter()
        .filter_map(|&j| match seen[j] {
            [true, false] => Some((j as u8, 1)),
            [false, true] => Some((j as u8, 2)),
            _ => None,
        })
        .collect();
    if !forced.is_empty() {
        Implied::Forced(forced)
    } else if valid_completions == completions {
        Implied::Dead
    } else {
        Implied::Alive
    }
}

#[test]
fn lo_implicado_coincide_con_la_fuerza_bruta_en_las_729_tuplas() {
    for ty in CONSTRAINT_TYPES {
        let t = table(ty);
        let n = t.arity();
        let mut checked = 0;
        for code in 0..3usize.pow(n as u32) {
            let mut k = code;
            let tuple: Vec<u8> = (0..n)
                .map(|_| {
                    let d = (k % 3) as u8;
                    k /= 3;
                    d
                })
                .collect();
            assert_eq!(t.code(&tuple), code, "{ty:?}: código de {tuple:?}");
            assert_eq!(
                t.implied(code),
                &brute_force_implied(ty, &tuple),
                "{ty:?}: tupla {tuple:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 3usize.pow(n as u32));
    }
}

#[test]
fn casos_conocidos_de_las_tablas() {
    let tt = table(TacoTortilla);
    assert_eq!(tt.implied(tt.code(&[0, 0])), &Implied::Alive);
    assert_eq!(tt.implied(tt.code(&[1, 0])), &Implied::Forced(vec![(1, 2)]));
    assert_eq!(tt.implied(tt.code(&[1, 1])), &Implied::Conflict);
    assert_eq!(tt.implied(tt.code(&[2, 1])), &Implied::Dead);
    let tr = table(Transitivity);
    assert_eq!(tr.implied(tr.code(&[1, 1, 0])), &Implied::Forced(vec![(2, 2)]));
    assert_eq!(tr.implied(tr.code(&[1, 1, 1])), &Implied::Conflict);
    let tw = table(TortillaTortilla);
    assert_eq!(tw.implied(tw.code(&[0, 2])), &Implied::Forced(vec![(0, 2)]));
}

#[test]
fn los_pares_de_cada_restriccion_son_los_de_flat_folder() {
    assert_eq!(
        constraint_pairs(TacoTaco, &[10, 11, 12, 13]),
        vec![(10, 11), (12, 13), (12, 11), (10, 13), (10, 12), (11, 13)]
    );
    assert_eq!(constraint_pairs(TacoTortilla, &[1, 2, 3]), vec![(1, 3), (3, 2)]);
    assert_eq!(constraint_pairs(TortillaTortilla, &[1, 2, 3, 4]), vec![(1, 3), (2, 4)]);
    assert_eq!(constraint_pairs(Transitivity, &[1, 2, 3]), vec![(1, 2), (2, 3), (3, 1)]);
}

// ------------------------------------------------------------------- variables (1B.1)

#[test]
fn el_libro_tiene_una_variable_y_el_cuadrado_en_cuatro_seis() {
    let (_, g) = overlay_of(&book());
    let bf = variables_of(&g);
    assert_eq!(bf, vec![pair_key(0, 1)]);
    let (_, g) = overlay_of(&quarter_fold());
    let bf = variables_of(&g);
    assert_eq!(bf.len(), 6);
    assert!(bf.windows(2).all(|w| w[0] < w[1]), "BF ordenado y sin repetidos");
}

#[test]
fn las_variables_son_todos_los_pares_que_comparten_alguna_celda() {
    for (name, cp) in fixtures() {
        let (input, g) = overlay_of(&cp);
        let bf = variables_of(&g);
        let mut expected = BTreeSet::new();
        for faces in &g.cells_faces {
            for (i, &a) in faces.iter().enumerate() {
                for &b in &faces[i + 1..] {
                    expected.insert(pair_key(a as u32, b as u32));
                }
            }
        }
        assert_eq!(bf, expected.into_iter().collect::<Vec<_>>(), "{name}");
        assert!(bf.windows(2).all(|w| w[0] < w[1]), "{name}: BF ordenado");
        for (i, &k) in bf.iter().enumerate() {
            let (a, b) = unpair_key(k);
            assert!(a < b && (b as usize) < input.faces.len(), "{name}");
            assert_eq!(variable_index(&bf, a as usize, b as usize), Some(i), "{name}");
            assert_eq!(variable_index(&bf, b as usize, a as usize), Some(i), "{name}");
            assert!(check_overlap(&bf, a as usize, b as usize), "{name}");
        }
    }
}

#[test]
fn una_cara_no_se_solapa_consigo_ni_con_caras_inexistentes() {
    let (_, g) = overlay_of(&quarter_fold());
    let bf = variables_of(&g);
    assert!(!check_overlap(&bf, 2, 2));
    assert_eq!(variable_index(&bf, 0, 99), None);
}

// ------------------------------------------------------------- restricciones (1B.3)

#[test]
fn el_cuadrado_en_cuatro_tiene_dos_taco_taco_y_ninguna_otra() {
    // Las dos creases de x = 1 (caras 0|1 y 3|2) caen sobre el mismo segmento tras el
    // pliegue en y, igual que las de y = 1: dos taco-taco con las cuatro caras solapadas.
    let (_, g) = overlay_of(&quarter_fold());
    let bf = variables_of(&g);
    let c = build_constraints(&g, &bf).expect("restricciones");
    assert_eq!(
        c.counts(),
        ConstraintCounts { taco_taco: 2, taco_tortilla: 0, tortilla_tortilla: 0 }
    );
    let t = count_transitivity(&bf, &g, None);
    // C(4,3) = 4 ternas, cada una vista desde sus 3 pares.
    assert_eq!(t.triples(), 4);
    assert_eq!(t.all, 12);
}

#[test]
fn el_libro_no_tiene_restricciones() {
    let (_, g) = overlay_of(&book());
    let bf = variables_of(&g);
    let c = build_constraints(&g, &bf).expect("restricciones");
    assert_eq!(
        c.counts(),
        ConstraintCounts { taco_taco: 0, taco_tortilla: 0, tortilla_tortilla: 0 }
    );
    assert_eq!(count_transitivity(&bf, &g, None).all, 0);
}

#[test]
fn el_csr_lista_cada_restriccion_en_las_variables_de_sus_pares_en_orden() {
    for (name, cp) in fixtures() {
        let (_, g) = overlay_of(&cp);
        let bf = variables_of(&g);
        let c = build_constraints(&g, &bf).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        for ty in [TacoTaco, TacoTortilla, TortillaTortilla] {
            let n = match ty {
                TacoTaco => c.taco_taco.len(),
                TacoTortilla => c.taco_tortilla.len(),
                _ => c.tortilla_tortilla.len(),
            };
            let mut total = 0;
            for var in 0..bf.len() {
                let list = c.of_variable(ty, var);
                assert!(list.windows(2).all(|w| w[0] < w[1]), "{name}: orden de creación");
                total += list.len();
                for &k in list {
                    let faces = c.faces(ty, k as usize);
                    let has = constraint_pairs(ty, faces)
                        .into_iter()
                        .any(|(a, b)| variable_index(&bf, a as usize, b as usize) == Some(var));
                    assert!(has, "{name}: la restricción {k} de {ty:?} no usa la variable {var}");
                }
            }
            let per = table(ty).arity();
            assert_eq!(total, n * per, "{name}: {ty:?} aparece en sus {per} pares");
            for k in 0..n {
                let pairs = constraint_pairs(ty, c.faces(ty, k));
                assert_eq!(pairs.len(), per);
                for (a, b) in pairs {
                    assert!(
                        check_overlap(&bf, a as usize, b as usize),
                        "{name}: par {a},{b} sin variable"
                    );
                }
            }
        }
    }
}

#[test]
fn las_restricciones_son_deterministas_bit_a_bit() {
    for (name, cp) in fixtures() {
        let (_, g) = overlay_of(&cp);
        let bf = variables_of(&g);
        let a = build_constraints(&g, &bf).expect("restricciones");
        let b = build_constraints(&g, &bf).expect("restricciones");
        assert_eq!(a, b, "{name}");
        assert_eq!(format!("{a:?}"), format!("{b:?}"), "{name}");
    }
}

#[test]
fn un_grafo_incoherente_es_un_error_no_un_panico() {
    let (_, mut g) = overlay_of(&quarter_fold());
    let bf = variables_of(&g);
    g.segments_edges[0] = vec![0, 9999];
    assert!(build_constraints(&g, &bf).is_err());
    // Sin variables, las restricciones no encuentran sus pares.
    let (_, g) = overlay_of(&quarter_fold());
    assert!(build_constraints(&g, &[]).is_err());
}

// ------------------------------------------------------------ transitividad (1B.4)

/// Ternas de caras que comparten alguna celda, por fuerza bruta.
fn triples_sharing_a_cell(g: &OverlayGraph) -> BTreeSet<[u32; 3]> {
    let mut set = BTreeSet::new();
    for faces in &g.cells_faces {
        for i in 0..faces.len() {
            for j in i + 1..faces.len() {
                for k in j + 1..faces.len() {
                    let mut t = [faces[i] as u32, faces[j] as u32, faces[k] as u32];
                    t.sort_unstable();
                    set.insert(t);
                }
            }
        }
    }
    set
}

#[test]
fn el_contador_y_el_enumerador_de_transitividad_coinciden() {
    for (name, cp) in fixtures() {
        let (input, g) = overlay_of(&cp);
        let bf = variables_of(&g);
        let c = build_constraints(&g, &bf).expect("restricciones");
        let cc = taco_tortilla_components(&c, input.faces.len());
        for use_cc in [false, true] {
            let cc = use_cc.then_some(&cc);
            let count = count_transitivity(&bf, &g, cc);
            let mut visited = Vec::new();
            let n = for_each_transitivity(&bf, &g, cc, |a, b, c3| visited.push([a, b, c3]));
            let want = if use_cc { count.reduced } else { count.all };
            assert_eq!(n, want, "{name} (cc = {use_cc})");
            assert_eq!(visited.len() as u64, want, "{name}");
            for t in &visited {
                assert!(t[2] != t[0] && t[2] != t[1], "{name}: tercera cara distinta");
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    assert!(check_overlap(&bf, a as usize, b as usize), "{name}");
                }
            }
            if !use_cc {
                assert_eq!(count.reduced, count.all, "{name}: sin cc no se reduce");
                // Cada terna sale tres veces (una por par) y son exactamente las que
                // comparten una celda.
                let mut sorted: Vec<[u32; 3]> = visited
                    .iter()
                    .map(|t| {
                        let mut s = *t;
                        s.sort_unstable();
                        s
                    })
                    .collect();
                sorted.sort_unstable();
                let distinct: BTreeSet<[u32; 3]> = sorted.iter().copied().collect();
                assert_eq!(distinct, triples_sharing_a_cell(&g), "{name}");
                assert_eq!(sorted.len(), distinct.len() * 3, "{name}");
            } else {
                assert!(count.reduced <= count.all, "{name}");
            }
        }
    }
}

#[test]
fn las_terceras_caras_salen_en_orden_de_primera_aparicion_y_sin_repetir() {
    let (input, g) = overlay_of(&quarter_fold());
    let mut scratch = TransitivityScratch::new(input.faces.len(), g.cells_points.len());
    let mut out = Vec::new();
    let all = scratch.third_faces(&g.faces_cells, &g.cells_faces, None, 1, 3, &mut out);
    assert_eq!(all, 2);
    assert_eq!(out, vec![0, 2]);
    // El scratch se reutiliza sin arrastrar estado del par anterior.
    let all = scratch.third_faces(&g.faces_cells, &g.cells_faces, None, 0, 1, &mut out);
    assert_eq!((all, out.clone()), (2, vec![2, 3]));
    // Caras fuera de rango: sin panico y sin terceras caras.
    assert_eq!(scratch.third_faces(&g.faces_cells, &g.cells_faces, None, 0, 77, &mut out), 0);
    assert!(out.is_empty());
}

#[test]
fn la_reduccion_por_taco_tortilla_nunca_aumenta_y_se_calcula_por_cara() {
    for (name, cp) in fixtures() {
        let (input, g) = overlay_of(&cp);
        let bf = variables_of(&g);
        let c = build_constraints(&g, &bf).expect("restricciones");
        let cc = taco_tortilla_components(&c, input.faces.len());
        // Dos caras unidas por un taco-tortilla [a, b, c] están en la misma componente de CC[c].
        for &[a, b, c3] in &c.taco_tortilla {
            let (ca, cb) = (cc.get(c3 as usize, a as usize), cc.get(c3 as usize, b as usize));
            assert!(ca.is_some() && ca == cb, "{name}: [{a},{b},{c3}]");
        }
        assert_eq!(cc.get(usize::MAX / 2, 0), None, "{name}: cara fuera de rango");
    }
}
